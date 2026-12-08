//! The catalog commands (`catalog`, `catalog-tables`, `catalog-table`, `catalog-players`,
//! `search`, `compare`, `catalog-prune`).

use std::process::ExitCode;

use fm_core::names::CompetitionNames;
use fm_store::{Catalog, Change, RowDiff, TableDiff};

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
        ("catalog", [database]) => snapshots(database, false),
        ("catalog", [database, flag]) if flag == "--text" => snapshots(database, true),
        ("catalog-prune", [database, options @ ..]) => {
            let Some((keep, source, dry_run)) = prune_options(options) else {
                return Some(super::usage_error());
            };
            prune(database, keep, source, dry_run)
        }
        ("compare", [database, old, new, options @ ..]) => {
            let (Ok(old), Ok(new), Some((table, limit))) =
                (old.parse(), new.parse(), compare_options(options))
            else {
                return Some(super::usage_error());
            };
            compare(database, old, new, table, limit)
        }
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
        ("catalog-players", [database, id, options @ ..]) => {
            let (Ok(id), Some(request)) =
                (id.parse(), super::catalog_players::Request::parse(options))
            else {
                return Some(super::usage_error());
            };
            return Some(super::catalog_players::run(database, id, request));
        }
        ("search", [database, id, name, options @ ..]) => {
            let (Ok(id), Some((0, limit))) = (id.parse(), page(options, 20)) else {
                return Some(super::usage_error());
            };
            search(database, id, name, limit)
        }
        (
            "catalog" | "catalog-tables" | "catalog-table" | "catalog-players" | "search"
            | "compare" | "catalog-prune",
            _,
        ) => {
            return Some(super::usage_error());
        }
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

fn import(save: &str, database: &str, names: Option<&CompetitionNames>) -> fm_store::Result<()> {
    let mut catalog = Catalog::open(database)?;
    let id = catalog.ingest_with_names(save, names, |progress| {
        eprintln!(
            "{}/{} {} ({} rows in {:.2} s, read {:.2} s, write {:.2} s)",
            progress.completed,
            progress.total,
            progress.table,
            progress.rows,
            progress.seconds,
            progress.read_seconds,
            progress.write_seconds,
        );
    })?;
    println!("{id}");
    Ok(())
}

fn snapshots(database: &str, text: bool) -> fm_store::Result<()> {
    use super::table::{Column, home_relative, print_listing, stdout_is_terminal};
    let aligned = text || stdout_is_terminal();
    let catalog = Catalog::open_read_only(database)?;
    let rows: Vec<Vec<Option<String>>> = catalog
        .snapshots()?
        .into_iter()
        .map(|snapshot| {
            let source = if aligned {
                home_relative(&snapshot.source)
            } else {
                snapshot.source
            };
            vec![
                Some(snapshot.id.to_string()),
                Some(snapshot.game),
                snapshot.game_date,
                Some(snapshot.save_name),
                Some(source),
            ]
        })
        .collect();
    let columns = [
        Column::number("Id"),
        Column::text("Game", 8),
        Column::text("Date", 10),
        Column::text("Career", 40),
        Column::text("Source", usize::MAX),
    ];
    print_listing(&columns, &rows, aligned);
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

/// How many snapshots of each save a prune keeps unless the caller asks for another count.
const DEFAULT_KEEP: u32 = 3;

fn prune(database: &str, keep: u32, source: Option<&str>, dry_run: bool) -> fm_store::Result<()> {
    // Opening a catalog creates one, and a retention command that made an empty catalog out of
    // a mistyped path would be worse than the error.
    if !std::path::Path::new(database).exists() {
        return Err(fm_store::Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("no catalog at {database}"),
        )));
    }
    let bytes = |path: &str| {
        std::fs::metadata(path)
            .map(|meta| meta.len())
            .unwrap_or_default()
    };
    let before = bytes(database);
    let mut catalog = Catalog::open(database)?;
    let pruned = match (dry_run, source) {
        (true, _) => catalog.prunable(keep, source)?,
        (false, Some(source)) => catalog.prune_source(source, keep)?,
        (false, None) => catalog.prune(keep)?,
    };
    // Oldest first, which is the order they go in and the order a reader checks them.
    for snapshot in pruned.iter().rev() {
        println!(
            "{}\t{}\t{}\t{}",
            snapshot.id,
            snapshot.game_date.as_deref().unwrap_or("-"),
            snapshot.save_name,
            snapshot.source
        );
    }
    let after = bytes(database);
    match dry_run {
        true => println!(
            "would prune {} snapshot(s), keeping {keep} per save; the catalog stays {before} bytes",
            pruned.len()
        ),
        false => println!(
            "pruned {} snapshot(s), keeping {keep} per save; the catalog went from {before} to \
             {after} bytes",
            pruned.len()
        ),
    }
    Ok(())
}

fn prune_options(options: &[String]) -> Option<(u32, Option<&str>, bool)> {
    let mut keep = None;
    let mut source = None;
    let mut dry_run = false;
    let mut rest = options.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--keep" if keep.is_none() => {
                keep = Some(rest.next()?.parse::<u32>().ok().filter(|keep| *keep >= 1)?);
            }
            "--source" if source.is_none() => source = Some(rest.next()?.as_str()),
            "--dry-run" if !dry_run => dry_run = true,
            _ => return None,
        }
    }
    Some((keep.unwrap_or(DEFAULT_KEEP), source, dry_run))
}

fn search(database: &str, id: i64, name: &str, limit: u32) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    for hit in catalog.search(id, name, limit)? {
        println!("{}\t{}\t{}", hit.kind, hit.uid, hit.name);
    }
    Ok(())
}

/// How many fields of one changed row the listing names before it counts the rest. A row can
/// hold fifty fields, and the first few are what a reader acts on.
const FIELD_CHANGES_SHOWN: usize = 8;

fn compare(
    database: &str,
    old: i64,
    new: i64,
    only: Option<&str>,
    limit: u32,
) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    let diff = catalog.compare(old, new)?;
    // Both the table and its rows are read before anything is printed: a table that cannot be
    // compared says so instead of appearing under a header it does not belong to.
    let rows = match only {
        Some(only) => catalog.compare_rows(old, new, only, limit)?,
        None => Vec::new(),
    };
    println!(
        "old\t{}\t{}\t{}",
        diff.old.id,
        diff.old.game_date.as_deref().unwrap_or("-"),
        diff.old.save_name
    );
    println!(
        "new\t{}\t{}\t{}",
        diff.new.id,
        diff.new.game_date.as_deref().unwrap_or("-"),
        diff.new.save_name
    );
    println!();
    println!(
        "{:<24}{:>12}{:>12}{:>11}{:>8}{:>9}{:>8}{:>8}{:>9}",
        "table", "old", "new", "unchanged", "added", "removed", "keys+", "keys-", "changed"
    );
    for table in &diff.tables {
        if only.is_some_and(|only| only != table.table) {
            continue;
        }
        // A table neither snapshot imported says nothing about either of them.
        if !table.old_imported && !table.new_imported {
            continue;
        }
        println!("{}", table_line(table));
    }
    let Some(only) = only else {
        return Ok(());
    };
    let Some(table) = find_table(&diff, only) else {
        return Ok(());
    };
    if rows.is_empty() {
        return Ok(());
    }
    println!();
    println!("{:<9}{:<30}key", "change", "name");
    for row in &rows {
        println!("{}", row_line(table.key, row));
        for field in row.fields.iter().take(FIELD_CHANGES_SHOWN) {
            println!("         {:<26}{} -> {}", field.path, field.old, field.new);
        }
        if row.fields.len() > FIELD_CHANGES_SHOWN {
            println!(
                "         ... {} more fields",
                row.fields.len() - FIELD_CHANGES_SHOWN
            );
        }
    }
    let keys = table.keys_changed + table.keys_added + table.keys_removed;
    if (rows.len() as i64) < keys {
        println!("{} of {keys} keys; --limit raises it", rows.len());
    }
    Ok(())
}

fn table_line(table: &TableDiff) -> String {
    let mut line = format!("{:<24}", table.table);
    line.push_str(&format!(
        "{:>12}{:>12}",
        count(table.old_imported, table.old_rows),
        count(table.new_imported, table.new_rows),
    ));
    if !table.comparable {
        line.push_str("   rows imported before hashes; re-import to compare");
        return line;
    }
    line.push_str(&format!(
        "{:>11}{:>8}{:>9}",
        table.unchanged, table.added, table.removed
    ));
    if table.key.is_empty() {
        line.push_str(&format!("{:>8}{:>8}{:>9}", "-", "-", "-"));
        line.push_str("   no row key; compared by row content");
    } else {
        line.push_str(&format!(
            "{:>8}{:>8}{:>9}",
            table.keys_added, table.keys_removed, table.keys_changed
        ));
    }
    line
}

fn count(imported: bool, rows: i64) -> String {
    match imported {
        true => rows.to_string(),
        false => String::from("not imported"),
    }
}

fn row_line(keys: &[&str], row: &RowDiff) -> String {
    let change = match row.change {
        Change::Added => "added",
        Change::Removed => "removed",
        Change::Changed => "changed",
    };
    let key = keys
        .iter()
        .zip(&row.key)
        .map(|(column, value)| format!("{column}={value}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!("{change:<9}{:<30}{key}", row.name.as_deref().unwrap_or("-"))
}

fn find_table<'a>(diff: &'a fm_store::SnapshotDiff, name: &str) -> Option<&'a TableDiff> {
    diff.tables.iter().find(|table| table.table == name)
}

fn compare_options(options: &[String]) -> Option<(Option<&str>, u32)> {
    let mut table = None;
    let mut limit = None;
    let mut rest = options.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--table" if table.is_none() => table = Some(rest.next()?.as_str()),
            "--limit" if limit.is_none() => limit = Some(rest.next()?.parse().ok()?),
            _ => return None,
        }
    }
    Some((table, limit.unwrap_or(50)))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn options(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn an_odd_number_of_options_is_refused() {
        assert!(page(&options(&["--limit"]), 10).is_none());
    }

    #[test]
    fn a_limit_that_does_not_parse_is_refused() {
        assert!(page(&options(&["--limit", "abc"]), 10).is_none());
        assert!(compare_options(&options(&["--limit", "abc"])).is_none());
    }

    #[test]
    fn a_source_without_a_value_is_refused() {
        assert!(prune_options(&options(&["--source"])).is_none());
    }

    #[test]
    fn pruning_zero_snapshots_is_refused() {
        assert!(prune_options(&options(&["--keep", "0"])).is_none());
    }
}
