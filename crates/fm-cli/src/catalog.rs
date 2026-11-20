use std::process::ExitCode;

use fm_core::names::CompetitionNames;
use fm_store::Catalog;

pub(super) fn run(
    command: &str,
    args: &[String],
    names: Option<&CompetitionNames>,
) -> Option<ExitCode> {
    let result = match (command, args) {
        ("import", args) => {
            // `--names` takes a value that is not one of the two positionals.
            let values: Vec<&String> = args
                .iter()
                .enumerate()
                .filter(|(at, argument)| {
                    !argument.starts_with("--") && !(*at > 0 && args[at - 1] == "--names")
                })
                .map(|(_, argument)| argument)
                .collect();
            match values.as_slice() {
                [save, database] => import(save, database, names),
                _ => return Some(super::usage_error()),
            }
        }
        ("catalog", [database]) => snapshots(database),
        ("catalog-tables", [database, id]) => {
            let Ok(id) = id.parse() else {
                return Some(super::usage_error());
            };
            tables(database, id)
        }
        ("catalog-table", [database, id, table, options @ ..]) => {
            let (Ok(id), Some((offset, limit))) = (id.parse(), page(options, 100)) else {
                return Some(super::usage_error());
            };
            table_rows(database, id, table, offset, limit)
        }
        ("search", [database, id, name, options @ ..]) => {
            let (Ok(id), Some((0, limit))) = (id.parse(), page(options, 20)) else {
                return Some(super::usage_error());
            };
            search(database, id, name, limit)
        }
        ("import" | "catalog" | "catalog-tables" | "catalog-table" | "search", _) => {
            return Some(super::usage_error());
        }
        _ => return None,
    };
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm: {error}");
            ExitCode::FAILURE
        }
    })
}

fn import(
    save: &str,
    database: &str,
    names: Option<&CompetitionNames>,
) -> fm_store::Result<()> {
    let mut catalog = Catalog::open(database)?;
    let id = catalog.ingest_with_names(save, names, |progress| {
        eprintln!(
            "{}/{} {} ({} rows in {:.2} s, read {:.2} s, write {:.2} s)",
            progress.completed, progress.total, progress.table, progress.rows, progress.seconds,
            progress.read_seconds, progress.write_seconds,
        );
    })?;
    println!("{id}");
    Ok(())
}

fn snapshots(database: &str) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    for snapshot in catalog.snapshots()? {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            snapshot.id,
            snapshot.game,
            snapshot.game_date.as_deref().unwrap_or("-"),
            snapshot.save_name,
            snapshot.source,
        );
    }
    Ok(())
}

fn tables(database: &str, id: i64) -> fm_store::Result<()> {
    for (table, count) in Catalog::open_read_only(database)?.table_counts(id)? {
        println!("{table}\t{count}");
    }
    Ok(())
}

fn table_rows(
    database: &str,
    id: i64,
    table: &str,
    offset: u32,
    limit: u32,
) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    for row in catalog.table_rows(id, table, offset, limit)? {
        println!("{row}");
    }
    Ok(())
}

fn search(database: &str, id: i64, name: &str, limit: u32) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    for hit in catalog.search(id, name, limit)? {
        println!("{}\t{}\t{}", hit.kind, hit.uid, hit.name);
    }
    Ok(())
}

fn page(options: &[String], default_limit: u32) -> Option<(u32, u32)> {
    let mut offset = None;
    let mut limit = None;
    for option in options.chunks(2) {
        let [flag, value] = option else {
            return None;
        };
        let value = value.parse().ok()?;
        match flag.as_str() {
            "--offset" if offset.is_none() => offset = Some(value),
            "--limit" if limit.is_none() => limit = Some(value),
            _ => return None,
        }
    }
    Some((offset.unwrap_or_default(), limit.unwrap_or(default_limit)))
}
