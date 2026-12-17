//! `fm patch`: fixed-width fields of a player record, written into a copy of a save.
//!
//! The command exists to make the edit's proof part of the edit: every value is read before and
//! after, the section it belongs to is the only one replaced, the written save is verified
//! against its source for everything the edit did not name, and the field is read back through
//! the same reader that decoded it. A patch that cannot say all four is not a patch.
//!
//! `fm undo` is the other direction: it reads a patch's journal, checks that the journaled output
//! still hashes to what the journal records, and writes the before bytes back into a new copy.

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use fm_core::Container;
use fm_core::SaveInfo;
use fm_core::patch::{
    Edit, Field, GameDb, PatchValue, Preset, PresetField, PresetOp, SECTION, apply_preset,
    builtin_preset, builtin_presets, undo as core_undo,
};
use fm_store::custom_presets::{self, CustomOp, SavedPreset, SavedPresetField};

/// One `--set` on the command line, parsed.
struct Set {
    uid: u32,
    field: Field,
    value: PatchValue,
}

/// What one `fm patch` invocation asks for.
struct Request {
    save: String,
    out: String,
    sets: Vec<Set>,
    dry_run: bool,
    force: bool,
    journal: Option<String>,
    allow_borrowed_layout: bool,
    yes: bool,
}

/// What one `fm undo` invocation asks for.
struct UndoRequest {
    journal: String,
    out: String,
    force: bool,
    yes: bool,
}

/// What one `fm bulk` invocation asks for.
struct BulkRequest {
    save: String,
    out: String,
    preset: String,
    uids: Vec<u32>,
    force: bool,
    journal: Option<String>,
    allow_borrowed_layout: bool,
    yes: bool,
}

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    let result = match command {
        "patch" => match parse(args) {
            Ok(request) => patch(&request),
            Err(message) => Err(message),
        },
        "undo" => match parse_undo(args) {
            Ok(request) => undo(
                Path::new(&request.journal),
                Path::new(&request.out),
                request.force,
                request.yes,
            ),
            Err(message) => Err(message),
        },
        "presets" => presets(args),
        "bulk" => match parse_bulk(args) {
            Ok(request) => bulk(&request),
            Err(message) => Err(message),
        },
        _ => return None,
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            fail!("{message}");
            ExitCode::FAILURE
        }
    })
}

/// `fm patch <save.fm> --out <new.fm> --set UID.FIELD=VALUE [--set ...] [--dry-run] [--force]
/// [--journal <path>] [--allow-borrowed-layout] [--yes]`.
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
    let mut journal = None;
    let mut allow_borrowed_layout = false;
    let mut yes = false;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--out" if out.is_none() => {
                out = Some(rest.next().ok_or("--out needs a path")?.clone())
            }
            "--yes" | "-y" if !yes => yes = true,
            "--set" => sets.push(parse_set(
                rest.next().ok_or("--set needs UID.FIELD=VALUE")?,
            )?),
            "--journal" if journal.is_none() => {
                journal = Some(rest.next().ok_or("--journal needs a path")?.clone())
            }
            "--dry-run" if !dry_run => dry_run = true,
            "--force" if !force => force = true,
            "--allow-borrowed-layout" if !allow_borrowed_layout => allow_borrowed_layout = true,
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
        journal,
        allow_borrowed_layout,
        yes,
    })
}

/// `fm undo <journal.jsonl> --out <new.fm> [--force]`.
fn parse_undo(args: &[String]) -> Result<UndoRequest, String> {
    let mut journal = None;
    let mut out = None;
    let mut force = false;
    let mut yes = false;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--out" if out.is_none() => {
                out = Some(rest.next().ok_or("--out needs a path")?.clone())
            }
            "--force" if !force => force = true,
            "--yes" | "-y" if !yes => yes = true,
            flag if flag.starts_with("--") => return Err(format!("{flag} is not an option here")),
            path if journal.is_none() => journal = Some(path.to_owned()),
            extra => {
                return Err(format!(
                    "{extra} is a second journal; undo takes one journal to read"
                ));
            }
        }
    }
    Ok(UndoRequest {
        journal: journal.ok_or("undo needs a journal to read")?,
        out: out.ok_or("undo needs --out: it never writes over the journaled output")?,
        force,
        yes,
    })
}

/// `fm bulk <save.fm> --out <new.fm> --preset "<name>" --uid <uid> [--uid ...] [--force]
/// [--journal <path>] [--allow-borrowed-layout]`.
fn parse_bulk(args: &[String]) -> Result<BulkRequest, String> {
    let mut save = None;
    let mut out = None;
    let mut preset = None;
    let mut uids = Vec::new();
    let mut force = false;
    let mut journal = None;
    let mut allow_borrowed_layout = false;
    let mut yes = false;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--out" if out.is_none() => {
                out = Some(rest.next().ok_or("--out needs a path")?.clone())
            }
            "--yes" | "-y" if !yes => yes = true,
            "--preset" if preset.is_none() => {
                preset = Some(rest.next().ok_or("--preset needs a name")?.clone())
            }
            "--uid" => uids.push(parse_uid(rest.next().ok_or("--uid needs a player uid")?)?),
            "--journal" if journal.is_none() => {
                journal = Some(rest.next().ok_or("--journal needs a path")?.clone())
            }
            "--force" if !force => force = true,
            "--allow-borrowed-layout" if !allow_borrowed_layout => allow_borrowed_layout = true,
            flag if flag.starts_with("--") => return Err(format!("{flag} is not an option here")),
            path if save.is_none() => save = Some(path.to_owned()),
            extra => {
                return Err(format!(
                    "{extra} is a second save; bulk takes one save to read"
                ));
            }
        }
    }
    let save = save.ok_or("bulk needs a save to read")?;
    let out = out.ok_or("bulk needs --out: it never writes over its own source")?;
    let preset = preset.ok_or("bulk needs --preset; fm presets lists the names")?;
    if uids.is_empty() {
        return Err("bulk needs at least one --uid".into());
    }
    Ok(BulkRequest {
        save,
        out,
        preset,
        uids,
        force,
        journal,
        allow_borrowed_layout,
        yes,
    })
}

fn parse_uid(text: &str) -> Result<u32, String> {
    text.parse()
        .map_err(|_| format!("{text:?} is not a player uid"))
}

/// One preset field as `fm presets` prints and `fm presets save` reads it: `condition=10000`,
/// `ability.current>=150`, `attribute.pace+2`, `attribute.flair-1`.
fn field_text(field: &PresetField) -> String {
    let op = match field.op {
        PresetOp::Set(value) => format!("={value}"),
        PresetOp::AtLeast(value) => format!(">={value}"),
        PresetOp::Add(delta) if delta >= 0 => format!("+{delta}"),
        PresetOp::Add(delta) => format!("{delta}"),
    };
    format!("{}{op}", field.field.name())
}

/// Read one `FIELD=N`, `FIELD>=N`, `FIELD+N` or `FIELD-N`. The field name is checked when the
/// whole preset is, so every unknown name is reported the same way.
pub(super) fn parse_preset_field(text: &str) -> Result<SavedPresetField, String> {
    let wrong = || format!("{text:?} is not FIELD=N, FIELD>=N, FIELD+N or FIELD-N");
    let at = text.find(['=', '>', '+', '-']).ok_or_else(wrong)?;
    let (field, op) = text.split_at(at);
    if field.is_empty() {
        return Err(wrong());
    }
    let op = if let Some(value) = op.strip_prefix(">=") {
        CustomOp::AtLeast(value.parse().map_err(|_| wrong())?)
    } else if let Some(value) = op.strip_prefix('=') {
        CustomOp::Set(value.parse().map_err(|_| wrong())?)
    } else if let Some(value) = op.strip_prefix('+') {
        CustomOp::Add(value.parse().map_err(|_| wrong())?)
    } else if op.starts_with('-') {
        CustomOp::Add(op.parse().map_err(|_| wrong())?)
    } else {
        return Err(wrong());
    };
    Ok(SavedPresetField {
        field: field.to_owned(),
        op,
    })
}

/// `fm presets [save <name> FIELD=N ... | remove <name>]`: the built-in presets and the window's
/// own, or save and remove one of the window's.
fn presets(args: &[String]) -> Result<(), String> {
    for line in presets_command(&custom_presets::config_path(), args)? {
        println!("{line}");
    }
    Ok(())
}

pub(super) fn presets_command(path: &Path, args: &[String]) -> Result<Vec<String>, String> {
    let mut custom = custom_presets::try_load_from(path)?;
    match args {
        [] => {
            let mut lines: Vec<String> = builtin_presets()
                .iter()
                .map(|preset| {
                    let fields: Vec<String> = preset.fields.iter().map(field_text).collect();
                    format!("{}\tbuilt-in\t{}", preset.name, fields.join(", "))
                })
                .collect();
            for saved in &custom.presets {
                lines.push(match saved.to_core_preset() {
                    Ok(preset) => {
                        let fields: Vec<String> = preset.fields.iter().map(field_text).collect();
                        format!("{}\tcustom\t{}", preset.name, fields.join(", "))
                    }
                    Err(error) => format!("{}\tcustom\tunusable: {error}", saved.name),
                });
            }
            Ok(lines)
        }
        [action, name, fields @ ..] if action == "save" => {
            let name = name.trim();
            if builtin_preset(name).is_some() {
                return Err(format!(
                    "{name:?} is a built-in preset; choose another name"
                ));
            }
            if fields.is_empty() {
                return Err("presets save needs at least one FIELD=N".into());
            }
            let writable = custom_presets::all_writable_fields();
            let fields = fields
                .iter()
                .map(|text| {
                    let mut entry = parse_preset_field(text)?;
                    // Stored under its canonical name, and only a field the window's preset
                    // editor offers: an attribute name is otherwise checked only when a save is
                    // patched.
                    let field = Field::named(&entry.field)
                        .map(|field| field.name())
                        .filter(|name| writable.iter().any(|spec| spec.key == name.as_str()))
                        .ok_or_else(|| format!("{:?} is not a writable field", entry.field))?;
                    entry.field = field;
                    Ok(entry)
                })
                .collect::<Result<Vec<_>, String>>()?;
            let saved = SavedPreset {
                name: name.to_owned(),
                fields,
            };
            saved.to_core_preset()?;
            let replaced = custom.find(name).is_some();
            custom.upsert(saved);
            custom_presets::save_to(path, &custom)
                .map_err(|error| format!("could not write {}: {error}", path.display()))?;
            warn!("{}", super::reader_lists::WINDOW_COPY);
            Ok(vec![format!(
                "{}\t{name}",
                if replaced { "replaced" } else { "saved" }
            )])
        }
        [action, name] if action == "remove" => {
            if !custom.remove(name) {
                return Err(format!("no custom preset is named {name:?}"));
            }
            custom_presets::save_to(path, &custom)
                .map_err(|error| format!("could not write {}: {error}", path.display()))?;
            warn!("{}", super::reader_lists::WINDOW_COPY);
            Ok(vec![format!("removed\t{name}")])
        }
        [flag, ..] if flag.starts_with("--") => Err(format!("{flag} is not an option here")),
        _ => Err("presets takes nothing, save <name> FIELD=N ..., or remove <name>".into()),
    }
}

/// A preset by name: a built-in one, or else one saved in the window.
fn find_preset(name: &str, path: &Path) -> Result<Preset, String> {
    if let Some(preset) = builtin_preset(name) {
        return Ok(preset);
    }
    custom_presets::try_load_from(path)?
        .find(name)
        .ok_or_else(|| format!("{name:?} is not a preset; fm presets lists the names"))?
        .to_core_preset()
}

/// `fm bulk`: apply one preset, built-in or the window's, to several players in a verified copy.
fn bulk(request: &BulkRequest) -> Result<(), String> {
    let preset = find_preset(&request.preset, &custom_presets::config_path())?;
    crate::prompt::refuse_before_asking(
        Path::new(&request.out),
        Some(Path::new(&request.save)),
        request.force,
    )?;
    if crate::prompt::should_ask(crate::prompt::interactive(), request.yes) {
        for line in bulk_plan(&preset, &request.uids, &request.save) {
            eprintln!("{line}");
        }
    }
    crate::prompt::confirm_write(Path::new(&request.out), request.yes)?;
    let started = Instant::now();
    let report = apply_preset(
        Path::new(&request.save),
        Path::new(&request.out),
        &request.uids,
        &preset,
        request.force,
        request.journal.as_deref().map(Path::new),
        request.allow_borrowed_layout,
    )
    .map_err(|error| error.to_string())?;
    println!(
        "wrote {} ({} bytes, {} entries) in {:.2} s",
        report.output.display(),
        report.bytes,
        report.entries,
        started.elapsed().as_secs_f64(),
    );
    for edit in &report.edits {
        println!(
            "uid {}\t{}\t{} -> {}",
            edit.uid, edit.field, edit.before, edit.after
        );
    }
    if let Some(path) = &report.journal {
        println!(
            "journaled {} edit(s) to {}",
            report.edits.len(),
            path.display()
        );
    }
    Ok(())
}

/// What a bulk run is about to do, before it reads the save: the preset's operations and the
/// players they apply to. The edits themselves, with each value before and after, are known only
/// once the save is read, and are printed when the copy is written.
fn bulk_plan(preset: &Preset, uids: &[u32], save: &str) -> Vec<String> {
    let fields: Vec<String> = preset.fields.iter().map(field_text).collect();
    let shown: Vec<String> = uids.iter().take(12).map(u32::to_string).collect();
    let more = uids.len().saturating_sub(shown.len());
    vec![
        format!("preset {:?}: {}", preset.name, fields.join(", ")),
        format!(
            "on {} player(s) of {save}: {}{}",
            uids.len(),
            shown.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        ),
    ]
}

/// `12306.ability.current=180`, `14078687.contract.end=2026-12-31`, and every other field name
/// this build writes.
fn parse_set(text: &str) -> Result<Set, String> {
    let (target, raw_value) = text
        .split_once('=')
        .ok_or_else(|| format!("{text:?} is not UID.FIELD=VALUE"))?;
    let (uid, field) = target
        .split_once('.')
        .ok_or_else(|| format!("{target:?} is not UID.FIELD"))?;
    let uid: u32 = uid.parse().map_err(|_| format!("{uid:?} is not a uid"))?;
    let field = Field::named(field).ok_or_else(|| {
        format!(
            "{field:?} is not a field this build writes; it writes {}",
            fm_core::patch::field_names()
        )
    })?;
    let value = field.parse_input(raw_value)?;
    Ok(Set { uid, field, value })
}

/// The write gate: a save whose build has no registered layout is refused unless the operator
/// says so. A dry run may still read and report, but says the write is gated.
fn gate(info: &SaveInfo, allow: bool, dry_run: bool) -> Result<Option<String>, String> {
    if info.known_build || allow {
        return Ok(None);
    }
    let message = format!(
        "build {} has no registered layout; the registered build is {} and this save would be \
         written with a borrowed layout. Pass --allow-borrowed-layout to write it anyway",
        info.build,
        crate::registered_build(major(&info.game)),
    );
    if dry_run {
        Ok(Some(message))
    } else {
        Err(message)
    }
}

fn major(game: &str) -> u16 {
    game.strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .unwrap_or(27)
}

fn check_name_layout(info: &SaveInfo, sets: &[Set]) -> Result<(), String> {
    if sets.iter().any(|set| matches!(set.field, Field::Name(_))) {
        fm_core::patch::NameField::check_layout(info).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn patch(request: &Request) -> Result<(), String> {
    let Request {
        save,
        out,
        sets,
        dry_run,
        force,
        journal,
        allow_borrowed_layout,
        yes,
    } = request;
    let (save, out) = (Path::new(save), Path::new(out));
    let (dry_run, force, allow_borrowed_layout, yes) =
        (*dry_run, *force, *allow_borrowed_layout, *yes);
    let journal = journal.as_deref();
    let started = Instant::now();
    if dry_run {
        return preview(save, sets, journal, allow_borrowed_layout, started);
    }

    // The preview path owns the message the operator sees when a write would be gated; the
    // apply below owns the write itself.
    let container = Container::open(save).map_err(|error| error.to_string())?;
    let info = SaveInfo::read(&container).map_err(|error| error.to_string())?;
    check_name_layout(&info, sets)?;
    if gate(&info, allow_borrowed_layout, false)?.is_none() {
        crate::warn_unregistered_build(&info);
    }

    crate::prompt::refuse_before_asking(out, Some(save), force)?;
    if crate::prompt::should_ask(crate::prompt::interactive(), yes) {
        let described = describe(&container, &info, sets)?;
        for line in &described.lines {
            eprintln!("{line}");
        }
    }
    crate::prompt::confirm_write(out, yes)?;

    let edits: Vec<_> = sets
        .iter()
        .map(|set| (set.uid, set.field.clone(), set.value.clone()))
        .collect();
    let report = fm_core::patch::apply_values(
        save,
        out,
        &edits,
        force,
        journal.map(Path::new),
        allow_borrowed_layout,
    )
    .map_err(|error| error.to_string())?;

    for edit in &report.edits {
        if edit.changed {
            println!(
                "uid {}\t{}\t{} -> {}",
                edit.uid, edit.field, edit.before, edit.after
            );
            println!(
                "\t{} offset {}: {:02x?} -> {:02x?}",
                edit.section, edit.offset, edit.before_bytes, edit.after_bytes
            );
        } else {
            println!(
                "uid {}\t{}\talready {} -> {}",
                edit.uid, edit.field, edit.before, edit.after
            );
        }
    }
    println!("\tsections other than {SECTION} are byte-identical to the source");
    println!(
        "\tread back {} edit(s) through the reader",
        report.edits.len()
    );
    println!(
        "wrote {} ({} bytes, {} entries) in {:.2} s; verified in {:.2} s; read back in {:.2} s",
        report.output.display(),
        report.bytes,
        report.entries,
        report.written.as_secs_f64(),
        report.verified.as_secs_f64(),
        report.read_back.as_secs_f64(),
    );
    if let Some(path) = &report.journal {
        println!(
            "journaled {} edit(s) to {}",
            report.edits.iter().filter(|edit| edit.changed).count(),
            path.display()
        );
    }
    Ok(())
}

/// `--dry-run`: read and report every edit without writing anything.
fn preview(
    save: &Path,
    sets: &[Set],
    journal: Option<&str>,
    allow_borrowed_layout: bool,
    started: Instant,
) -> Result<(), String> {
    let container = Container::open(save).map_err(|error| error.to_string())?;
    let info = SaveInfo::read(&container).map_err(|error| error.to_string())?;
    check_name_layout(&info, sets)?;
    let gate = gate(&info, allow_borrowed_layout, true)?;
    if gate.is_none() {
        crate::warn_unregistered_build(&info);
    }
    let described = describe(&container, &info, sets)?;
    let located = started.elapsed();
    for line in &described.lines {
        println!("{line}");
    }
    let (unchanged, edits) = (described.unchanged, sets.len());
    if unchanged == sets.len() {
        println!("dry run: nothing to write; every field already holds the value asked for");
    } else {
        println!(
            "dry run: {} edit(s) in {SECTION} after {:.2} s of reading; nothing written",
            edits,
            located.as_secs_f64()
        );
    }
    if let Some(message) = gate {
        println!("dry run: writing would be refused: {message}");
    }
    if journal.is_some() {
        println!("dry run: no journal was written");
    }
    Ok(())
}

/// What a patch would change, one block of lines per edit, as the dry run prints them.
struct Described {
    lines: Vec<String>,
    /// How many edits already hold the value asked for.
    unchanged: usize,
}

/// Apply `sets` to an in-memory copy of the save and say what each one does. Nothing is written.
fn describe(container: &Container, info: &SaveInfo, sets: &[Set]) -> Result<Described, String> {
    let mut db = GameDb::read_for_patch(
        container,
        info,
        sets.iter().map(|set| (set.uid, &set.field)),
    )
    .map_err(|error| error.to_string())?;
    let mut described = Described {
        lines: Vec::new(),
        unchanged: 0,
    };
    for set in sets {
        let edit = set
            .field
            .write_input(&mut db, set.uid, &set.value)
            .map_err(|error| error.to_string())?;
        let shown = render(&set.field, &edit);
        if edit.before == edit.after {
            described.unchanged += 1;
            described.lines.push(format!(
                "uid {}\t{}\talready {shown}",
                set.uid,
                set.field.name()
            ));
        } else {
            described
                .lines
                .push(format!("uid {}\t{}\t{shown}", set.uid, set.field.name()));
            described.lines.push(format!(
                "\t{} offset {}: {:02x?} -> {:02x?}",
                SECTION, edit.offset, edit.before, edit.after
            ));
        }
    }
    Ok(described)
}

/// The value as the reader would read it: an ability is the number itself, an attribute and a
/// foot are the level a profile shows, and a reputation or condition is the stored scale.
fn render(field: &Field, edit: &Edit) -> String {
    let before = field
        .value_from_bytes(&edit.before)
        .expect("an edit carries its field's own width");
    let after = field
        .value_from_bytes(&edit.after)
        .expect("an edit carries its field's own width");
    format!("{before} -> {after}")
}

/// What an undo would put back: each journaled edit's field and the bytes it returns to.
fn undo_plan(journal: &Path) -> Result<Vec<String>, String> {
    let journal = fm_core::patch::Journal::read(journal).map_err(|error| error.to_string())?;
    let mut lines = vec![format!(
        "undo {} edit(s) in {}",
        journal.edits.len(),
        journal.header.output
    )];
    for edit in &journal.edits {
        lines.push(format!(
            "uid {}\t{}\t{:02x?} -> {:02x?}",
            edit.uid, edit.field, edit.after, edit.before
        ));
    }
    Ok(lines)
}

/// `fm undo`: put a journal's before bytes back into a copy of its output.
fn undo(journal: &Path, out: &Path, force: bool, yes: bool) -> Result<(), String> {
    crate::prompt::refuse_before_asking(out, None, force)?;
    if crate::prompt::should_ask(crate::prompt::interactive(), yes) {
        for line in undo_plan(journal)? {
            eprintln!("{line}");
        }
    }
    crate::prompt::confirm_write(out, yes)?;
    let started = Instant::now();
    let report = core_undo(journal, out, force).map_err(|error| error.to_string())?;
    println!(
        "wrote {} ({} bytes, {} edit(s) restored) in {:.2} s",
        report.path.display(),
        report.bytes,
        report.edits,
        started.elapsed().as_secs_f64(),
    );
    println!("\tsections other than {SECTION} are byte-identical to the journaled output");
    for restored in &report.restored {
        println!(
            "\tread back uid {} {} = {}",
            restored.uid, restored.field, restored.value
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

    #[test]
    fn a_name_reference_accepts_an_existing_id_or_a_literal_to_resolve_at_apply() {
        let player = parse_set("1000.first_name_id=0").unwrap();
        assert_eq!(player.value, PatchValue::Number(0));
        let staff = parse_set("1000.staff.surname_id=De Sá").unwrap();
        assert_eq!(staff.field.name(), "staff.surname_id");
        assert_eq!(staff.value, PatchValue::Name("De Sá".into()));
        assert!(parse_set("1000.common_name_id= ").is_err());
        assert!(parse_set("1000.staff.legal_name=Other").is_err());
    }

    #[test]
    fn every_fixed_field_is_a_set_this_build_parses() {
        for (name, value) in [
            ("condition", "5000"),
            ("match_sharpness", "5000"),
            ("transfer_value", "2500000"),
            ("height", "190"),
            ("reputation.home", "9000"),
            ("reputation.current", "9000"),
            ("reputation.world", "9000"),
            ("left_foot", "20"),
            ("right_foot", "20"),
        ] {
            let set = parse_set(&format!("1.{name}={value}")).expect("the field parses");
            assert_eq!(set.field.name(), name);
        }
    }

    #[test]
    fn the_borrowed_layout_flag_parses_and_a_clean_build_needs_no_flag() {
        let request = parse(&args(&[
            "save.fm",
            "--out",
            "new.fm",
            "--set",
            "1.height=190",
            "--allow-borrowed-layout",
            "--journal",
            "patch.jsonl",
        ]))
        .expect("the flags parse");
        assert!(request.allow_borrowed_layout);
        assert_eq!(request.journal.as_deref(), Some("patch.jsonl"));
        assert!(gate(&save_info("27.0.0+2486695", true), false, false).is_ok());
    }

    fn save_info(build: &str, known_build: bool) -> SaveInfo {
        SaveInfo {
            game: String::from("FM27"),
            build: build.to_owned(),
            build_number: 0,
            known_build,
            db_version: String::new(),
            game_date: None,
            time_slot: 0,
            section_schemas: Vec::new(),
        }
    }

    #[test]
    fn a_borrowed_layout_is_refused_and_names_both_builds() {
        let info = save_info("27.0.0+2493426", false);
        let error = gate(&info, false, false).unwrap_err();
        assert!(error.contains("27.0.0+2493426"), "{error}");
        assert!(
            error.contains(fm_core::info::FM27_REGISTERED_BUILD),
            "{error}"
        );
        assert!(error.contains("--allow-borrowed-layout"), "{error}");
    }

    #[test]
    fn a_borrowed_layout_dry_run_reports_the_gate_but_still_runs() {
        let info = save_info("27.0.0+2493426", false);
        let message = gate(&info, false, true)
            .expect("a dry run proceeds")
            .expect("the gate is reported");
        assert!(message.contains("--allow-borrowed-layout"), "{message}");
    }

    #[test]
    fn a_borrowed_layout_can_be_written_only_when_allowed() {
        let info = save_info("27.0.0+2493426", false);
        assert!(gate(&info, true, false).is_ok());
    }

    #[test]
    fn an_undo_without_an_output_or_a_journal_is_refused() {
        assert!(parse_undo(&args(&["patch.jsonl"])).is_err());
        assert!(parse_undo(&args(&["--out", "new.fm"])).is_err());
        let request = parse_undo(&args(&["patch.jsonl", "--out", "new.fm", "--force"]))
            .expect("a complete undo parses");
        assert!(request.force);
    }

    #[test]
    fn a_bulk_without_an_output_a_preset_or_a_uid_is_refused() {
        assert!(parse_bulk(&args(&["save.fm"])).is_err());
        assert!(
            parse_bulk(&args(&["save.fm", "--out", "new.fm"])).is_err(),
            "a bulk without a preset parsed"
        );
        assert!(
            parse_bulk(&args(&[
                "save.fm",
                "--out",
                "new.fm",
                "--preset",
                "Match fit"
            ]))
            .is_err(),
            "a bulk without a uid parsed"
        );
    }

    #[test]
    fn a_complete_bulk_parses_its_preset_uids_and_flags() {
        let request = parse_bulk(&args(&[
            "save.fm",
            "--out",
            "new.fm",
            "--preset",
            "Match fit",
            "--uid",
            "1000",
            "--uid",
            "1001",
            "--force",
            "--journal",
            "patch.jsonl",
            "--allow-borrowed-layout",
        ]))
        .expect("a complete bulk parses");
        assert_eq!(request.preset, "Match fit");
        assert_eq!(request.uids, [1000, 1001]);
        assert!(request.force);
        assert_eq!(request.journal.as_deref(), Some("patch.jsonl"));
        assert!(request.allow_borrowed_layout);
        assert_eq!(request.save, "save.fm");
        assert_eq!(request.out, "new.fm");
    }

    #[test]
    fn a_uid_that_is_not_a_number_is_refused() {
        assert!(parse_uid("1000").is_ok());
        assert!(parse_uid("player").is_err());
        assert!(parse_uid("-1").is_err());
    }

    #[test]
    fn an_unknown_preset_is_refused_before_a_save_is_opened() {
        let request = BulkRequest {
            save: String::from("no-such-save.fm"),
            out: String::from("new.fm"),
            preset: String::from("Match perfect"),
            uids: vec![1000],
            force: false,
            journal: None,
            allow_borrowed_layout: false,
            yes: true,
        };
        let error = bulk(&request).unwrap_err();
        assert!(error.contains("is not a preset"), "{error}");
    }

    #[test]
    fn presets_refuses_what_it_does_not_take() {
        let path = std::env::temp_dir().join(format!(
            "fm-cli-presets-refused-{}.json",
            std::process::id()
        ));
        assert!(presets_command(&path, &args(&["extra"])).is_err());
        assert!(presets_command(&path, &args(&["--json"])).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn a_preset_field_reads_each_operation() {
        let field = |text| parse_preset_field(text).map(|field| (field.field, field.op));
        assert_eq!(
            field("condition=10000"),
            Ok(("condition".into(), CustomOp::Set(10000)))
        );
        assert_eq!(
            field("ability.current>=150"),
            Ok(("ability.current".into(), CustomOp::AtLeast(150)))
        );
        assert_eq!(
            field("attribute.pace+2"),
            Ok(("attribute.pace".into(), CustomOp::Add(2)))
        );
        assert_eq!(
            field("attribute.flair-1"),
            Ok(("attribute.flair".into(), CustomOp::Add(-1)))
        );
        for wrong in [
            "condition",
            "=5",
            "condition>5",
            "condition=x",
            "condition=-5",
        ] {
            assert!(parse_preset_field(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_custom_preset_is_saved_listed_used_and_removed() {
        let folder = std::env::temp_dir().join(format!("fm-cli-presets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("custom-presets.json");
        assert_eq!(
            presets_command(
                &path,
                &args(&["save", "Fit", "condition=10000", "match_sharpness>=8000"])
            ),
            Ok(args(&["saved\tFit"]))
        );
        assert_eq!(
            presets_command(&path, &args(&["save", "Fit", "condition=9000"])),
            Ok(args(&["replaced\tFit"]))
        );
        let listed = presets_command(&path, &[]).unwrap();
        assert_eq!(listed.last().unwrap(), "Fit\tcustom\tcondition=9000");
        assert!(listed.iter().any(|line| line.contains("\tbuilt-in\t")));
        assert_eq!(find_preset("Fit", &path).unwrap().fields.len(), 1);

        let builtin = builtin_presets()[0].name.clone();
        assert!(presets_command(&path, &args(&["save", &builtin, "condition=1"])).is_err());
        assert!(presets_command(&path, &args(&["save", "Bad", "attribute.nope=3"])).is_err());
        assert!(presets_command(&path, &args(&["save", "Empty"])).is_err());

        assert_eq!(
            presets_command(&path, &args(&["remove", "Fit"])),
            Ok(args(&["removed\tFit"]))
        );
        assert!(presets_command(&path, &args(&["remove", "Fit"])).is_err());
        assert!(find_preset("Fit", &path).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
