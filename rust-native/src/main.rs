#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod config;
mod connection;
mod drag;
mod echo;
mod files;
mod fonts;
mod icons;
mod keys;
mod terminal;
mod theme;
mod verify;

const MIN_WORKSPACE_SIZE: [f32; 2] = [720.0, 480.0];

fn main() {
    if let Err(error) = run() {
        eprintln!("JayXTerm: {error:#}");
        if std::env::args().any(|a| a == "--verify" || a == "--smoke-result" || a == "--qa-keys") {
            std::process::exit(1);
        }
        rfd::MessageDialog::new()
            .set_title("JayXTerm 启动失败")
            .set_description(format!("{error:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
fn run() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(std::path::PathBuf::from)
    };
    let store = config::Store::load(value("--profile"))?;
    if args.iter().any(|a| a == "--qa-keys") {
        let root = store.path.parent().unwrap();
        std::fs::create_dir_all(root)?;
        for (name, rsa, password) in [
            ("id_ed25519", false, ""),
            ("id_ed25519_encrypted", false, "qa-key-passphrase"),
            ("id_rsa", true, ""),
        ] {
            keys::generate(&root.join(name), rsa, password, "JayXTerm QA")?;
        }
        return Ok(());
    }
    if let Some(index) = args.iter().position(|a| a == "--verify") {
        let port = args
            .get(index + 1)
            .ok_or_else(|| anyhow::anyhow!("missing fixture port"))?
            .parse()?;
        return verify::run(port, store.path.parent().unwrap());
    }
    let smoke = value("--smoke-result");
    let preview = args.iter().any(|a| a == "--smoke-welcome");
    let preview_dialog = args
        .windows(2)
        .find(|a| a[0] == "--smoke-dialog")
        .map(|a| a[1].clone());
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size(MIN_WORKSPACE_SIZE)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
                "../../assets/jayxterm.png"
            ))?),
        ..Default::default()
    };
    eframe::run_native("JayXTerm · Rust", options, Box::new(move |cc| {
        if let Some(state) = &cc.wgpu_render_state {
            let info = state.adapter.get_info();
            let diagnostic = serde_json::json!({ "renderer": "wgpu", "adapter": info.name,
                "backend": format!("{:?}", info.backend), "device_type": format!("{:?}", info.device_type),
                "driver": info.driver, "driver_info": info.driver_info, "version": env!("CARGO_PKG_VERSION") });
            if let Some(parent) = store.path.parent() { let _ = config::atomic_write(&parent.join("rendering.json"), &serde_json::to_vec_pretty(&diagnostic)?); }
        }
        Ok(Box::new(app::App::new(cc, store, smoke, preview, preview_dialog)))
    })).map_err(|e| anyhow::anyhow!("{e}"))
}
