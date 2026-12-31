use crate::config::Settings;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
pub mod pingfang;

const MEDIUM: &str = "UI Medium";
const SEMIBOLD: &str = "UI Semibold";

pub fn medium(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

pub fn semibold(text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .family(FontFamily::Name(SEMIBOLD.into()))
        .strong()
}

// Only consider system paths for the current OS. A Windows drive path is
// relative to the working directory on macOS and Linux.
#[cfg(target_os = "macos")]
const SYSTEM_CJK: &[&str] = &[
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/STHeiti Light.ttc",
];
#[cfg(windows)]
const SYSTEM_CJK: &[&str] = &["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"];
#[cfg(not(any(windows, target_os = "macos")))]
const SYSTEM_CJK: &[&str] = &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"];

fn read_font(path: &str) -> Option<FontData> {
    if path.is_empty() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    ttf_parser::Face::parse(&bytes, 0).ok()?;
    Some(FontData::from_owned(bytes))
}

fn system_cjk(path: &str) -> Option<FontData> {
    let bytes = std::fs::read(path).ok()?;
    let faces = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
    let index = (0..faces).find(|&index| {
        ttf_parser::Face::parse(&bytes, index).is_ok_and(|face| {
            "中文会话设置".chars().all(|ch| {
                face.glyph_index(ch)
                    .and_then(|id| face.glyph_bounding_box(id))
                    .is_some()
            })
        })
    })?;
    let mut font = FontData::from_owned(bytes);
    font.index = index;
    // The Hiragino Sans GB ink sits above egui's Latin line box. Align it
    // with Helvetica so text inputs don't clip the top of Chinese glyphs.
    if path.ends_with("/Hiragino Sans GB.ttc") {
        font.tweak.y_offset_factor = 0.20;
    }
    Some(font)
}

pub fn load(ctx: &egui::Context, settings: &Settings) {
    let mut fonts = FontDefinitions::default();
    let terminal = fonts.families.get_mut(&FontFamily::Monospace).unwrap();
    let latin = [
        settings.font_file.as_str(),
        #[cfg(windows)]
        "C:/Windows/Fonts/CascadiaMono.ttf",
        #[cfg(windows)]
        "C:/Windows/Fonts/consola.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];
    if let Some(data) = latin.into_iter().find_map(read_font) {
        fonts.font_data.insert("terminal".into(), data.into());
        terminal.insert(0, "terminal".into());
    }
    if let Some(data) = read_font(&settings.cjk_font_file) {
        fonts.font_data.insert("terminal-cjk".into(), data.into());
        terminal.push("terminal-cjk".into());
    }
    // Share one fallback, without applying the terminal preference to the UI.
    if let Some(data) = SYSTEM_CJK.iter().find_map(|path| system_cjk(path)) {
        fonts.font_data.insert("system-cjk".into(), data.into());
        terminal.push("system-cjk".into());
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "system-cjk".into());
    }
    let ui = [
        #[cfg(windows)]
        "C:/Windows/Fonts/segoeui.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    if let Some(data) = ui.into_iter().find_map(read_font) {
        fonts.font_data.insert("ui-latin".into(), data.into());
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "ui-latin".into());
    }
    for weight in [MEDIUM, SEMIBOLD] {
        let family = fonts.families[&FontFamily::Proportional].clone();
        fonts
            .families
            .insert(FontFamily::Name(weight.into()), family);
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
}

pub type Catalog = Vec<(String, String)>;

pub fn scan() -> Catalog {
    let mut roots: Vec<PathBuf> = [
        #[cfg(windows)]
        "C:/Windows/Fonts",
        "/System/Library/Fonts",
        "/Library/Fonts",
        "/usr/share/fonts",
        "/usr/local/share/fonts",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    if let Some(base) = directories::BaseDirs::new() {
        roots.push(base.home_dir().join(".local/share/fonts"));
        roots.push(base.home_dir().join("Library/Fonts"));
        roots.push(base.data_local_dir().join("Microsoft/Windows/Fonts"));
    }
    let mut fonts = Vec::new();
    for root in roots {
        visit(&root, 0, &mut fonts);
    }
    fonts.sort_by_cached_key(|a| a.0.to_lowercase());
    fonts.dedup_by(|a, b| a.1 == b.1);
    fonts
}

fn visit(path: &Path, level: usize, fonts: &mut Catalog) {
    if level > 8 || fonts.len() >= 3000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            visit(&path, level + 1, fonts);
            continue;
        }
        if !kind.is_file()
            || !path.extension().is_some_and(|e| {
                ["ttf", "otf", "ttc"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            })
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(face) = ttf_parser::Face::parse(&bytes, 0) else {
            continue;
        };
        let name = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == ttf_parser::name_id::FULL_NAME)
            .find_map(|n| n.to_string())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        fonts.push((name, path.to_string_lossy().into_owned()));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn macos_default_ui_and_terminal_cover_chinese() {
    let ctx = egui::Context::default();
    load(&ctx, &Settings::default());
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        ctx.fonts(|fonts| {
            assert!(fonts.has_glyphs(&egui::FontId::proportional(13.0), "设置会话"));
            assert!(fonts.has_glyphs(&egui::FontId::monospace(14.0), "中文日志"));
        });
    });
}
