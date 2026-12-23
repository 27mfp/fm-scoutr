//! Save-copy output paths and patch journal naming for player & squad edits.

use std::path::{Path, PathBuf};

fn stamped(
    dir: &Path,
    save: &Path,
    fmt: &str,
    sep: char,
    make: impl Fn(&str, &str, &str) -> String,
) -> PathBuf {
    let stem = save.file_stem().and_then(|s| s.to_str()).unwrap_or("save");
    let stamp = chrono::Local::now().format(fmt).to_string();
    let candidate = |i: usize| {
        let suffix = if i > 1 {
            format!("{sep}{i}")
        } else {
            String::new()
        };
        dir.join(make(stem, &stamp, &suffix))
    };
    (1usize..).map(candidate).find(|p| !p.exists()).unwrap()
}

pub fn edited_output_path(save: &Path, suffix: &str) -> PathBuf {
    let dir = save.parent().unwrap_or_else(|| Path::new("."));
    let make = |s: &str, t: &str, x: &str| format!("{s} ({suffix} {t}{x}).fm");
    stamped(dir, save, "%Y-%m-%d %H-%M", ' ', make)
}

pub fn journal_path(catalog: &Path, save: &Path) -> PathBuf {
    let dir = catalog.parent().map_or("edits".into(), |p| p.join("edits"));
    let make = |s: &str, t: &str, x: &str| format!("{s}-{t}{x}.jsonl");
    stamped(&dir, save, "%Y-%m-%d-%H%M%S", '-', make)
}
