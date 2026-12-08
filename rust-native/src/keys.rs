use anyhow::{Context, Result, bail};
use ssh_key::{
    Algorithm, LineEnding, PrivateKey,
    private::{KeypairData, RsaKeypair},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn new_private_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .context("不能创建私钥文件；不会覆盖已有文件")?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let result = (|| -> Result<()> {
            let who = std::process::Command::new("whoami.exe")
                .args(["/user", "/fo", "csv", "/nh"])
                .creation_flags(0x08000000)
                .output()?;
            let output = String::from_utf8_lossy(&who.stdout);
            let sid = output
                .split(',')
                .nth(1)
                .map(|s| s.trim().trim_matches('"'))
                .filter(|s| s.starts_with("S-1-"))
                .context("无法确定当前 Windows 用户")?;
            let status = std::process::Command::new("icacls.exe")
                .arg(path)
                .args(["/inheritance:r", "/grant:r", &format!("*{sid}:(F)")])
                .creation_flags(0x08000000)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()?;
            if !status.success() {
                bail!("无法限制私钥的访问权限");
            }
            Ok(())
        })();
        if let Err(e) = result {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e);
        }
    }
    Ok(file)
}
pub fn generate(path: &Path, rsa: bool, passphrase: &str, comment: &str) -> Result<PathBuf> {
    let public_path = PathBuf::from(format!("{}.pub", path.display()));
    if path.exists() || public_path.exists() {
        bail!("私钥或公钥文件已存在，不会覆盖");
    }
    let mut rng = rand::rngs::OsRng;
    let mut key = if rsa {
        PrivateKey::new(
            KeypairData::Rsa(RsaKeypair::random(&mut rng, 4096)?),
            comment,
        )?
    } else {
        PrivateKey::random(&mut rng, Algorithm::Ed25519)?
    };
    key.set_comment(comment);
    let public = key.public_key().to_openssh()?;
    if !passphrase.is_empty() {
        key = key.encrypt(&mut rng, passphrase)?;
    }
    let encoded = key.to_openssh(LineEnding::LF)?;
    let mut file = new_private_file(path)?;
    let result = (|| -> Result<()> {
        file.write_all(encoded.as_bytes())?;
        file.sync_all()?;
        let mut public_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&public_path)?;
        writeln!(public_file, "{public}")?;
        public_file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result?;
    Ok(public_path)
}
pub fn public_key(path: &Path, passphrase: &str) -> Result<String> {
    let public_path = PathBuf::from(format!("{}.pub", path.display()));
    if public_path.exists() {
        return Ok(ssh_key::PublicKey::read_openssh_file(&public_path)?.to_openssh()?);
    }
    let key = PrivateKey::read_openssh_file(path)?;
    let key = if key.is_encrypted() {
        key.decrypt(passphrase)?
    } else {
        key
    };
    Ok(key.public_key().to_openssh()?)
}
pub fn encrypted(path: &Path) -> bool {
    PrivateKey::read_openssh_file(path)
        .map(|key| key.is_encrypted())
        .unwrap_or_else(|_| fs::read_to_string(path).is_ok_and(|text| text.contains("ENCRYPTED")))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_key_roundtrip_and_no_overwrite() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("id_ed25519");
        generate(&path, false, "test-passphrase", "native-qa").unwrap();
        assert!(encrypted(&path));
        assert!(
            PrivateKey::read_openssh_file(&path)
                .unwrap()
                .decrypt("wrong")
                .is_err()
        );
        assert!(
            public_key(&path, "test-passphrase")
                .unwrap()
                .starts_with("ssh-ed25519 ")
        );
        assert!(generate(&path, false, "", "overwrite").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
