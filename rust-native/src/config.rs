use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub group: String,
    pub encoding: String,
    pub auth_type: String,
    pub private_key_path: String,
    pub remember: bool,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            host: String::new(),
            port: 22,
            username: "root".into(),
            group: String::new(),
            encoding: "utf-8".into(),
            auth_type: "password".into(),
            private_key_path: String::new(),
            remember: false,
        }
    }
}
impl Session {
    pub fn validate(&mut self) -> Result<()> {
        self.host = self.host.trim().into();
        self.username = self.username.trim().into();
        if self.host.is_empty()
            || self.username.is_empty()
            || self.port == 0
            || self.host.chars().any(char::is_control)
            || self.username.chars().any(char::is_control)
        {
            bail!("请填写有效的主机、端口和用户名");
        }
        if !["password", "key", "agent"].contains(&self.auth_type.as_str()) {
            bail!("认证方式无效");
        }
        if self.auth_type == "key" && !Path::new(&self.private_key_path).is_file() {
            bail!("私钥文件不存在");
        }
        if !["utf-8", "gbk", "gb2312"].contains(&self.encoding.as_str()) {
            bail!("编码无效");
        }
        if self.name.trim().is_empty() {
            self.name = format!("{}:{} · {}", self.host, self.port, self.username);
        }
        Ok(())
    }
    pub fn endpoint(&self) -> String {
        format!("[{}]:{}", self.host, self.port)
    }
    pub fn duplicate_key(&self) -> (&str, u16, &str) {
        (&self.host, self.port, &self.username)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: f32,
    pub font_file: String,
    pub cjk_font_file: String,
    pub background: [u8; 3],
    pub scrollback: usize,
    pub highlight_keywords: bool,
    pub copy_on_select: bool,
    pub ctrl_v_paste: bool,
    pub quick_passwords: bool,
    pub save_history: bool,
    pub predictive_echo: bool,
    pub default_encoding: String,
    pub local_shell: String,
    pub cache_directory: String,
    pub shortcuts: BTreeMap<String, String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            font_file: String::new(),
            cjk_font_file: String::new(),
            background: [57, 67, 81],
            scrollback: 3000,
            highlight_keywords: true,
            copy_on_select: true,
            ctrl_v_paste: true,
            quick_passwords: false,
            save_history: false,
            predictive_echo: true,
            default_encoding: "utf-8".into(),
            local_shell: String::new(),
            cache_directory: String::new(),
            shortcuts: BTreeMap::from([
                ("local".into(), "Ctrl+Shift+T".into()),
                ("window".into(), "Ctrl+Shift+N".into()),
                ("search".into(), "Ctrl+Shift+F".into()),
                ("next_tab".into(), "Ctrl+Tab".into()),
                ("previous_tab".into(), "Ctrl+Shift+Tab".into()),
                ("next_window".into(), "Ctrl+Alt+Right".into()),
            ]),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub path: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasswordLabel {
    pub id: String,
    pub label: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub sessions: Vec<Session>,
    pub hosts: BTreeMap<String, String>,
    pub settings: Settings,
    pub bookmarks: BTreeMap<String, Vec<Bookmark>>,
    pub passwords: Vec<PasswordLabel>,
    pub history: Vec<PasswordLabel>,
}
pub struct Store {
    pub data: Data,
    pub path: PathBuf,
    _lock: fs::File,
}
impl Store {
    pub fn load(root: Option<PathBuf>) -> Result<Self> {
        let root = root
            .or_else(|| {
                directories::ProjectDirs::from("com", "JayXTerm", "JayXTermRust")
                    .map(|p| p.config_dir().to_path_buf())
            })
            .context("找不到应用配置目录")?;
        let path = root.join("workspace.json");
        fs::create_dir_all(&root)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("workspace.lock"))?;
        lock.try_lock()
            .context("此配置已由另一个 JayXTerm Rust 实例使用，请在已打开的应用中创建新窗口")?;
        let data = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("配置损坏，未覆盖原文件")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            data,
            path,
            _lock: lock,
        })
    }
    pub fn save(&self) -> Result<()> {
        atomic_write(&self.path, &serde_json::to_vec_pretty(&self.data)?)
    }
    pub fn merge_sessions(&mut self, sessions: Vec<Session>, duplicate_policy: u8) -> usize {
        let mut added = 0;
        for mut s in sessions {
            if let Some(existing) = self
                .data
                .sessions
                .iter_mut()
                .find(|x| x.duplicate_key() == s.duplicate_key())
            {
                if duplicate_policy == 1 {
                    existing.name = s.name;
                    existing.group = s.group;
                    added += 1;
                    continue;
                }
                if duplicate_policy != 2 {
                    continue;
                }
            }
            s.id = Uuid::new_v4().to_string();
            // Legacy Electron ciphertext is deliberately not interpreted as a password.
            s.remember = false;
            self.data.sessions.push(s);
            added += 1;
        }
        added
    }
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("无效的保存路径")?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".jayxterm-{}", Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
pub fn secret(id: &str) -> Result<String> {
    match keyring::Entry::new("JayXTermRust", id)?.get_password() {
        Ok(value) => Ok(value),
        Err(keyring::Error::NoEntry) => Ok(String::new()),
        Err(e) => Err(e).context("无法读取系统凭据库"),
    }
}
pub fn save_secret(id: &str, password: &str) -> Result<()> {
    let entry = keyring::Entry::new("JayXTermRust", id)?;
    if password.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    } else {
        entry
            .set_password(password)
            .context("无法写入系统凭据库；密码未保存")
    }
}
pub fn record_history(data: &mut Data, password: &str) -> Result<()> {
    if !data.settings.save_history || password.is_empty() {
        return Ok(());
    }
    for item in &data.history {
        if zeroize::Zeroizing::new(secret(&item.id)?).as_str() == password {
            return Ok(());
        }
    }
    let id = format!("history-{}", Uuid::new_v4());
    save_secret(&id, password)?;
    let chars: Vec<_> = password.chars().collect();
    let label = if chars.len() > 6 {
        format!(
            "{}••••••{}",
            chars[..2].iter().collect::<String>(),
            chars[chars.len() - 2..].iter().collect::<String>()
        )
    } else {
        "••••••".into()
    };
    data.history.insert(0, PasswordLabel { id, label });
    while data.history.len() > 50 {
        let old = data.history.pop().unwrap();
        save_secret(&old.id, "")?;
    }
    Ok(())
}

pub fn import(path: &Path) -> Result<Vec<Session>> {
    if fs::metadata(path)?.len() > 32 * 1024 * 1024 {
        bail!("导入文件超过 32 MiB");
    }
    let bytes = fs::read(path)?;
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("xts"))
    {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        let mut sessions = Vec::new();
        let mut total = 0;
        for i in 0..archive.len() {
            use std::io::Read;
            let file = archive.by_index(i)?;
            if !file.name().to_lowercase().ends_with(".xsh") {
                continue;
            }
            total += file.size();
            if sessions.len() >= 1000 || total > 32 * 1024 * 1024 {
                bail!("备份解压后过大");
            }
            let name = Path::new(file.name())
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let archive_path = file.name().replace('\\', "/");
            let mut folders: Vec<_> = archive_path.split('/').collect();
            folders.pop();
            if folders
                .first()
                .is_some_and(|s| s.eq_ignore_ascii_case("xshell"))
            {
                folders.remove(0);
            }
            let group = folders.join(" / ");
            let mut raw = Vec::new();
            file.take(32 * 1024 * 1024 + 1).read_to_end(&mut raw)?;
            if raw.len() > 32 * 1024 * 1024 {
                bail!("备份解压后过大");
            }
            let mut imported = import_xshell(&decode_text(&raw), &name)?;
            for session in &mut imported {
                session.group = group.clone();
            }
            sessions.extend(imported);
        }
        return Ok(sessions);
    }
    let text = decode_text(&bytes);
    if text.trim_start().starts_with('{') {
        #[derive(Deserialize)]
        struct Legacy {
            sessions: Vec<Session>,
        }
        let mut imported = serde_json::from_str::<Legacy>(&text)?.sessions;
        for s in &mut imported {
            s.remember = false;
        }
        return Ok(imported);
    }
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("xsh"))
    {
        return import_xshell(
            &text,
            &path.file_stem().unwrap_or_default().to_string_lossy(),
        );
    }
    import_openssh(&text)
}
fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        encoding_rs::UTF_16LE.decode(&bytes[2..]).0.into_owned()
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        encoding_rs::UTF_16BE.decode(&bytes[2..]).0.into_owned()
    } else {
        String::from_utf8(bytes.to_vec())
            .unwrap_or_else(|_| encoding_rs::GBK.decode(bytes).0.into_owned())
            .trim_start_matches('\u{feff}')
            .to_owned()
    }
}
fn import_xshell(text: &str, name: &str) -> Result<Vec<Session>> {
    let fields: BTreeMap<_, _> = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim()))
        .collect();
    let host = fields.get("host").copied().unwrap_or("");
    if host.is_empty() {
        bail!("Xshell 会话缺少主机");
    }
    if fields
        .get("protocol")
        .is_some_and(|p| !["ssh", "ssh2"].contains(&p.to_lowercase().as_str()))
    {
        bail!("只能导入 SSH 会话");
    }
    if fields
        .get("useproxy")
        .is_some_and(|v| ["1", "yes", "true"].contains(&v.to_lowercase().as_str()))
    {
        bail!("请先移除 Xshell 代理配置");
    }
    let encoding = if fields
        .get("encoding")
        .is_some_and(|v| ["gbk", "gb2312", "cp936", "936"].contains(&v.to_lowercase().as_str()))
    {
        "gbk"
    } else {
        "utf-8"
    };
    Ok(vec![Session {
        name: name.into(),
        host: host.into(),
        port: fields.get("port").unwrap_or(&"22").parse()?,
        username: fields.get("username").unwrap_or(&"root").to_string(),
        encoding: encoding.into(),
        ..Session::default()
    }])
}
pub fn import_openssh(text: &str) -> Result<Vec<Session>> {
    let mut result = Vec::new();
    let mut current: Option<Session> = None;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let delimiter = line
            .find(|c: char| c.is_whitespace() || c == '=')
            .context("OpenSSH 配置行缺少值")?;
        let (key, value) = line.split_at(delimiter);
        let value = value.trim().trim_start_matches('=').trim();
        let value = ssh_value(value)?;
        let value = value.as_str();
        match key.to_lowercase().as_str() {
            "include" | "match" | "proxycommand" | "proxyjump" | "certificatefile" => {
                bail!("暂不支持 {key}；请先展开为直接连接配置")
            }
            "host" => {
                if let Some(s) = current.take() {
                    result.push(s);
                }
                if value.contains(['*', '?', '!']) || value.split_whitespace().count() != 1 {
                    bail!("请使用单个明确的 Host 别名");
                }
                current = Some(Session {
                    name: value.into(),
                    host: value.into(),
                    ..Session::default()
                });
            }
            "hostname" => {
                if let Some(s) = &mut current {
                    s.host = value.into();
                }
            }
            "user" => {
                if let Some(s) = &mut current {
                    s.username = value.into();
                }
            }
            "port" => {
                if let Some(s) = &mut current {
                    s.port = value.parse()?;
                }
            }
            "identityfile" => {
                if let Some(s) = &mut current {
                    if !s.private_key_path.is_empty() || value.contains('%') {
                        bail!("每个会话只支持一个明确的 IdentityFile");
                    }
                    s.auth_type = "key".into();
                    s.private_key_path = if let Some(rest) = value.strip_prefix("~/") {
                        directories::BaseDirs::new()
                            .context("找不到主目录")?
                            .home_dir()
                            .join(rest)
                            .to_string_lossy()
                            .into_owned()
                    } else {
                        value.into()
                    };
                }
            }
            _ => {}
        }
    }
    if let Some(s) = current {
        result.push(s);
    }
    if result.is_empty() {
        bail!("没有可导入的会话");
    }
    Ok(result)
}
fn ssh_value(value: &str) -> Result<String> {
    let mut quoted = false;
    let mut output = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' if !quoted => break,
            '"' => quoted = !quoted,
            '\\' if chars.peek().is_some_and(|c| ['"', '\\'].contains(c)) => {
                output.push(chars.next().unwrap())
            }
            _ => output.push(c),
        }
    }
    if quoted {
        bail!("OpenSSH 配置中引号未闭合");
    }
    Ok(output.trim().into())
}
pub fn export_openssh(sessions: &[Session]) -> Result<String> {
    let mut text = String::from("# JayXTerm native; no credentials included\n");
    for (i, s) in sessions.iter().enumerate() {
        for v in [&s.host, &s.username, &s.private_key_path] {
            if v.contains(['\n', '\r', '"', '\0']) {
                bail!("会话包含不能导出的字符");
            }
        }
        text.push_str(&format!(
            "\nHost jayxterm-{}\n  HostName \"{}\"\n  Port {}\n  User \"{}\"\n",
            i + 1,
            s.host,
            s.port,
            s.username
        ));
        if s.auth_type == "key" {
            text.push_str(&format!("  IdentityFile \"{}\"\n", s.private_key_path));
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn openssh_roundtrip_and_unsupported_proxy() {
        let input = "Host demo\n HostName example.org\n Port 2202\n User jay\n IdentityFile \"C:/keys/demo key\"\n";
        let sessions = import_openssh(input).unwrap();
        assert_eq!(sessions[0].port, 2202);
        assert_eq!(
            import_openssh(&export_openssh(&sessions).unwrap()).unwrap()[0].private_key_path,
            "C:/keys/demo key"
        );
        assert!(import_openssh("Host test\n ProxyJump bastion").is_err());
    }
    #[test]
    fn legacy_credentials_never_serialize() {
        let session: Session = serde_json::from_str(
            r#"{"host":"example.org","password":"encrypted-secret","passphrase":"secret"}"#,
        )
        .unwrap();
        let json = serde_json::to_string(&session).unwrap();
        assert!(!json.contains("secret"));
    }
    #[test]
    fn corrupt_config_is_not_overwritten() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("workspace.json"), "broken").unwrap();
        assert!(Store::load(Some(dir.clone())).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("workspace.json")).unwrap(),
            "broken"
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn profile_lock_and_duplicate_import_preserve_authentication() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let mut store = Store::load(Some(dir.clone())).unwrap();
        assert!(Store::load(Some(dir.clone())).is_err());
        let old = Session {
            host: "host.test".into(),
            name: "old".into(),
            auth_type: "key".into(),
            private_key_path: "existing-key".into(),
            remember: true,
            ..Session::default()
        };
        let imported = Session {
            host: "host.test".into(),
            name: "new".into(),
            group: "Imported".into(),
            ..Session::default()
        };
        store.data.sessions.push(old.clone());
        assert_eq!(store.merge_sessions(vec![imported.clone()], 0), 0);
        assert_eq!(store.merge_sessions(vec![imported.clone()], 1), 1);
        assert_eq!(store.data.sessions[0].name, "new");
        assert_eq!(
            store.data.sessions[0].private_key_path,
            old.private_key_path
        );
        assert!(store.data.sessions[0].remember);
        assert_eq!(store.merge_sessions(vec![imported], 2), 1);
        assert_eq!(store.data.sessions.len(), 2);
        assert_ne!(store.data.sessions[0].id, store.data.sessions[1].id);
        drop(store);
        assert!(Store::load(Some(dir.clone())).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn openssh_quoted_values_comments_and_equals() {
        let sessions = import_openssh(
            "Host demo\nHostName=example.org # comment\nIdentityFile=\"C:/keys/test # key\"\n",
        )
        .unwrap();
        assert_eq!(sessions[0].host, "example.org");
        assert_eq!(sessions[0].private_key_path, "C:/keys/test # key");
        assert!(import_openssh("Host demo\nHostName \"unclosed").is_err());
    }
}
