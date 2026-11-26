//! Where the window finds the competition name map.
//!
//! No save holds a competition name — the game renders them from its own database — so every
//! reader that shows one needs a two-column `database_id,name` CSV supplied from outside, the
//! same map `fm import --names` takes. The window has no field or picker for it: it looks in the
//! places below when an import starts, so a file dropped in place is picked up by the next
//! import without a restart.
//!
//! `$FM_SCOUTR_NAMES` names the file outright. Otherwise the map is `names.csv` in the app's data
//! directory, `$XDG_DATA_HOME/fm-scoutr/` or `$HOME/.local/share/fm-scoutr/`. No map anywhere is
//! an ordinary import without names; a map that is there but does not read fails the import,
//! because a run that appears to work and leaves every competition unnamed is the worse trap.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use fm_core::names::CompetitionNames;
use fm_core::paths;

/// The competition names an import should use, or none where no map is in reach.
///
/// Called on the worker thread at import time, never at window start: it reads the environment
/// and the file system as they are now.
pub fn load() -> Result<Option<CompetitionNames>, Error> {
    let Some(path) = choose_path(
        paths::env_override("FM_SCOUTR_NAMES", "FM_SCOUT_NAMES"),
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
    ) else {
        return Ok(None);
    };
    read(&path).map(Some)
}

/// The map file to read, or none where no candidate holds one.
///
/// `override_path` is what a run asked for, so it wins even where it names nothing: an explicit
/// path that goes quiet would import exactly the unnamed competitions the caller tried to avoid.
/// The data directories are defaults rather than requests, so each only matches where its file
/// is there. `$XDG_DATA_HOME` replaces `$HOME/.local/share`, as it does for the catalog's own
/// path, so a stale map in the home directory cannot outlive the move to a data home.
fn choose_path(
    override_path: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return Some(PathBuf::from(path));
    }
    let data = xdg_data_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".local/share")))?;
    let path = paths::data_path(&data, "names.csv");
    path.is_file().then_some(path)
}

/// The map `path` holds, reported once so a run says which names it used.
fn read(path: &Path) -> Result<CompetitionNames, Error> {
    let names = CompetitionNames::read(path).map_err(|source| Error {
        path: path.to_path_buf(),
        source,
    })?;
    println!(
        "fm-scoutr: naming competitions from {} ({} database ids)",
        path.display(),
        names.len()
    );
    Ok(names)
}

/// Why the chosen map did not read, with the file that was tried.
///
/// `CompetitionNames` names only the file's own name in its errors, which leaves a reader
/// guessing which of the candidates was chosen; the import pane shows this line, so it carries
/// the whole path.
#[derive(Debug)]
pub struct Error {
    path: PathBuf,
    source: fm_core::Error,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "competition names {}: {}",
            self.path.display(),
            self.source
        )
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A scratch directory of its own for one test, removed when the test ends. The crate has no
    /// dependency that would provide one, and these tests need real files for the candidate
    /// rules to see.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};

            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "fm-scoutr-names-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create the scratch directory");
            Self(path)
        }

        /// Write `text` at `relative`, returning its path.
        fn write(&self, relative: &str, text: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("a parent directory"))
                .expect("create the map's folder");
            fs::write(&path, text).expect("write the map");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn os(path: &Path) -> Option<OsString> {
        Some(path.as_os_str().to_owned())
    }

    #[test]
    fn a_named_file_wins_over_a_map_in_the_data_directory() {
        let scratch = TempDir::new();
        scratch.write("data/fm-scoutr/names.csv", "1,Data league\n");
        let asked_for = PathBuf::from("/maps/of-my-own/names.csv");
        assert_eq!(
            choose_path(os(&asked_for), os(&scratch.0.join("data")), None),
            Some(asked_for)
        );
    }

    #[test]
    fn a_map_in_the_data_directory_is_used_when_no_file_is_named() {
        let scratch = TempDir::new();
        let map = scratch.write("data/fm-scoutr/names.csv", "1,Data league\n");
        assert_eq!(
            choose_path(
                None,
                os(&scratch.0.join("data")),
                os(&scratch.0.join("home"))
            ),
            Some(map)
        );
    }

    #[test]
    fn the_previous_names_map_is_used_until_the_new_one_exists() {
        let scratch = TempDir::new();
        let old = scratch.write("data/fm-scout/names.csv", "1,Old league\n");
        let data = scratch.0.join("data");
        assert_eq!(choose_path(None, os(&data), None), Some(old));

        let current = scratch.write("data/fm-scoutr/names.csv", "1,New league\n");
        assert_eq!(choose_path(None, os(&data), None), Some(current));
    }

    #[test]
    fn the_home_data_directory_is_used_when_no_data_home_is_set() {
        let scratch = TempDir::new();
        let map = scratch.write("home/.local/share/fm-scoutr/names.csv", "1,Home league\n");
        assert_eq!(
            choose_path(None, None, os(&scratch.0.join("home"))),
            Some(map)
        );
    }

    #[test]
    fn an_empty_data_directory_is_no_map_rather_than_the_next_one() {
        let scratch = TempDir::new();
        scratch.write("home/.local/share/fm-scoutr/names.csv", "1,Home league\n");
        assert_eq!(
            choose_path(
                None,
                os(&scratch.0.join("data")),
                os(&scratch.0.join("home"))
            ),
            None
        );
    }

    #[test]
    fn a_map_that_is_not_there_is_an_error_that_names_its_path() {
        let scratch = TempDir::new();
        let missing = scratch.0.join("fm-scoutr/names.csv");
        let error = read(&missing).expect_err("a missing map is an error");
        assert!(
            error.to_string().contains(&missing.display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn a_map_that_does_not_parse_is_an_error_that_names_its_path() {
        let scratch = TempDir::new();
        let map = scratch.write("names.csv", "1,League\n2,Two,Three\n");
        let error = read(&map).expect_err("a malformed map is an error");
        assert!(
            error.to_string().contains(&map.display().to_string()),
            "{error}"
        );
        assert!(error.to_string().contains("line 2"), "{error}");
    }
}
