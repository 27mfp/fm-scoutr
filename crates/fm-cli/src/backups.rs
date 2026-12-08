//! `fm backup`, `fm backups` and `fm restore`: the save's own copies, and putting one back.

use std::path::Path;
use std::process::ExitCode;

use fm_core::backup::{self, Backup};

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    let result = match (command, args) {
        ("backup", [save, options @ ..]) => match keep(options) {
            Some(keep) => taken(save, keep),
            None => return Some(super::usage_error()),
        },
        ("backups", []) => listed(None),
        ("backups", [save]) => listed(Some(save)),
        ("restore", [backup, save, options @ ..]) => match restore_flags(options) {
            Some((force, yes)) => restored(backup, save, force, yes),
            None => return Some(super::usage_error()),
        },
        ("backup" | "backups" | "restore", _) => return Some(super::usage_error()),
        _ => return None,
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            fail!("{error}");
            ExitCode::FAILURE
        }
    })
}

fn taken(save: &str, keep: usize) -> fm_core::Result<()> {
    let (made, evicted) = backup::backup(Path::new(save), &backup::root(), keep)?;
    println!("{}", made.path.display());
    for path in evicted {
        println!("evicted {}", path.display());
    }
    Ok(())
}

fn listed(save: Option<&str>) -> fm_core::Result<()> {
    let root = backup::root();
    let backups = match save {
        Some(save) => backup::list_save(Path::new(save), &root)?,
        None => backup::list(&root)?,
    };
    for backup in backups {
        println!("{}", line(&backup));
    }
    Ok(())
}

/// One backup as one line: when it was taken, whose it is, its date, its size and where it is.
fn line(backup: &Backup) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}",
        backup::timestamp(backup.created),
        backup.save_name,
        backup
            .game_date
            .map(|date| date.to_string())
            .unwrap_or_else(|| String::from("no-date")),
        backup.bytes,
        backup.path.display(),
    )
}

fn restored(backup: &str, save: &str, force: bool, yes: bool) -> fm_core::Result<()> {
    // What is about to be replaced is read first, while it is still there to read.
    let replaced = replaced(save);
    if crate::prompt::should_ask(crate::prompt::interactive(), yes) {
        eprintln!("restore {backup}\nover    {save}: {replaced}");
    }
    crate::prompt::confirm_write(Path::new(save), yes).map_err(fm_core::Error::Patch)?;
    let report = backup::restore(Path::new(backup), Path::new(save), &backup::root(), force)?;
    println!("restored {backup} into {save}");
    println!("replaced {replaced}");
    if let Some(copy) = &report.copy {
        println!("kept {}", copy.path.display());
    }
    for path in &report.evicted {
        println!("evicted {}", path.display());
    }
    Ok(())
}

fn replaced(target: &str) -> String {
    let Ok(container) = fm_core::Container::open(target) else {
        return if Path::new(target).exists() {
            String::from("a file that was not a save")
        } else {
            String::from("nothing; the target is new")
        };
    };
    let date = fm_core::SaveInfo::read(&container)
        .ok()
        .and_then(|info| info.game_date);
    format!(
        "{} at {} ({} bytes)",
        container.save_name,
        date.map(|date| date.to_string())
            .unwrap_or_else(|| String::from("no date")),
        container.file_size(),
    )
}

/// `--keep N`, where a run that keeps no copy is a run that deletes them all.
fn keep(options: &[String]) -> Option<usize> {
    let mut keep = None;
    let mut rest = options.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--keep" if keep.is_none() => {
                keep = Some(
                    rest.next()?
                        .parse::<usize>()
                        .ok()
                        .filter(|keep| *keep >= 1)?,
                );
            }
            _ => return None,
        }
    }
    Some(keep.unwrap_or(backup::DEFAULT_KEEP))
}

/// `[--force] [--yes]`, each at most once, as `(force, yes)`.
fn restore_flags(options: &[String]) -> Option<(bool, bool)> {
    let (mut force, mut yes) = (false, false);
    for option in options {
        match option.as_str() {
            "--force" if !force => force = true,
            "--yes" | "-y" if !yes => yes = true,
            _ => return None,
        }
    }
    Some((force, yes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn keeping_no_copy_is_refused() {
        assert_eq!(keep(&options(&["--keep", "0"])), None);
    }

    #[test]
    fn a_keep_that_does_not_parse_is_refused() {
        assert_eq!(keep(&options(&["--keep", "abc"])), None);
    }

    #[test]
    fn a_keep_without_a_value_is_refused() {
        assert_eq!(keep(&options(&["--keep"])), None);
    }

    #[test]
    fn the_default_keep_is_five() {
        assert_eq!(keep(&options(&[])), Some(5));
    }

    #[test]
    fn force_is_refused_twice() {
        assert_eq!(restore_flags(&options(&["--force", "--force"])), None);
    }

    #[test]
    fn restore_takes_force_and_yes_in_either_order() {
        assert_eq!(restore_flags(&options(&[])), Some((false, false)));
        assert_eq!(
            restore_flags(&options(&["-y", "--force"])),
            Some((true, true))
        );
        assert_eq!(restore_flags(&options(&["--yes", "--yes"])), None);
    }
}
