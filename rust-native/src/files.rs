use crate::connection::{Auth, connect};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, bounded};
use eframe::egui;
use sha2::{Digest, Sha256};
use ssh2::{OpenFlags, OpenType, RenameFlags, Sftp};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
use uuid::Uuid;

const TEXT_LIMIT: u64 = 2 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub directory: bool,
    pub symlink: bool,
    pub size: u64,
}
#[derive(Clone)]
pub struct TextFile {
    pub path: String,
    pub text: String,
    pub encoding: String,
    pub digest: Vec<u8>,
}
#[derive(Clone, Debug)]
pub struct DragEntry {
    pub name: String,
    pub remote: String,
    pub directory: bool,
    pub size: u64,
}
pub enum Operation {
    List(String),
    /// Jump to a path outside the visible tree, loading its accessible parents.
    Locate(String),
    /// Load a branch without changing the current directory or history.
    Expand(String),
    Upload {
        sources: Vec<PathBuf>,
        destination: String,
    },
    Download {
        source: String,
        destination: PathBuf,
    },
    Delete(String),
    ReadText(String),
    SaveText {
        file: TextFile,
        force: bool,
    },
    Relay {
        source_auth: Auth,
        source: String,
        destination: String,
    },
    Mkdir(String),
    Rename {
        source: String,
        destination: String,
    },
    DragManifest(String),
}
pub enum Outcome {
    List {
        path: String,
        entries: Vec<Entry>,
        parents: Vec<(String, Vec<Entry>)>,
    },
    Expanded(String, Vec<Entry>),
    Text(TextFile),
    Saved(TextFile),
    Manifest(Vec<DragEntry>),
    Done(String),
    Error(String),
}
pub enum Event {
    Progress { bytes: u64, path: String },
    Finished(Outcome),
}
pub struct Task {
    pub events: Receiver<Event>,
    pub cancel: Arc<AtomicBool>,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct Progress {
    tx: Sender<Event>,
    ctx: egui::Context,
    cancel: Arc<AtomicBool>,
    bytes: u64,
}
impl Progress {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            bail!("操作已取消");
        }
        Ok(())
    }
    fn add(&mut self, n: usize, path: &str) -> Result<()> {
        self.check()?;
        self.bytes += n as u64;
        let _ = self.tx.try_send(Event::Progress {
            bytes: self.bytes,
            path: path.into(),
        });
        self.ctx.request_repaint();
        Ok(())
    }
}
pub fn start(auth: Auth, operation: Operation, ctx: egui::Context) -> Task {
    let (tx, events) = bounded(64);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut progress = Progress {
        tx,
        ctx,
        cancel: cancel.clone(),
        bytes: 0,
    };
    thread::spawn(move || {
        let result = run(&auth, operation, &mut progress);
        let outcome = result.unwrap_or_else(|e| Outcome::Error(format!("{e:#}")));
        let _ = progress.tx.send(Event::Finished(outcome));
        progress.ctx.request_repaint();
    });
    Task { events, cancel }
}
struct Client {
    session: ssh2::Session,
    sftp: Sftp,
}
impl std::ops::Deref for Client {
    type Target = Sftp;
    fn deref(&self) -> &Sftp {
        &self.sftp
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        // Every task owns this connection. Do not wait up to 30 seconds for a
        // server to reciprocate CHANNEL_CLOSE after the operation has finished.
        self.session.set_timeout(1000);
        let _ = self
            .session
            .disconnect(None, "SFTP operation completed", None);
    }
}
fn open(auth: &Auth) -> Result<Client> {
    let session = connect(auth, |_| {
        bail!("文件通道主机指纹与已确认的终端不同，请重新连接")
    })?;
    let sftp = session
        .sftp()
        .context("无法打开 SFTP；服务器可能没有启用子系统")?;
    Ok(Client { session, sftp })
}
fn run(auth: &Auth, op: Operation, progress: &mut Progress) -> Result<Outcome> {
    progress.check()?;
    let sftp = open(auth)?;
    let locate = matches!(op, Operation::Locate(_));
    match op {
        Operation::DragManifest(path) => {
            let name = path.rsplit('/').next().context("无效的拖放路径")?;
            let mut entries = Vec::new();
            manifest(&sftp, &path, name, &mut entries, progress, 0)?;
            Ok(Outcome::Manifest(entries))
        }
        Operation::List(path) | Operation::Locate(path) => {
            let actual = sftp
                .realpath(Path::new(&path))?
                .to_string_lossy()
                .into_owned();
            let entries = list_directory(&sftp, &actual)?;
            // Populate the path to the destination on the same SFTP channel.
            // Restricted accounts can enter home without being able to list its parents.
            let mut parents = Vec::new();
            if locate {
                let mut ancestor = actual.clone();
                while ancestor != "/" && parents.len() < 8 {
                    progress.check()?;
                    ancestor = parent(&ancestor);
                    let Ok(children) = list_directory(&sftp, &ancestor) else {
                        break;
                    };
                    parents.push((ancestor.clone(), children));
                }
            }
            Ok(Outcome::List {
                path: actual,
                entries,
                parents,
            })
        }
        Operation::Expand(path) => {
            let entries = list_directory(&sftp, &path)?;
            Ok(Outcome::Expanded(path, entries))
        }
        Operation::Upload {
            sources,
            destination,
        } => {
            for source in sources {
                let name = source
                    .file_name()
                    .context("不能上传文件系统根目录")?
                    .to_string_lossy();
                upload(&sftp, &source, &join(&destination, &name)?, progress, 0)?;
            }
            Ok(Outcome::Done("上传完成".into()))
        }
        Operation::Download {
            source,
            destination,
        } => {
            download(&sftp, &source, &destination, progress, 0)?;
            Ok(Outcome::Done("下载完成".into()))
        }
        Operation::Delete(path) => {
            validate_removal(&path)?;
            remove(&sftp, &path, progress, 0)?;
            Ok(Outcome::Done("删除完成".into()))
        }
        Operation::ReadText(path) => Ok(Outcome::Text(read_text(&sftp, &path)?)),
        Operation::SaveText { mut file, force } => {
            let old = read_bytes(&sftp, &file.path)?;
            if !force && digest(&old) != file.digest {
                bail!("保存冲突：远端文件已变化。请重新加载，或明确选择覆盖保存。");
            }
            let encoded = encode_text(&file.text, &file.encoding)?;
            if encoded.len() as u64 > TEXT_LIMIT {
                bail!("文本超过 2 MiB");
            }
            let perm = sftp.stat(Path::new(&file.path))?.perm.unwrap_or(0o644);
            write_remote(&sftp, &file.path, &mut &encoded[..], perm, progress)?;
            file.digest = digest(&encoded);
            Ok(Outcome::Saved(file))
        }
        Operation::Relay {
            source_auth,
            source,
            destination,
        } => {
            let same_server = source_auth.session.endpoint() == auth.session.endpoint()
                || (source_auth.fingerprint.is_some()
                    && source_auth.fingerprint == auth.fingerprint
                    && source_auth.session.username == auth.session.username);
            if same_server
                && (source == destination
                    || destination.starts_with(&(source.trim_end_matches('/').to_owned() + "/")))
            {
                bail!("不能把目录复制到自身或其子目录中");
            }
            let other = open(&source_auth)?;
            relay(&other, &sftp, &source, &destination, progress, 0)?;
            Ok(Outcome::Done("跨会话复制完成".into()))
        }
        Operation::Mkdir(path) => {
            sftp.mkdir(Path::new(&path), 0o755)?;
            Ok(Outcome::Done("文件夹已创建".into()))
        }
        Operation::Rename {
            source,
            destination,
        } => {
            validate_removal(&source)?;
            // No overwrite flag: a rename must not silently replace another file.
            sftp.rename(
                Path::new(&source),
                Path::new(&destination),
                Some(RenameFlags::empty()),
            )?;
            Ok(Outcome::Done("重命名完成".into()))
        }
    }
}
fn list_directory(sftp: &Sftp, actual: &str) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for (path, stat) in sftp.readdir(Path::new(actual))? {
        let name = path
            .file_name()
            .context("无效的远端路径")?
            .to_string_lossy()
            .into_owned();
        if name == "." || name == ".." {
            continue;
        }
        entries.push(Entry {
            name,
            path: path.to_string_lossy().replace('\\', "/"),
            directory: stat.is_dir(),
            symlink: stat.file_type().is_symlink(),
            size: stat.size.unwrap_or(0),
        });
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

pub fn join(parent: &str, name: &str) -> Result<String> {
    if name.is_empty() || [".", ".."].contains(&name) || name.contains(['/', '\\', '\0']) {
        bail!("文件名无效");
    }
    Ok(format!("{}/{}", parent.trim_end_matches('/'), name))
}
pub fn parent(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .map(|(p, _)| if p.is_empty() { "/".into() } else { p.into() })
        .unwrap_or_else(|| "/".into())
}
pub fn validate_removal(path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.trim_matches('/').is_empty()
        || path.contains('\0')
        || path.split('/').any(|p| p == ".." || p == ".")
    {
        bail!("拒绝删除根目录或不明确的远端路径");
    }
    Ok(())
}
fn depth(depth: usize, progress: &Progress) -> Result<()> {
    progress.check()?;
    if depth > 64 {
        bail!("目录层级超过 64");
    }
    Ok(())
}
fn ensure_directory(sftp: &Sftp, path: &str) -> Result<()> {
    match sftp.lstat(Path::new(path)) {
        Ok(stat) if stat.is_dir() => Ok(()),
        Ok(_) => bail!("目标不是普通目录：{path}"),
        Err(e) if e.code() == ssh2::ErrorCode::SFTP(2) => {
            sftp.mkdir(Path::new(path), 0o755)?;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}
fn upload(
    sftp: &Sftp,
    local: &Path,
    remote: &str,
    progress: &mut Progress,
    level: usize,
) -> Result<()> {
    depth(level, progress)?;
    let stat = fs::symlink_metadata(local)?;
    if stat.file_type().is_symlink() {
        bail!("上传不跟随符号链接：{}", local.display());
    }
    if stat.is_dir() {
        ensure_directory(sftp, remote)?;
        for child in fs::read_dir(local)? {
            let child = child?;
            upload(
                sftp,
                &child.path(),
                &join(remote, &child.file_name().to_string_lossy())?,
                progress,
                level + 1,
            )?;
        }
    } else if stat.is_file() {
        reject_remote_link(sftp, remote)?;
        write_remote(sftp, remote, &mut fs::File::open(local)?, 0o644, progress)?;
    } else {
        bail!("不支持特殊文件：{}", local.display());
    }
    Ok(())
}
fn safe_local_name(name: &str) -> Result<()> {
    if name.is_empty() || [".", ".."].contains(&name) || name.contains(['/', '\\', '\0']) {
        bail!("远端文件名不安全");
    }
    #[cfg(windows)]
    {
        let stem = name.split('.').next().unwrap_or("").to_uppercase();
        if name.ends_with([' ', '.'])
            || name.contains(['<', '>', ':', '"', '|', '?', '*'])
            || name.chars().any(char::is_control)
            || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            bail!("远端文件名不适用于 Windows：{name}");
        }
    }
    Ok(())
}
fn manifest(
    sftp: &Sftp,
    remote: &str,
    relative: &str,
    entries: &mut Vec<DragEntry>,
    progress: &mut Progress,
    level: usize,
) -> Result<()> {
    depth(level, progress)?;
    for name in relative.split('/') {
        safe_local_name(name)?;
    }
    if entries.len() >= 10_000 || relative.encode_utf16().count() >= 250 {
        bail!("拖放目录过大或路径过长");
    }
    let stat = sftp.lstat(Path::new(remote))?;
    if stat.file_type().is_symlink() || (!stat.is_file() && !stat.is_dir()) {
        bail!("拖放不支持链接或特殊文件：{remote}");
    }
    entries.push(DragEntry {
        name: relative.into(),
        remote: remote.into(),
        directory: stat.is_dir(),
        size: stat.size.unwrap_or(0),
    });
    progress.add(0, remote)?;
    if stat.is_dir() {
        let mut names = std::collections::HashSet::new();
        for (path, _) in sftp.readdir(Path::new(remote))? {
            let name = path.file_name().context("无效的文件名")?.to_string_lossy();
            if !names.insert(name.to_lowercase()) {
                bail!("目录中存在大小写冲突");
            }
            manifest(
                sftp,
                &join(remote, &name)?,
                &format!("{relative}/{name}"),
                entries,
                progress,
                level + 1,
            )?;
        }
    }
    Ok(())
}
fn download(
    sftp: &Sftp,
    remote: &str,
    local: &Path,
    progress: &mut Progress,
    level: usize,
) -> Result<()> {
    depth(level, progress)?;
    if fs::symlink_metadata(local).is_ok_and(|s| s.file_type().is_symlink()) {
        bail!("本地目标是符号链接");
    }
    let stat = sftp.lstat(Path::new(remote))?;
    if stat.file_type().is_symlink() {
        bail!("下载不跟随符号链接：{remote}");
    }
    if stat.is_dir() {
        fs::create_dir_all(local)?;
        let mut names = std::collections::HashSet::new();
        for (path, _) in sftp.readdir(Path::new(remote))? {
            let name = path
                .file_name()
                .context("无效的远端路径")?
                .to_string_lossy();
            safe_local_name(&name)?;
            // Prevent case-insensitive filesystem collisions on both desktop platforms.
            if !names.insert(name.to_lowercase()) {
                bail!("目录中存在大小写冲突：{name}");
            }
            download(
                sftp,
                &join(remote, &name)?,
                &local.join(name.as_ref()),
                progress,
                level + 1,
            )?;
        }
    } else if stat.is_file() {
        let parent = local.parent().context("无效的下载位置")?;
        fs::create_dir_all(parent)?;
        let temporary = parent.join(format!(".jayxterm-{}.part", Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut to = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            copy(
                &mut sftp.open(Path::new(remote))?,
                &mut to,
                remote,
                progress,
            )?;
            to.sync_all()?;
            drop(to);
            fs::rename(&temporary, local)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result?;
    } else {
        bail!("不支持特殊文件：{remote}");
    }
    Ok(())
}
fn reject_remote_link(sftp: &Sftp, path: &str) -> Result<()> {
    match sftp.lstat(Path::new(path)) {
        Ok(stat) if !stat.is_file() => bail!("目标不是普通文件：{path}"),
        Ok(_) => Ok(()),
        Err(e) if e.code() == ssh2::ErrorCode::SFTP(2) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
fn write_remote(
    sftp: &Sftp,
    remote: &str,
    from: &mut impl Read,
    mode: u32,
    progress: &mut Progress,
) -> Result<()> {
    reject_remote_link(sftp, remote)?;
    let temporary = join(
        &parent(remote),
        &format!(".jayxterm-{}.part", Uuid::new_v4()),
    )?;
    let result = (|| -> Result<()> {
        let mut file = sftp.open_mode(
            Path::new(&temporary),
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUSIVE,
            (mode & 0o777) as i32,
            OpenType::File,
        )?;
        copy(from, &mut file, remote, progress)?;
        file.flush()?;
        file.close()?;
        progress.check()?;
        sftp.rename(
            Path::new(&temporary),
            Path::new(remote),
            Some(RenameFlags::OVERWRITE | RenameFlags::ATOMIC),
        )
        .context("服务器不支持原子替换，原文件保留")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = sftp.unlink(Path::new(&temporary));
    }
    result
}
fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    path: &str,
    progress: &mut Progress,
) -> Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        progress.check()?;
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        to.write_all(&buffer[..n])?;
        progress.add(n, path)?;
    }
    Ok(())
}
fn remove(sftp: &Sftp, path: &str, progress: &mut Progress, level: usize) -> Result<()> {
    depth(level, progress)?;
    let stat = sftp.lstat(Path::new(path))?;
    if stat.is_dir() {
        for (child, _) in sftp.readdir(Path::new(path))? {
            let name = child.file_name().context("无效的子目录")?.to_string_lossy();
            remove(sftp, &join(path, &name)?, progress, level + 1)?;
        }
        sftp.rmdir(Path::new(path))?;
    } else {
        sftp.unlink(Path::new(path))?;
    }
    progress.add(0, path)
}
fn relay(
    source: &Sftp,
    target: &Sftp,
    from: &str,
    to: &str,
    progress: &mut Progress,
    level: usize,
) -> Result<()> {
    depth(level, progress)?;
    let stat = source.lstat(Path::new(from))?;
    if stat.file_type().is_symlink() {
        bail!("跨会话复制不跟随符号链接");
    }
    if stat.is_dir() {
        ensure_directory(target, to)?;
        for (path, _) in source.readdir(Path::new(from))? {
            let name = path.file_name().context("无效的文件名")?.to_string_lossy();
            relay(
                source,
                target,
                &join(from, &name)?,
                &join(to, &name)?,
                progress,
                level + 1,
            )?;
        }
    } else if stat.is_file() {
        write_remote(
            target,
            to,
            &mut source.open(Path::new(from))?,
            stat.perm.unwrap_or(0o644),
            progress,
        )?;
    } else {
        bail!("不支持特殊文件");
    }
    Ok(())
}
fn digest(bytes: &[u8]) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}
fn read_bytes(sftp: &Sftp, path: &str) -> Result<Vec<u8>> {
    let stat = sftp.lstat(Path::new(path))?;
    if !stat.is_file() {
        bail!("只能编辑普通文件");
    }
    if stat.size.unwrap_or(0) > TEXT_LIMIT {
        bail!("文本超过 2 MiB");
    }
    let mut data = Vec::new();
    sftp.open(Path::new(path))?
        .take(TEXT_LIMIT + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > TEXT_LIMIT || data.contains(&0) {
        bail!("不是可编辑的文本文件（或超过 2 MiB）");
    }
    Ok(data)
}
fn read_text(sftp: &Sftp, path: &str) -> Result<TextFile> {
    let raw = read_bytes(sftp, path)?;
    let (text, encoding) = match String::from_utf8(raw.clone()) {
        Ok(text) => (text, "utf-8"),
        Err(_) => {
            let (text, _, errors) = encoding_rs::GBK.decode(&raw);
            if errors {
                bail!("文本不是有效的 UTF-8 或 GBK");
            }
            (text.into_owned(), "gbk")
        }
    };
    Ok(TextFile {
        path: path.into(),
        text,
        encoding: encoding.into(),
        digest: digest(&raw),
    })
}
fn encode_text(text: &str, encoding: &str) -> Result<Vec<u8>> {
    if encoding == "utf-8" {
        return Ok(text.as_bytes().to_vec());
    }
    let (bytes, _, errors) = encoding_rs::GBK.encode(text);
    if errors {
        bail!("文本中有 GBK 无法表示的字符，请改用 UTF-8");
    }
    Ok(bytes.into_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_and_local_paths_are_bounded() {
        for path in ["/", "relative", "/a/../", "/a/./b"] {
            assert!(validate_removal(path).is_err());
        }
        assert!(validate_removal("/home/jay/中文").is_ok());
        for name in ["..", "a/b", "a\\b"] {
            assert!(join("/home", name).is_err());
            assert!(safe_local_name(name).is_err());
        }
        assert_eq!(parent("/home/jay"), "/home");
        assert_eq!(parent("/home"), "/");
    }
    #[test]
    fn legacy_encoding_rejects_lossy_saves() {
        assert!(encode_text("中文", "gbk").is_ok());
        assert!(encode_text("🙂", "gbk").is_err());
        assert_eq!(encode_text("🙂", "utf-8").unwrap(), "🙂".as_bytes());
    }
}
