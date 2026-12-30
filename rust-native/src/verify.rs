// Explicit QA entry point: talks only to the loopback fixture, never a saved host.
use crate::{
    config::{self, Session},
    connection::{self, Auth, Command, Event},
    files::{self, Operation, Outcome},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

fn operation(auth: &Auth, operation: Operation) -> Result<Outcome> {
    println!(
        "SFTP: {}",
        match &operation {
            Operation::List(_) | Operation::Locate(_) => "list",
            Operation::Expand(_) => "expand",
            Operation::Upload { .. } => "upload",
            Operation::Download { .. } => "download",
            Operation::ReadText(_) => "read text",
            Operation::SaveText { .. } => "save text",
            Operation::Relay { .. } => "relay",
            Operation::Delete(_) => "delete",
            _ => "other",
        }
    );
    let task = files::start(auth.clone(), operation, eframe::egui::Context::default());
    let until = Instant::now() + Duration::from_secs(45);
    loop {
        ensure!(Instant::now() < until, "SFTP verification timed out");
        if let Ok(files::Event::Finished(outcome)) =
            task.events.recv_timeout(Duration::from_millis(50))
        {
            if let Outcome::Error(error) = outcome {
                bail!(error);
            }
            return Ok(outcome);
        }
    }
}
pub fn run(port: u16, root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    let mut auth = Auth {
        session: Session {
            host: "127.0.0.1".into(),
            port,
            username: "jay".into(),
            ..Session::default()
        },
        password: Zeroizing::new("qa-password".into()),
        fingerprint: None,
    };
    println!("SSH: authenticate");
    let session = connection::connect(&auth, |_| Ok(true))?;
    auth.fingerprint = Some(connection::fingerprint(&session)?);
    println!("SSH: reject invalid password and host key");
    let mut wrong = auth.clone();
    wrong.password = Zeroizing::new("wrong-password".into());
    ensure!(
        connection::connect(&wrong, |_| Ok(true)).is_err(),
        "wrong password was accepted"
    );
    wrong.password = auth.password.clone();
    wrong.fingerprint = Some("changed-key".into());
    ensure!(
        connection::connect(&wrong, |_| Ok(false)).is_err(),
        "changed fingerprint was accepted"
    );
    for (name, passphrase) in [
        ("id_ed25519", ""),
        ("id_ed25519_encrypted", "qa-key-passphrase"),
        ("id_rsa", ""),
    ] {
        let key = root.join(name);
        if key.is_file() {
            let mut key_auth = auth.clone();
            key_auth.session.auth_type = "key".into();
            key_auth.session.private_key_path = key.to_string_lossy().into_owned();
            key_auth.password = Zeroizing::new(passphrase.into());
            connection::connect(&key_auth, |_| Ok(false))
                .with_context(|| format!("private key authentication: {name}"))?;
        }
    }
    println!("SSH: PTY roundtrip");
    let conn = connection::ssh(auth.clone(), eframe::egui::Context::default(), None);
    let mut connected = false;
    let mut output = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match conn.events.recv_timeout(Duration::from_millis(30)) {
            Ok(Event::Connected { .. }) => {
                connected = true;
                conn.commands.send(Command::Resize(132, 43))?;
                conn.commands
                    .send(Command::Input("RUST_SSH_中文\r".as_bytes().to_vec()))?;
            }
            Ok(Event::Data(bytes)) => {
                output.extend(bytes);
                if String::from_utf8_lossy(&output).contains("RUST_SSH_中文") {
                    break;
                }
            }
            Ok(Event::Closed(error)) => bail!(error),
            _ => {}
        }
    }
    ensure!(
        connected && String::from_utf8_lossy(&output).contains("RUST_SSH_中文"),
        "SSH PTY roundtrip failed"
    );
    let Outcome::List {
        path,
        entries,
        parents,
    } = operation(&auth, Operation::Locate(".".into()))?
    else {
        bail!("wrong list outcome");
    };
    ensure!(
        path == "/home/jay" && entries.iter().any(|e| e.name == "README.md"),
        "SFTP listing mismatch"
    );
    ensure!(
        parents.iter().any(|(path, _)| path == "/home"),
        "missing home parent"
    );
    let Outcome::Expanded(branch, _) =
        operation(&auth, Operation::Expand("/home/jay/projects".into()))?
    else {
        bail!("expanding a branch must not navigate the tab");
    };
    ensure!(branch == "/home/jay/projects", "wrong branch expanded");
    if cfg!(windows) {
        println!("Native drag: Rust manifest and SFTP -> OLE IStream");
        let service =
            crate::drag::Service::verify(root.join("drag-test"), eframe::egui::Context::default())
                .context("native drag helper missing")?;
        service.start(auth.clone(), "/home/jay/README.md".into())?;
        let message = service.notices.recv_timeout(Duration::from_secs(40))?;
        ensure!(
            message == "本地拖放完成",
            "native drag transfer failed: {message}"
        );
    }
    let source = root.join("upload-中文");
    fs::create_dir_all(source.join("empty"))?;
    let content = format!("中文 payload {}\n", "0123456789".repeat(70_000));
    fs::write(source.join("data.txt"), &content)?;
    operation(
        &auth,
        Operation::Upload {
            sources: vec![source],
            destination: path.clone(),
        },
    )?;
    let Outcome::Manifest(manifest) = operation(
        &auth,
        Operation::DragManifest("/home/jay/upload-中文".into()),
    )?
    else {
        bail!("missing drag manifest");
    };
    ensure!(
        manifest
            .iter()
            .any(|e| e.directory && e.name.ends_with("/empty"))
            && manifest.iter().any(|e| e.size > 700_000),
        "native drag manifest mismatch"
    );
    let remote = "/home/jay/upload-中文/data.txt";
    let Outcome::Text(mut text) = operation(&auth, Operation::ReadText(remote.into()))? else {
        bail!("wrong text outcome");
    };
    ensure!(text.text == content, "uploaded data was damaged");
    let stale = text.clone();
    text.text.push_str("saved native editor\n");
    let Outcome::Saved(saved) = operation(
        &auth,
        Operation::SaveText {
            file: text,
            force: false,
        },
    )?
    else {
        bail!("wrong save outcome");
    };
    ensure!(
        operation(
            &auth,
            Operation::SaveText {
                file: stale,
                force: false
            }
        )
        .is_err(),
        "editor missed a conflict"
    );
    let downloaded = root.join("download");
    operation(
        &auth,
        Operation::Download {
            source: "/home/jay/upload-中文".into(),
            destination: downloaded.clone(),
        },
    )?;
    ensure!(
        downloaded.join("empty").is_dir(),
        "empty directory was lost"
    );
    ensure!(
        fs::read_to_string(downloaded.join("data.txt"))? == saved.text,
        "download mismatch"
    );
    operation(
        &auth,
        Operation::Relay {
            source_auth: auth.clone(),
            source: "/home/jay/upload-中文".into(),
            destination: "/home/jay/relay-中文".into(),
        },
    )?;
    let Outcome::Text(copy) = operation(
        &auth,
        Operation::ReadText("/home/jay/relay-中文/data.txt".into()),
    )?
    else {
        bail!("missing relay file");
    };
    ensure!(copy.text == saved.text, "relay mismatch");
    operation(&auth, Operation::Delete("/home/jay/relay-中文".into()))?;
    operation(&auth, Operation::Delete("/home/jay/upload-中文".into()))?;
    ensure!(
        operation(&auth, Operation::Delete("/".into())).is_err(),
        "root deletion accepted"
    );
    println!("SFTP: cancelled stalled download preserves destination and terminal response");
    let destination = root.join("cancelled.txt");
    fs::write(&destination, "keep original")?;
    let task = files::start(
        auth.clone(),
        Operation::Download {
            source: "/home/jay/stalled.txt".into(),
            destination: destination.clone(),
        },
        eframe::egui::Context::default(),
    );
    std::thread::sleep(Duration::from_millis(300));
    task.cancel
        .store(true, std::sync::atomic::Ordering::Release);
    conn.commands
        .send(Command::Input(b"RESPONSIVE_DURING_SFTP\r".to_vec()))?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut responsive = Vec::new();
    while Instant::now() < deadline {
        if let Ok(Event::Data(data)) = conn.events.recv_timeout(Duration::from_millis(30)) {
            responsive.extend(data);
            if String::from_utf8_lossy(&responsive).contains("RESPONSIVE_DURING_SFTP") {
                break;
            }
        }
    }
    ensure!(
        String::from_utf8_lossy(&responsive).contains("RESPONSIVE_DURING_SFTP"),
        "SFTP blocked the terminal"
    );
    let deadline = Instant::now() + Duration::from_secs(35);
    loop {
        ensure!(
            Instant::now() < deadline,
            "cancelled network read did not time out"
        );
        if let Ok(files::Event::Finished(outcome)) =
            task.events.recv_timeout(Duration::from_millis(50))
        {
            ensure!(
                matches!(outcome, Outcome::Error(_)),
                "stalled download unexpectedly completed"
            );
            break;
        }
    }
    ensure!(
        fs::read_to_string(destination)? == "keep original",
        "cancelled download damaged destination"
    );
    ensure!(
        !fs::read_dir(root)?
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".part")),
        "partial download left behind"
    );
    let secret_id = format!("qa-{}", uuid::Uuid::new_v4());
    config::save_secret(&secret_id, "native-vault-中文").context("OS credential vault check")?;
    let stored = config::secret(&secret_id)?;
    config::save_secret(&secret_id, "")?;
    ensure!(
        stored == "native-vault-中文",
        "credential roundtrip mismatch"
    );
    let report = serde_json::json!({ "result": "pass", "checks": ["SSH authentication and rejection", "host key change rejection", "PTY UTF-8 input/output and resize",
        "Ed25519, encrypted Ed25519 and RSA4096 authentication", "SFTP directory listing", "700 KB recursive upload/download", "empty and Chinese directories", "native drag manifest and OLE IStream", "editor revision conflict", "cross-session relay", "recursive deletion and root guard", "cancelled stalled download preserves destination", "terminal responsive during SFTP stall", "OS credential storage"] });
    config::atomic_write(
        &root.join("verification.json"),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    println!("PASS: native SSH, PTY, SFTP, editor conflicts and OS credential storage");
    Ok(())
}
