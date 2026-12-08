use std::path::{Path, PathBuf};

pub type Catalog = Vec<(String, String)>;

pub fn scan() -> Catalog {
    let mut roots: Vec<PathBuf> = [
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
