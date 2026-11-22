//! `fm patch`: one fixed-width field of a player record, written into a copy of a save.
//!
//! The command exists to make the edit's proof part of the edit: every value is read before and
//! after, the section it belongs to is the only one replaced, the written save is verified
//! against its source for everything the edit did not name, and the field is read back through
//! the same reader that decoded it. A patch that cannot say all four is not a patch.

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use fm_core::patch::{Ability, Edit, GameDb, SECTION, displayed_attribute};
use fm_core::rewrite::{self, EditRange, SectionEdit};
use fm_core::{Container, SaveInfo};

/// One `--set` on the command line, parsed.
struct Set {
    uid: u32,
    field: Field,
    value: u32,
}

/// The fields this build can write, spelled the way the readers name them.
enum Field {
    Current,
    Potential,
    Attribute(String),
}

/// What one `fm patch` invocation asks for.
struct Request {
    save: String,
    out: String,
    sets: Vec<Set>,
    dry_run: bool,
    force: bool,
}

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    if command != "patch" {
        return None;
    }
    let result = match parse(args) {
        Ok(request) => patch(
            Path::new(&request.save),
            Path::new(&request.out),
            &request.sets,
            request.dry_run,
            request.force,
        ),
        Err(message) => Err(message),
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("fm: {message}");
            ExitCode::FAILURE
        }
    })
}

/// `fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...] [--dry-run] [--force]`.
///
/// The output is required and may not be the save itself: nothing here writes in place, because
/// the only copy of a career is the one a reader would be modifying. An output that already
/// exists is refused unless `--force` says to replace it.
fn parse(args: &[String]) -> Result<Request, String> {
    let mut save = None;
    let mut out = None;
    let mut sets = Vec::new();
    let mut dry_run = false;
    let mut force = false;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--out" if out.is_none() => {
                out = Some(rest.next().ok_or("--out needs a path")?.clone())
            }
            "--set" => sets.push(parse_set(
                rest.next().ok_or("--set needs UID.FIELD=VALUE")?,
            )?),
            "--dry-run" if !dry_run => dry_run = true,
            "--force" if !force => force = true,
            flag if flag.starts_with("--") => return Err(format!("{flag} is not an option here")),
            path if save.is_none() => save = Some(path.to_owned()),
            extra => return Err(format!("{extra} is a second save; patch takes one")),
        }
    }
    let save = save.ok_or("patch needs a save to read")?;
    let out = out.ok_or("patch needs --out: it never writes over its own source")?;
    if sets.is_empty() {
        return Err("patch needs at least one --set UID.FIELD=VALUE".into());
    }
    let mut named: Vec<(u32, String)> = Vec::with_capacity(sets.len());
    for set in &sets {
        let name = (set.uid, set.field.name());
        if named.contains(&name) {
            return Err(format!(
                "uid {} {} is named twice; a patch takes one value per field",
                name.0, name.1
            ));
        }
        named.push(name);
    }
    Ok(Request {
        save,
        out,
        sets,
        dry_run,
        force,
    })
}

/// `12306.ability.current=180`, and the two other field names a patch can name.
fn parse_set(text: &str) -> Result<Set, String> {
    let (target, value) = text
        .rsplit_once('=')
        .ok_or_else(|| format!("{text:?} is not UID.FIELD=VALUE"))?;
    let value: u32 = value
        .parse()
        .map_err(|_| format!("{value:?} is not a number a field can hold"))?;
    let (uid, field) = target
        .split_once('.')
        .ok_or_else(|| format!("{target:?} is not UID.FIELD"))?;
    let uid: u32 = uid
        .parse()
        .map_err(|_| format!("{uid:?} is not a player uid"))?;
    let field = match field {
        "ability.current" => Field::Current,
        "ability.potential" => Field::Potential,
        name if name.starts_with("attribute.") => {
            let attribute = &name["attribute.".len()..];
            if attribute.is_empty() {
                return Err(String::from("attribute needs a name: attribute.<name>"));
            }
            Field::Attribute(attribute.to_owned())
        }
        other => {
            return Err(format!(
                "{other:?} is not a field this build writes; it writes ability.current, \
                 ability.potential and attribute.<name>"
            ));
        }
    };
    Ok(Set { uid, field, value })
}

fn patch(save: &Path, out: &Path, sets: &[Set], dry_run: bool, force: bool) -> Result<(), String> {
    let started = Instant::now();
    let (container, info) = crate::open_save(save).map_err(|error| error.to_string())?;
    let mut db = GameDb::read(&container, &info).map_err(|error| error.to_string())?;
    let located = started.elapsed();

    let mut edits = Vec::with_capacity(sets.len());
    let mut unchanged = 0;
    for set in sets {
        let edit = write(&mut db, set)?;
        if edit.before == edit.after {
            unchanged += 1;
            println!(
                "uid {}\t{}\talready {}",
                set.uid,
                field_name(set),
                render(set, &edit)
            );
        } else {
            println!(
                "uid {}\t{}\t{}",
                set.uid,
                field_name(set),
                render(set, &edit)
            );
            println!(
                "\t{} offset {}: {:02x?} -> {:02x?}",
                SECTION, edit.offset, edit.before, edit.after
            );
        }
        edits.push(edit);
    }
    if dry_run {
        if unchanged == sets.len() {
            println!("dry run: nothing to write; every field already holds the value asked for");
        } else {
            println!(
                "dry run: {} edit(s) in {SECTION} after {:.2} s of reading; nothing written",
                edits.len(),
                located.as_secs_f64()
            );
        }
        return Ok(());
    }
    if unchanged == sets.len() {
        return Err(String::from(
            "nothing to write: every field already holds the value asked for",
        ));
    }
    // One entry per section, not one per edit: a verification names a section once and allows
    // several ranges inside it, because two fields of one section are one replacement.
    let mut ranges: Vec<EditRange> = Vec::new();
    for edit in &edits {
        match ranges.iter_mut().find(|range| range.name == edit.section) {
            Some(range) => range.ranges.push(edit.range()),
            None => ranges.push(EditRange {
                name: String::from(edit.section),
                ranges: vec![edit.range()],
            }),
        }
    }

    let section = SectionEdit {
        name: String::from(SECTION),
        decompressed: db.into_bytes(),
    };
    let rewriting = Instant::now();
    let existing = if force {
        rewrite::Existing::Replace
    } else {
        rewrite::Existing::Refuse
    };
    // Both checks run on the staged candidate, before it is published: a save that fails either
    // is deleted, and the output path keeps whatever it held. Each phase times itself where it
    // runs, so the time to write is what is left of the call once the checks are taken out.
    let mut verified = Duration::ZERO;
    let mut reread_in = Duration::ZERO;
    let report = rewrite::rewrite_checked(
        save,
        out,
        std::slice::from_ref(&section),
        existing,
        |candidate| {
            let verifying = Instant::now();
            verify_edited(save, candidate, &ranges).map_err(rewrite::Error::Mismatch)?;
            verified = verifying.elapsed();

            let rereading = Instant::now();
            reread(candidate, sets).map_err(rewrite::Error::Mismatch)?;
            reread_in = rereading.elapsed();
            Ok(())
        },
    )
    .map_err(|error| error.to_string())?;
    let rewritten = rewriting.elapsed().saturating_sub(verified + reread_in);

    println!(
        "wrote {} ({} bytes, {} entries) in {:.2} s; verified in {:.2} s; read back in {:.2} s",
        out.display(),
        report.bytes,
        report.entries,
        rewritten.as_secs_f64(),
        verified.as_secs_f64(),
        reread_in.as_secs_f64(),
    );
    Ok(())
}

/// Apply one `--set` and return what moved.
fn write(db: &mut GameDb, set: &Set) -> Result<Edit, String> {
    let result = match &set.field {
        Field::Current => db.set_ability_current(set.uid, set.value),
        Field::Potential => db.set_ability_potential(set.uid, set.value),
        Field::Attribute(name) => db.set_attribute(set.uid, name, set.value),
    };
    result.map_err(|error| error.to_string())
}

fn field_name(set: &Set) -> String {
    match &set.field {
        Field::Current => String::from("ability.current"),
        Field::Potential => String::from("ability.potential"),
        Field::Attribute(name) => format!("attribute.{name}"),
    }
}

impl Field {
    /// The field's own name, which is also how a duplicate `--set` is recognised.
    fn name(&self) -> String {
        match self {
            Field::Current => String::from("ability.current"),
            Field::Potential => String::from("ability.potential"),
            Field::Attribute(name) => format!("attribute.{name}"),
        }
    }
}

/// The value as the reader would read it: an ability is the number itself, an attribute is the
/// level a profile shows rather than the byte that stores it.
fn render(set: &Set, edit: &Edit) -> String {
    match set.field {
        Field::Attribute(_) => format!(
            "{} -> {}",
            displayed_attribute(edit.before[0]),
            displayed_attribute(edit.after[0])
        ),
        _ => {
            let before = u16::from_le_bytes([edit.before[0], edit.before[1]]);
            let after = u16::from_le_bytes([edit.after[0], edit.after[1]]);
            format!("{before} -> {after}")
        }
    }
}

/// Verify the written save against its source, allowing only the ranges the edits name.
fn verify_edited(save: &Path, out: &Path, ranges: &[EditRange]) -> Result<(), String> {
    rewrite::verify(save, out, ranges).map_err(|error| error.to_string())?;
    println!("\tsections other than {SECTION} are byte-identical to the source");
    Ok(())
}

/// Read the written save back through the same reader that decoded it, so the last word on an
/// edit is the reader's and not the writer's.
fn reread(out: &Path, sets: &[Set]) -> Result<(), String> {
    let container = Container::open(out).map_err(|error| error.to_string())?;
    let info = SaveInfo::read(&container).map_err(|error| error.to_string())?;
    let db = GameDb::read(&container, &info).map_err(|error| error.to_string())?;
    for set in sets {
        let read_back = match &set.field {
            Field::Current => db
                .ability(set.uid)
                .map(|ability| ability.current.to_string()),
            Field::Potential => {
                db.ability(set.uid)
                    .map(|ability: Ability| match ability.potential {
                        Some(value) => value.to_string(),
                        None => String::from("a range code"),
                    })
            }
            Field::Attribute(name) => db.attribute(set.uid, name).map(|value| value.to_string()),
        }
        .map_err(|error| error.to_string())?;
        let expected = set.value.to_string();
        if read_back != expected {
            return Err(format!(
                "the written save reads {} as {read_back}, not {expected}",
                field_name(set)
            ));
        }
        println!(
            "\tread back uid {} {} = {read_back}",
            set.uid,
            field_name(set)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_patch_without_an_output_is_refused() {
        assert!(parse(&args(&["save.fm", "--set", "1.ability.current=5"])).is_err());
    }

    #[test]
    fn a_patch_that_names_one_field_twice_is_refused() {
        let refused = parse(&args(&[
            "save.fm",
            "--out",
            "new.fm",
            "--set",
            "1.ability.current=41",
            "--set",
            "1.ability.current=42",
        ]));
        assert!(refused.is_err());
    }

    #[test]
    fn an_attribute_without_a_name_is_refused() {
        assert!(parse_set("1.attribute.=5").is_err());
    }

    #[test]
    fn a_value_that_overflows_the_field_is_refused() {
        assert!(parse_set("1.ability.current=4294967296").is_err());
    }

    #[test]
    fn a_dry_run_that_changes_nothing_is_still_a_patch_request() {
        let request = parse(&args(&[
            "save.fm",
            "--out",
            "new.fm",
            "--set",
            "1.ability.current=40",
            "--dry-run",
        ]))
        .expect("a clean dry run parses");
        assert!(request.dry_run);
        assert_eq!(request.sets.len(), 1);
    }

    #[test]
    fn a_field_name_that_this_build_does_not_write_is_refused() {
        assert!(parse_set("1.something.else=5").is_err());
    }
}
