//! The reader's own lists, kept beside the catalog rather than in any save: `fm shortlist`,
//! `fm notes` and `fm saved-filters`. They read and write the same files as the window, through
//! the same code in `fm-store`.
//!
//! The window loads these files when it starts and writes its whole copy back on its next edit,
//! so a change made here while it is open lasts only until it next stars, notes or saves a
//! filter.

use std::path::Path;
use std::process::ExitCode;

use fm_store::notes::{self, NoteKind};
use fm_store::{saved_filters, shortlist};
use serde_json::json;

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    let result = match command {
        "shortlist" => shortlist_command(&shortlist::data_path(), args),
        "notes" => notes_command(&notes::data_path(), args),
        "saved-filters" => saved_filters_command(&saved_filters::config_path(), args),
        _ => return None,
    };
    Some(match result {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(Failure::Usage) => super::usage_error(),
        Err(Failure::Run(message)) => {
            fail!("{message}");
            ExitCode::FAILURE
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Usage,
    Run(String),
}

/// A write's outcome. A written file carries the warning the module doc explains: the window
/// keeps its own copy and would write it back over this change.
fn written(result: std::io::Result<()>, path: &Path) -> Result<(), Failure> {
    result.map_err(|error| Failure::Run(format!("could not write {}: {error}", path.display())))?;
    warn!("{WINDOW_COPY}");
    Ok(())
}

/// What a change to a file the window also keeps means while the window is open.
pub(super) const WINDOW_COPY: &str = "if the fm-scoutr window is open, restart it before its next edit to this list, or it \
     writes its own copy back over this change";

fn uids(values: &[String]) -> Result<Vec<i64>, Failure> {
    if values.is_empty() {
        return Err(Failure::Usage);
    }
    values
        .iter()
        .map(|value| value.parse().map_err(|_| Failure::Usage))
        .collect()
}

/// `fm shortlist [<career> [add|remove <uid>...]]`.
pub(super) fn shortlist_command(path: &Path, args: &[String]) -> Result<Vec<String>, Failure> {
    let mut list = shortlist::try_load_from(path).map_err(Failure::Run)?;
    match args {
        [] => Ok(list
            .careers()
            .map(|(career, players)| format!("{career}\t{}", players.len()))
            .collect()),
        [career] => Ok(list
            .careers()
            .filter(|(name, _)| name == career)
            .flat_map(|(_, players)| players.iter().map(ToString::to_string))
            .collect()),
        [career, action, values @ ..] if action == "add" || action == "remove" => {
            let mut lines = Vec::new();
            for uid in uids(values)? {
                let changed = if action == "add" {
                    list.add(career, uid)
                } else {
                    list.remove(career, uid)
                };
                let word = match (action.as_str(), changed) {
                    ("add", true) => "added",
                    ("add", false) => "already",
                    (_, true) => "removed",
                    (_, false) => "absent",
                };
                lines.push(format!("{word}\t{uid}"));
            }
            written(shortlist::save_to(path, &list), path)?;
            Ok(lines)
        }
        _ => Err(Failure::Usage),
    }
}

fn kind(text: &str) -> Result<NoteKind, Failure> {
    match text {
        "player" => Ok(NoteKind::Player),
        "club" => Ok(NoteKind::Club),
        _ => Err(Failure::Usage),
    }
}

fn kind_name(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Player => "player",
        NoteKind::Club => "club",
    }
}

/// `fm notes [<career> [player|club <uid> [--set TEXT | --clear]]]`.
pub(super) fn notes_command(path: &Path, args: &[String]) -> Result<Vec<String>, Failure> {
    let mut stored = notes::try_load_from(path).map_err(Failure::Run)?;
    match args {
        [] => Ok(stored
            .careers()
            .map(|career| format!("{career}\t{}", stored.entries(career).len()))
            .collect()),
        [career] => Ok(stored
            .entries(career)
            .into_iter()
            .map(|(kind, uid, text)| {
                json!({"kind": kind_name(kind), "uid": uid, "text": text}).to_string()
            })
            .collect()),
        [career, which, uid, rest @ ..] => {
            let kind = kind(which)?;
            let uid: i64 = uid.parse().map_err(|_| Failure::Usage)?;
            let text = match rest {
                [] => {
                    let note = stored.get(career, kind, uid).ok_or_else(|| {
                        Failure::Run(format!("{career} has no note for {which} {uid}"))
                    })?;
                    return Ok(vec![note.to_owned()]);
                }
                [flag, text] if flag == "--set" => {
                    if text.trim().is_empty() {
                        return Err(Failure::Run(
                            "--set needs text; use --clear to remove a note".into(),
                        ));
                    }
                    text.clone()
                }
                [flag] if flag == "--clear" => String::new(),
                _ => return Err(Failure::Usage),
            };
            let cleared = text.is_empty();
            stored.set(career, kind, uid, text);
            written(notes::save_to(path, &stored), path)?;
            Ok(vec![format!(
                "{}\t{which}\t{uid}",
                if cleared { "cleared" } else { "set" }
            )])
        }
        _ => Err(Failure::Usage),
    }
}

/// `fm saved-filters [remove <name>]`.
pub(super) fn saved_filters_command(path: &Path, args: &[String]) -> Result<Vec<String>, Failure> {
    let mut filters = saved_filters::try_load_from(path).map_err(Failure::Run)?;
    match args {
        [] => Ok(filters
            .filters
            .iter()
            .map(|filter| serde_json::to_string(filter).unwrap_or_default())
            .collect()),
        [action, name] if action == "remove" => {
            if filters.get(name).is_none() {
                return Err(Failure::Run(format!("no saved filter is named {name:?}")));
            }
            filters.remove(name);
            written(saved_filters::save_to(path, &filters), path)?;
            Ok(vec![format!("removed\t{name}")])
        }
        _ => Err(Failure::Usage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("fm-cli-lists-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder.join(format!("{name}.json"))
    }

    #[test]
    fn a_shortlist_is_added_to_listed_and_removed_from() {
        let path = scratch("shortlist");
        assert_eq!(shortlist_command(&path, &[]), Ok(vec![]));
        assert_eq!(
            shortlist_command(&path, &args(&["Benfica", "add", "9", "3", "9"])),
            Ok(args(&["added\t9", "added\t3", "already\t9"]))
        );
        assert_eq!(
            shortlist_command(&path, &args(&["Benfica"])),
            Ok(args(&["3", "9"]))
        );
        assert_eq!(shortlist_command(&path, &[]), Ok(args(&["Benfica\t2"])));
        assert_eq!(
            shortlist_command(&path, &args(&["Benfica", "remove", "3", "4"])),
            Ok(args(&["removed\t3", "absent\t4"]))
        );
        assert_eq!(
            shortlist_command(&path, &args(&["Benfica", "add"])),
            Err(Failure::Usage)
        );
        assert_eq!(
            shortlist_command(&path, &args(&["Benfica", "add", "x"])),
            Err(Failure::Usage)
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_list_that_does_not_parse_is_refused_and_left_alone() {
        let path = scratch("damaged");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ not json").unwrap();
        let refused = shortlist_command(&path, &args(&["Benfica", "add", "9"]));
        assert!(
            matches!(refused, Err(Failure::Run(message)) if message.contains("does not parse"))
        );
        assert!(matches!(notes_command(&path, &[]), Err(Failure::Run(_))));
        assert!(matches!(
            saved_filters_command(&path, &[]),
            Err(Failure::Run(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_empty_list_file_is_an_empty_list() {
        let path = scratch("empty");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"").unwrap();
        assert!(notes_command(&path, &[]).is_ok());
        assert!(shortlist_command(&path, &args(&["Benfica", "add", "9"])).is_ok());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_note_is_set_read_listed_and_cleared() {
        let path = scratch("notes");
        assert_eq!(
            notes_command(
                &path,
                &args(&["Benfica", "player", "7", "--set", "Sign him"])
            ),
            Ok(args(&["set\tplayer\t7"]))
        );
        assert_eq!(
            notes_command(&path, &args(&["Benfica", "player", "7"])),
            Ok(args(&["Sign him"]))
        );
        // Key order depends on whether serde_json's preserve_order is on in this build, so the
        // line is compared as JSON.
        let listed = notes_command(&path, &args(&["Benfica"])).unwrap();
        let line: serde_json::Value = serde_json::from_str(&listed[0]).unwrap();
        assert_eq!(
            line,
            serde_json::json!({"kind": "player", "uid": 7, "text": "Sign him"})
        );
        assert_eq!(notes_command(&path, &[]), Ok(args(&["Benfica\t1"])));
        assert_eq!(
            notes_command(&path, &args(&["Benfica", "player", "7", "--clear"])),
            Ok(args(&["cleared\tplayer\t7"]))
        );
        assert!(matches!(
            notes_command(&path, &args(&["Benfica", "player", "7"])),
            Err(Failure::Run(_))
        ));
        assert_eq!(
            notes_command(&path, &args(&["Benfica", "stadium", "7"])),
            Err(Failure::Usage)
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_saved_filter_is_listed_and_removed_by_name() {
        let path = scratch("saved-filters");
        let mut filters = saved_filters::SavedFilters::default();
        let mut texts: [String; 13] = Default::default();
        texts[2] = "ST".into();
        filters.save(saved_filters::SavedFilter::new(
            "Strikers", &texts, false, false,
        ));
        saved_filters::save_to(&path, &filters).unwrap();

        let listed = saved_filters_command(&path, &[]).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].contains("\"Strikers\""));
        assert!(matches!(
            saved_filters_command(&path, &args(&["remove", "Nope"])),
            Err(Failure::Run(_))
        ));
        assert_eq!(
            saved_filters_command(&path, &args(&["remove", "Strikers"])),
            Ok(args(&["removed\tStrikers"]))
        );
        assert_eq!(saved_filters_command(&path, &[]), Ok(vec![]));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
