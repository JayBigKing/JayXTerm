use crate::{
    connection::Auth,
    files::{self, Operation, Outcome},
};
use anyhow::{Context, Result, bail};
use base64::Engine;
use crossbeam_channel::{Receiver, Sender, bounded};
use eframe::egui;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub struct Service {
    jobs: Sender<(Auth, String)>,
    pub notices: Receiver<String>,
    busy: Arc<AtomicBool>,
}
impl Service {
    pub fn new(root: PathBuf, ctx: egui::Context) -> Option<Self> {
        Self::create(root, ctx, false)
    }
    pub fn verify(root: PathBuf, ctx: egui::Context) -> Option<Self> {
        Self::create(root, ctx, true)
    }
    fn create(root: PathBuf, ctx: egui::Context, verification: bool) -> Option<Self> {
        if !cfg!(windows) {
            return None;
        }
        let adjacent = std::env::current_exe()
            .ok()?
            .with_file_name("jayxterm-drag.exe");
        let helper = [
            adjacent,
            PathBuf::from(".codex-cache/build/native/jayxterm-drag.exe"),
        ]
        .into_iter()
        .find(|p| p.is_file())?;
        let (jobs, rx) = bounded(1);
        let (notices, output) = bounded(16);
        let busy = Arc::new(AtomicBool::new(false));
        let active = busy.clone();
        thread::spawn(move || {
            for _ in 0..3 {
                match serve(&helper, &root, &rx, &notices, &active, &ctx, verification) {
                    Ok(()) => break,
                    Err(error) => {
                        active.store(false, Ordering::Release);
                        let _ = notices.try_send(format!("文件拖出中断，请重试：{error:#}"));
                        ctx.request_repaint();
                    }
                }
            }
        });
        Some(Self {
            jobs,
            notices: output,
            busy,
        })
    }
    pub fn start(&self, auth: Auth, path: String) -> Result<()> {
        if self.busy.swap(true, Ordering::AcqRel) {
            bail!("已有文件正在拖出");
        }
        if self.jobs.try_send((auth, path)).is_err() {
            self.busy.store(false, Ordering::Release);
            bail!("文件拖放助手已退出");
        }
        Ok(())
    }
}
fn encode(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(text)
}
fn wait_task(
    auth: &Auth,
    operation: Operation,
    input: &mut ChildStdin,
    token: &str,
    lines: &Receiver<String>,
    ctx: &egui::Context,
) -> Result<Outcome> {
    let task = files::start(auth.clone(), operation, ctx.clone());
    let mut cancelled = false;
    loop {
        crossbeam_channel::select! {
            recv(lines) -> line => {
                let line = line.context("拖放助手已退出")?;
                if line.starts_with("done\t") { cancelled = true; task.cancel.store(true, Ordering::Release); }
            }
            recv(task.events) -> event => match event.context("文件线程已退出")? {
                files::Event::Progress { .. } => { if !cancelled { writeln!(input, "progress\t{token}")?; input.flush()?; } }
                files::Event::Finished(outcome) => {
                    if cancelled { bail!("已取消本地拖放"); }
                    if let Outcome::Error(error) = outcome { bail!(error); }
                    return Ok(outcome);
                }
            }
        }
    }
}
struct Helper(std::process::Child);
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn serve(
    helper: &std::path::Path,
    root: &std::path::Path,
    jobs: &Receiver<(Auth, String)>,
    notices: &Sender<String>,
    busy: &AtomicBool,
    ctx: &egui::Context,
    verification: bool,
) -> Result<()> {
    let mut command = Command::new(helper);
    if verification {
        command.arg("--pipe-transfer-test");
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = Helper(command.spawn()?);
    let mut input = child.0.stdin.take().context("没有助手输入管道")?;
    let (tx, lines) = bounded(128);
    let stdout = child.0.stdout.take().context("没有助手输出管道")?;
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    if lines.recv_timeout(Duration::from_secs(5))? != "ready" {
        bail!("拖放助手未就绪");
    }
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    while let Ok((auth, remote)) = jobs.recv() {
        let token = uuid::Uuid::new_v4().to_string();
        let folder = root.join(&token);
        fs::create_dir(&folder)?;
        let result = (|| -> Result<String> {
            writeln!(input, "drag\t{token}")?;
            input.flush()?;
            let mut entries: Vec<files::DragEntry> = Vec::new();
            loop {
                let line = lines.recv_timeout(Duration::from_secs(300))?;
                let parts: Vec<_> = line.split('\t').collect();
                if parts.get(1).copied() != Some(token.as_str()) {
                    continue;
                }
                match parts[0] {
                    "manifest" => {
                        let Outcome::Manifest(manifest) = wait_task(
                            &auth,
                            Operation::DragManifest(remote.clone()),
                            &mut input,
                            &token,
                            &lines,
                            ctx,
                        )?
                        else {
                            bail!("无效的文件清单");
                        };
                        entries = manifest;
                        writeln!(input, "entries\t{}", entries.len())?;
                        for entry in &entries {
                            writeln!(
                                input,
                                "{}\t{}\t{}",
                                encode(&entry.name.replace('/', "\\")),
                                u8::from(entry.directory),
                                entry.size
                            )?;
                        }
                        input.flush()?;
                    }
                    "file" => {
                        let index: usize = parts.get(2).context("没有文件索引")?.parse()?;
                        let entry = entries.get(index).context("文件索引无效")?;
                        if entry.directory {
                            bail!("不能读取目录内容");
                        }
                        let destination = folder.join(index.to_string());
                        if !destination.is_file() {
                            wait_task(
                                &auth,
                                Operation::Download {
                                    source: entry.remote.clone(),
                                    destination: destination.clone(),
                                },
                                &mut input,
                                &token,
                                &lines,
                                ctx,
                            )?;
                        }
                        if fs::metadata(&destination)?.len() != entry.size {
                            bail!("远端文件大小已变化，请重新拖动");
                        }
                        writeln!(input, "path\t{}", encode(&destination.to_string_lossy()))?;
                        input.flush()?;
                    }
                    "done" => {
                        if parts.get(2).copied() == Some("failed") {
                            bail!("拖出读取失败");
                        }
                        return Ok(match parts.get(2).copied() {
                            Some("copy") => "本地拖放完成",
                            Some("cancelled") => "已取消本地拖放",
                            Some("released") => "拖出时请保持按住左键",
                            _ => "目标未接受拖放，可使用下载按钮",
                        }
                        .into());
                    }
                    _ => {}
                }
            }
        })();
        let restart = result.is_err();
        let message = match result {
            Ok(message) => message,
            Err(e) => {
                let _ = writeln!(input, "error");
                let _ = input.flush();
                format!("{e:#}")
            }
        };
        let _ = notices.try_send(message);
        ctx.request_repaint();
        busy.store(false, Ordering::Release);
        // Only remove the UUID staging folder we just created under our cache.
        if folder
            .canonicalize()
            .is_ok_and(|p| p.starts_with(&root) && p != root)
        {
            let _ = fs::remove_dir_all(folder);
        }
        if restart {
            bail!("已重新准备拖放助手");
        }
    }
    drop(input);
    Ok(())
}
