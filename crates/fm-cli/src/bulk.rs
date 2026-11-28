//! `fm bulk` and `fm presets`: apply a built-in squad preset to named players.
//!
//! The core owns the write: it reads each current value, applies the preset's operation, clamps
//! to the field's range, rewrites a verified copy and journals the changed fields. This command
//! is the argument parser and the report.

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use fm_core::patch::{self, builtin_presets};

struct Request {
    save: String,
    out: String,
    preset: String,
    uids: Vec<u32>,
    force: bool,
    journal: Option<String>,
    allow_borrowed_layout: bool,
}

pub(super) fn run(command: &str, args: &[String]) -> Option<ExitCode> {
    let result = match command {
        "presets" => presets(),
        "bulk" => match parse(args) {
            Ok(request) => bulk(request),
            Err(message) => Err(message),
        },
        _ => return None,
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("fm: {message}");
            ExitCode::FAILURE
        }
    })
}

fn presets() -> Result<(), String> {
    for preset in builtin_presets() {
        let fields: Vec<String> = preset
            .fields
            .iter()
            .map(|field| field.field.name())
            .collect();
        println!("{}\t{}", preset.name, fields.join(", "));
    }
    Ok(())
}

fn parse(args: &[String]) -> Result<Request, String> {
    let mut save = None;
    let mut out = None;
    let mut preset = None;
    let mut uids = Vec::new();
    let mut force = false;
    let mut journal = None;
    let mut allow_borrowed_layout = false;
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--out" if out.is_none() => {
                out = Some(rest.next().ok_or("--out needs a path")?.clone())
            }
            "--preset" if preset.is_none() => {
                preset = Some(rest.next().ok_or("--preset needs a name")?.clone())
            }
            "--uid" => {
                let value = rest.next().ok_or("--uid needs a player uid")?;
                uids.push(
                    value
                        .parse()
                        .map_err(|_| format!("{value:?} is not a player uid"))?,
                );
            }
            "--journal" if journal.is_none() => {
                journal = Some(rest.next().ok_or("--journal needs a path")?.clone())
            }
            "--force" if !force => force = true,
            "--allow-borrowed-layout" if !allow_borrowed_layout => allow_borrowed_layout = true,
            flag if flag.starts_with("--") => return Err(format!("{flag} is not an option here")),
            path if save.is_none() => save = Some(path.to_owned()),
            extra => return Err(format!("{extra} is a second save; bulk takes one")),
        }
    }
    let save = save.ok_or("bulk needs a save to read")?;
    let out = out.ok_or("bulk needs --out: it never writes over its own source")?;
    let preset = preset.ok_or("bulk needs --preset; run `fm presets` for the names")?;
    if uids.is_empty() {
        return Err("bulk needs at least one --uid".into());
    }
    uids.sort_unstable();
    uids.dedup();
    Ok(Request {
        save,
        out,
        preset,
        uids,
        force,
        journal,
        allow_borrowed_layout,
    })
}

fn bulk(request: Request) -> Result<(), String> {
    let started = Instant::now();
    // Read the identity once so the ordinary "borrowed layout" warning is printed before the
    // core's own gate, exactly as the patch command does.
    let (_, info) = crate::open_save(&request.save).map_err(|error| error.to_string())?;
    if !info.known_build && !request.allow_borrowed_layout {
        let major = info
            .game
            .strip_prefix("FM")
            .and_then(|major| major.parse::<u16>().ok())
            .unwrap_or(27);
        return Err(format!(
            "build {} has no registered layout; the registered build is {} and this save would \
             be written with a borrowed layout. Pass --allow-borrowed-layout to write it anyway",
            info.build,
            crate::registered_build(major),
        ));
    }
    crate::warn_unregistered_build(&info);
    let preset = builtin_presets()
        .into_iter()
        .find(|preset| preset.name == request.preset)
        .ok_or_else(|| {
            let names: Vec<String> = builtin_presets()
                .into_iter()
                .map(|preset| preset.name)
                .collect();
            format!(
                "{:?} is not a built-in preset; the presets are {}",
                request.preset,
                names.join(", ")
            )
        })?;
    let report = patch::apply_preset(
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
        "wrote {} ({} bytes, {} entries) with preset {:?} for {} player(s) in {:.2} s",
        report.output.display(),
        report.bytes,
        report.entries,
        preset.name,
        request.uids.len(),
        started.elapsed().as_secs_f64(),
    );
    println!("\t{} field(s) changed", report.edits.len());
    if let Some(journal) = &report.journal {
        println!("\tjournal: {}", journal.display());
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
    fn a_bulk_needs_an_output_preset_and_uid() {
        assert!(parse(&args(&["save.fm", "--preset", "Match fit", "--uid", "1"])).is_err());
        assert!(parse(&args(&["save.fm", "--out", "new.fm", "--uid", "1"])).is_err());
        assert!(
            parse(&args(&[
                "save.fm",
                "--out",
                "new.fm",
                "--preset",
                "Match fit"
            ]))
            .is_err()
        );
    }

    #[test]
    fn repeated_uids_are_deduplicated_and_sorted() {
        let request = parse(&args(&[
            "save.fm",
            "--out",
            "new.fm",
            "--preset",
            "Match fit",
            "--uid",
            "9",
            "--uid",
            "2",
            "--uid",
            "9",
        ]))
        .unwrap();
        assert_eq!(request.uids, [2, 9]);
    }

    #[test]
    fn a_non_numeric_uid_is_refused() {
        assert!(
            parse(&args(&[
                "save.fm",
                "--out",
                "new.fm",
                "--preset",
                "Match fit",
                "--uid",
                "player",
            ]))
            .is_err()
        );
    }
}
