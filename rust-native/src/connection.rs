use crate::config::Session;
use anyhow::{Context, Result, bail};
use base64::Engine;
use crossbeam_channel::{Receiver, Sender, bounded};
use eframe::egui;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Auth {
    pub session: Session,
    pub password: Zeroizing<String>,
    pub fingerprint: Option<String>,
}
pub enum Command {
    Input(Vec<u8>),
    Resize(u16, u16),
    Stop,
}
pub enum Event {
    Data(Vec<u8>),
    Connected {
        fingerprint: Option<String>,
    },
    Trust {
        fingerprint: String,
        previous: Option<String>,
        answer: Sender<bool>,
    },
    Closed(String),
}
pub struct Connection {
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
    pub cancel: Arc<AtomicBool>,
    killer: Arc<parking_lot::Mutex<Option<Box<dyn portable_pty::ChildKiller + Send + Sync>>>>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        let _ = self.commands.try_send(Command::Stop);
        if let Some(killer) = self.killer.lock().as_mut() {
            let _ = killer.kill();
        }
    }
}
pub fn fingerprint(session: &ssh2::Session) -> Result<String> {
    let (key, _) = session.host_key().context("服务器没有提供主机密钥")?;
    Ok(format!(
        "SHA256:{}",
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(Sha256::digest(key))
    ))
}
pub fn connect(auth: &Auth, approve: impl FnOnce(&str) -> Result<bool>) -> Result<ssh2::Session> {
    let s = &auth.session;
    let addresses: Vec<_> = (s.host.as_str(), s.port).to_socket_addrs()?.collect();
    let mut socket = None;
    for address in addresses {
        if let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_secs(10)) {
            socket = Some(stream);
            break;
        }
    }
    let socket = socket.context("无法连接 SSH 服务器（连接超时或被拒绝）")?;
    socket.set_nodelay(true)?;
    let mut session = ssh2::Session::new()?;
    session.set_timeout(30_000);
    // Prefer a fixed modern DH group over server-specific group exchange.
    session.method_pref(ssh2::MethodType::Kex, "curve25519-sha256,curve25519-sha256@libssh.org,ecdh-sha2-nistp256,diffie-hellman-group14-sha256,diffie-hellman-group16-sha512,diffie-hellman-group-exchange-sha256")?;
    session.set_tcp_stream(socket);
    session.handshake().context("SSH 握手失败")?;
    let actual = fingerprint(&session)?;
    if auth.fingerprint.as_deref() != Some(&actual) && !approve(&actual)? {
        bail!("主机指纹未获确认，已断开");
    }
    match s.auth_type.as_str() {
        "key" => session
            .userauth_pubkey_file(
                &s.username,
                None,
                Path::new(&s.private_key_path),
                (!auth.password.is_empty()).then_some(auth.password.as_str()),
            )
            .context("SSH 私钥认证失败")?,
        "agent" => session
            .userauth_agent(&s.username)
            .context("SSH Agent 认证失败")?,
        _ => session
            .userauth_password(&s.username, &auth.password)
            .context("SSH 密码认证失败")?,
    }
    if !session.authenticated() {
        bail!("SSH 认证没有完成");
    }
    session.set_keepalive(true, 15);
    Ok(session)
}
fn send(events: &Sender<Event>, ctx: &egui::Context, event: Event) -> Result<()> {
    events
        .send(event)
        .map_err(|_| anyhow::anyhow!("终端已关闭"))?;
    ctx.request_repaint();
    Ok(())
}
pub fn ssh(auth: Auth, ctx: egui::Context, directory: Option<String>) -> Connection {
    let (commands, input) = bounded(256);
    let (events, output) = bounded(128);
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = cancel.clone();
    thread::spawn(move || {
        let result = ssh_loop(auth, &events, &input, &ctx, &stopped, directory);
        let message = result
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_else(|| "SSH 连接已关闭".into());
        let _ = send(&events, &ctx, Event::Closed(message));
    });
    Connection {
        commands,
        events: output,
        cancel,
        killer: Arc::default(),
    }
}
fn ssh_loop(
    auth: Auth,
    events: &Sender<Event>,
    input: &Receiver<Command>,
    ctx: &egui::Context,
    cancel: &AtomicBool,
    directory: Option<String>,
) -> Result<()> {
    let session = authenticate(&auth, events, ctx, cancel)?;
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut channel = session.channel_session()?;
    channel.request_pty("xterm-256color", None, Some((100, 30, 0, 0)))?;
    channel.shell()?;
    send(
        events,
        ctx,
        Event::Connected {
            fingerprint: Some(fingerprint(&session)?),
        },
    )?;
    session.set_blocking(false);
    let mut pending = VecDeque::<Vec<u8>>::new();
    if let Some(path) = directory.filter(|p| !p.contains(['\0', '\r', '\n'])) {
        pending.push_back(format!("cd -- '{}'\r", path.replace('\'', "'\\''")).into_bytes());
    }
    let mut written = 0;
    let mut size = None;
    let mut buffer = vec![0u8; 16384];
    let mut keepalive = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        while pending.len() < 256 {
            match input.try_recv() {
                Ok(Command::Input(bytes)) => pending.push_back(bytes),
                Ok(Command::Resize(cols, rows)) => size = Some((cols, rows)),
                Ok(Command::Stop) => return Ok(()),
                Err(_) => break,
            }
        }
        if let Some((cols, rows)) = size {
            match channel.request_pty_size(cols.into(), rows.into(), None, None) {
                Ok(()) => size = None,
                Err(e) if e.code() == ssh2::ErrorCode::Session(-37) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if let Some(data) = pending.front() {
            match channel.write(&data[written..]) {
                Ok(0) => bail!("SSH 输入通道已关闭"),
                Ok(n) => {
                    written += n;
                    if written == data.len() {
                        pending.pop_front();
                        written = 0;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
        match channel.read(&mut buffer) {
            Ok(0) if channel.eof() => break,
            Ok(0) => thread::sleep(Duration::from_millis(4)),
            Ok(n) => send(events, ctx, Event::Data(buffer[..n].to_vec()))?,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(4))
            }
            Err(e) => return Err(e.into()),
        }
        if keepalive.elapsed() > Duration::from_secs(15) {
            let _ = session.keepalive_send();
            keepalive = Instant::now();
        }
    }
    Ok(())
}
fn authenticate(
    auth: &Auth,
    events: &Sender<Event>,
    ctx: &egui::Context,
    cancel: &AtomicBool,
) -> Result<ssh2::Session> {
    connect(auth, |fingerprint| {
        let (answer, response) = bounded(1);
        send(
            events,
            ctx,
            Event::Trust {
                fingerprint: fingerprint.into(),
                previous: auth.fingerprint.clone(),
                answer,
            },
        )?;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Ok(false);
            }
            match response.recv_timeout(Duration::from_millis(100)) {
                Ok(accept) => return Ok(accept),
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Ok(false),
                _ => {}
            }
        }
    })
}
pub fn probe(auth: Auth, ctx: egui::Context) -> Connection {
    let (commands, _input) = bounded(1);
    let (events, output) = bounded(8);
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = cancel.clone();
    thread::spawn(move || {
        let result = (|| -> Result<()> {
            let session = authenticate(&auth, &events, &ctx, &stopped)?;
            let sftp = session.sftp().context("SSH 认证成功，但 SFTP 不可用")?;
            let result = sftp.realpath(Path::new("."));
            session.set_timeout(1000);
            let _ = session.disconnect(None, "Connection test completed", None);
            result?;
            Ok(())
        })();
        let event = match result {
            Ok(()) => Event::Connected { fingerprint: None },
            Err(error) => Event::Closed(format!("{error:#}")),
        };
        let _ = send(&events, &ctx, event);
    });
    Connection {
        commands,
        events: output,
        cancel,
        killer: Arc::default(),
    }
}

pub fn shell_profiles() -> Vec<(String, String)> {
    let mut profiles = Vec::new();
    #[cfg(windows)]
    {
        for (name, path) in [
            ("Git Bash", "C:/Program Files/Git/bin/bash.exe"),
            ("PowerShell 7", "C:/Program Files/PowerShell/7/pwsh.exe"),
            (
                "PowerShell",
                "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe",
            ),
            ("CMD", "C:/Windows/System32/cmd.exe"),
            ("WSL", "C:/Windows/System32/wsl.exe"),
        ] {
            if Path::new(path).is_file() {
                profiles.push((name.into(), path.into()));
            }
        }
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        profiles.push(("登录 Shell".into(), shell));
        for path in ["/bin/bash", "/bin/zsh", "/bin/sh"] {
            if Path::new(path).is_file() && !profiles.iter().any(|(_, p)| p == path) {
                profiles.push((path.into(), path.into()));
            }
        }
    }
    profiles
}
pub fn local(shell: String, ctx: egui::Context) -> Connection {
    let (commands, input) = bounded(256);
    let (events, output) = bounded(128);
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = cancel.clone();
    let killer = Arc::new(parking_lot::Mutex::new(None));
    let process_killer = killer.clone();
    thread::spawn(move || {
        let result = (|| -> Result<()> {
            let pair = native_pty_system().openpty(PtySize {
                rows: 30,
                cols: 100,
                pixel_width: 0,
                pixel_height: 0,
            })?;
            let mut cmd = CommandBuilder::new(&shell);
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
            if shell.ends_with("bash.exe") || shell.ends_with("/bash") || shell.ends_with("/zsh") {
                cmd.arg("-l");
            }
            let mut child = pair.slave.spawn_command(cmd)?;
            *process_killer.lock() = Some(child.clone_killer());
            if stopped.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            drop(pair.slave);
            let mut reader = pair.master.try_clone_reader()?;
            let mut writer = pair.master.take_writer()?;
            let data_events = events.clone();
            let data_ctx = ctx.clone();
            thread::spawn(move || {
                let mut buffer = [0; 16384];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if send(&data_events, &data_ctx, Event::Data(buffer[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            });
            send(&events, &ctx, Event::Connected { fingerprint: None })?;
            while !stopped.load(Ordering::Acquire) && child.try_wait()?.is_none() {
                match input.recv_timeout(Duration::from_millis(20)) {
                    Ok(Command::Input(data)) => {
                        writer.write_all(&data)?;
                        writer.flush()?;
                    }
                    Ok(Command::Resize(cols, rows)) => pair.master.resize(PtySize {
                        rows,
                        cols,
                        pixel_width: 0,
                        pixel_height: 0,
                    })?,
                    Ok(Command::Stop) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                        break;
                    }
                    _ => {}
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            Ok(())
        })();
        let _ = send(
            &events,
            &ctx,
            Event::Closed(
                result
                    .err()
                    .map(|e| format!("{e:#}"))
                    .unwrap_or_else(|| "本地 Shell 已退出".into()),
            ),
        );
    });
    Connection {
        commands,
        events: output,
        cancel,
        killer,
    }
}
