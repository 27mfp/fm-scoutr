//! `fm saves`: every save this machine holds, found by the walk the window uses, newest first.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use fm_core::{Container, SaveInfo, backup};
use serde_json::json;

use super::progress::{Spinner, stderr_is_terminal};

/// What `fm saves` was asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) json: bool,
    /// The aligned table even when stdout is not a terminal.
    pub(super) text: bool,
    /// Folders to search instead of the ones this machine's environment names.
    pub(super) roots: Vec<PathBuf>,
}

impl Request {
    pub(super) fn parse(options: &[String]) -> Option<Self> {
        let mut request = Self::default();
        let mut rest = options.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--json" if !request.json && !request.text => request.json = true,
                "--text" if !request.text && !request.json => request.text = true,
                "--root" => request.roots.push(PathBuf::from(rest.next()?)),
                _ => return None,
            }
        }
        Some(request)
    }
}

/// One save as a scan reads it: its file facts, and what its metadata says or why it would not
/// open.
pub(super) struct Found {
    path: PathBuf,
    name: String,
    bytes: u64,
    modified: Option<SystemTime>,
    info: Result<SaveInfo, String>,
}

impl Found {
    fn read(path: &Path) -> Self {
        let metadata = std::fs::metadata(path).ok();
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (name, info) = match Container::open(path) {
            Ok(container) => (
                container.save_name.clone(),
                SaveInfo::read(&container).map_err(|error| error.to_string()),
            ),
            Err(error) => (stem, Err(error.to_string())),
        };
        Self {
            path: path.to_path_buf(),
            name,
            bytes: metadata.as_ref().map_or(0, std::fs::Metadata::len),
            modified: metadata.and_then(|metadata| metadata.modified().ok()),
            info,
        }
    }

    fn json(&self) -> String {
        let info = self.info.as_ref().ok();
        json!({
            "path": self.path.to_string_lossy(),
            "name": self.name,
            "file_size": self.bytes,
            "modified": self.modified.map(iso_time),
            "game": info.map(|info| &info.game),
            "build": info.map(|info| &info.build),
            "build_number": info.map(|info| info.build_number),
            "known_build": info.map(|info| info.known_build),
            "game_date": info.and_then(|info| info.game_date).map(|date| date.to_string()),
            "error": self.info.as_ref().err(),
        })
        .to_string()
    }

    /// The listing's cells; a terminal table writes the home folder as `~`.
    fn cells(&self, aligned: bool) -> Vec<Option<String>> {
        let (game, date) = match &self.info {
            Ok(info) => (
                info.game.clone(),
                info.game_date.map(|date| date.to_string()),
            ),
            Err(_) => ("?".to_owned(), Some("unreadable".to_owned())),
        };
        vec![
            self.modified.map(iso_time),
            Some(game),
            date,
            Some(self.name.clone()),
            Some(format!("{:.1} MB", self.bytes as f64 / 1_048_576.0)),
            Some(if aligned {
                super::table::home_relative(&self.path.to_string_lossy())
            } else {
                self.path.display().to_string()
            }),
        ]
    }
}

pub(super) fn run(args: &[String]) -> ExitCode {
    let Some(request) = Request::parse(args) else {
        return super::usage_error();
    };
    let roots = if request.roots.is_empty() {
        fm_core::saves::roots()
    } else {
        request.roots
    };
    if roots.is_empty() {
        fail!("no save folders found; set FM_SCOUTR_SAVES or pass --root");
        return ExitCode::FAILURE;
    }
    let spinner = Spinner::start(
        stderr_is_terminal(),
        super::style::err(),
        "looking for saves",
    );
    let paths = fm_core::saves::find(&roots);
    let mut found = Vec::with_capacity(paths.len());
    for (at, path) in paths.iter().enumerate() {
        spinner.message(format!("reading saves {}/{}", at + 1, paths.len()));
        found.push(Found::read(path));
    }
    spinner.clear();
    newest_first(&mut found);
    if request.json {
        for save in &found {
            println!("{}", save.json());
        }
    } else {
        use super::table::{Column, print_listing, stdout_is_terminal};
        let aligned = request.text || stdout_is_terminal();
        let columns = [
            Column::text("Modified", 20),
            Column::text("Game", 8),
            Column::text("Date", 10),
            Column::text("Career", 40),
            Column::number("Size"),
            Column::text("Path", usize::MAX),
        ];
        let rows: Vec<_> = found.iter().map(|save| save.cells(aligned)).collect();
        print_listing(&columns, &rows, aligned);
    }
    note!(
        "{} save(s) in {} folder(s): {}",
        found.len(),
        roots.len(),
        roots
            .iter()
            .map(|root| root.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    ExitCode::SUCCESS
}

/// A file time as ISO 8601 UTC to the second, `2026-12-07T05:19:17Z`, from the compact stamp
/// backups are named by.
fn iso_time(at: SystemTime) -> String {
    let stamp = backup::timestamp(at);
    let part = |range: std::ops::Range<usize>| stamp.get(range).unwrap_or_default();
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        part(0..4),
        part(4..6),
        part(6..8),
        part(9..11),
        part(11..13),
        part(13..15)
    )
}

/// Newest write first; a file whose time cannot be read goes last, and ties keep walk order.
fn newest_first(found: &mut [Found]) {
    found.sort_by_key(|save| std::cmp::Reverse(save.modified));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn roots_repeat_and_json_does_not() {
        assert_eq!(
            Request::parse(&options(&["--root", "/a", "--json", "--root", "/b"])),
            Some(Request {
                json: true,
                text: false,
                roots: vec![PathBuf::from("/a"), PathBuf::from("/b")],
            })
        );
        assert_eq!(Request::parse(&options(&["--json", "--json"])), None);
        assert_eq!(Request::parse(&options(&["--text", "--json"])), None);
        assert_eq!(Request::parse(&options(&["--root"])), None);
        assert_eq!(Request::parse(&options(&["--limit", "3"])), None);
    }

    #[test]
    fn a_file_that_is_not_a_save_is_listed_with_its_error() {
        let folder = std::env::temp_dir().join(format!("fm-cli-saves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("broken.fm");
        std::fs::write(&path, b"not a save").unwrap();

        let found = Found::read(&path);
        assert_eq!(found.name, "broken");
        assert!(found.info.is_err());
        let line: serde_json::Value = serde_json::from_str(&found.json()).unwrap();
        assert_eq!(line["file_size"], 10);
        assert_eq!(line["game"], serde_json::Value::Null);
        assert!(line["error"].is_string());
        assert!(found.cells(false).contains(&Some("unreadable".to_owned())));

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_newest_save_comes_first_and_an_unknown_time_last() {
        let at = |seconds| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds));
        let save = |name: &str, modified| Found {
            path: PathBuf::from(name),
            name: name.to_owned(),
            bytes: 0,
            modified,
            info: Err(String::new()),
        };
        let mut found = vec![
            save("old", at(1)),
            save("unknown", None),
            save("new", at(2)),
        ];
        newest_first(&mut found);
        let names: Vec<&str> = found.iter().map(|save| save.name.as_str()).collect();
        assert_eq!(names, ["new", "old", "unknown"]);
    }

    #[test]
    fn a_file_time_is_iso_8601_to_the_second() {
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_796_620_757_204);
        assert_eq!(iso_time(at), "2026-12-07T05:19:17Z");
    }
}
