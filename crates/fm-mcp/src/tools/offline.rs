//! MCP entry points for the native save reader, catalog, and verified writer.

use std::path::{Path, PathBuf};

use fm_core::{backup, patch, tables};
use fm_store::{Catalog, Snapshot};
use serde_json::{Value, json};

use crate::reply::{Backend, Code, ToolError, ToolResult};
use crate::save::{club, saves::save_failed, squad};

fn path<'a>(args: &'a Value, key: &str) -> &'a Path {
    Path::new(
        args[key]
            .as_str()
            .expect("required path validated by schema"),
    )
}

fn save(args: &Value) -> Result<PathBuf, ToolError> {
    squad::pick_save(args["save"].as_str())
}

fn limit(args: &Value) -> usize {
    args["limit"].as_u64().unwrap_or(25) as usize
}

fn table(args: &Value) -> &str {
    args["table"]
        .as_str()
        .expect("required table validated by schema")
}

fn rows_json(rows: impl IntoIterator<Item = String>) -> Result<Vec<Value>, ToolError> {
    rows.into_iter()
        .map(|row| serde_json::from_str(&row).map_err(save_failed))
        .collect()
}

pub fn tables(_: &Value) -> ToolResult {
    Ok(json!({"tables": tables::IMPLEMENTED}))
}

pub fn table_read(args: &Value) -> ToolResult {
    let name = table(args);
    let season = args["season"].as_u64().map(|year| year as u16);
    if season.is_some() && name != "player-season-history" {
        return Err(ToolError::invalid(
            "season applies only to player-season-history",
            "Remove season or choose that table.",
        ));
    }
    let active_only = args["active_only"].as_bool().unwrap_or(false);
    if active_only && name != "injuries" {
        return Err(ToolError::invalid(
            "active_only applies only to injuries",
            "Remove active_only or choose table \"injuries\".",
        ));
    }
    let source = save(args)?;
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let read = if active_only {
        club::open(&source)?
            .active_injuries()
            .map_err(save_failed)?
    } else {
        club::open(&source)?
            .table_filtered(name, season, offset + limit(args) + 1)
            .map_err(save_failed)?
            .ok_or_else(|| {
                ToolError::new(
                    Code::NotFound,
                    Backend::SaveReader,
                    "table has no reader",
                    "Call save_tables_list.",
                )
            })?
    };
    page(
        read.rows.into_iter().skip(offset),
        name,
        offset,
        limit(args),
        json!({
            "save": source, "summary": read.summary, "season": season, "active_only": active_only
        }),
    )
}

fn page(
    rows: impl IntoIterator<Item = String>,
    name: &str,
    offset: usize,
    limit: usize,
    mut result: Value,
) -> ToolResult {
    let mut rows = rows_json(rows.into_iter().take(limit + 1))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    result["table"] = json!(name);
    result["offset"] = json!(offset);
    result["next_offset"] = json!(more.then_some(offset + limit));
    result["rows"] = json!(rows);
    Ok(result)
}

fn catalog(args: &Value, write: bool) -> Result<Catalog, ToolError> {
    let path = path(args, "catalog");
    if write {
        Catalog::open(path)
    } else {
        Catalog::open_read_only(path)
    }
    .map_err(save_failed)
}

fn snapshot_id(args: &Value, key: &str) -> Result<i64, ToolError> {
    args[key].as_i64().ok_or_else(|| {
        ToolError::invalid(
            format!("{key} exceeds the supported snapshot ID range"),
            "Pass a catalog snapshot ID.",
        )
    })
}

fn snapshot(row: Snapshot) -> Value {
    json!({"id": row.id, "source": row.source, "career": row.save_name, "game": row.game,
        "build": row.build, "game_date": row.game_date, "size_bytes": row.size_bytes,
        "imported_at": row.imported_at})
}

pub fn catalog_list(args: &Value) -> ToolResult {
    let rows = catalog(args, false)?.snapshots().map_err(save_failed)?;
    Ok(json!({"snapshots": rows.into_iter().map(snapshot).collect::<Vec<_>>()}))
}

pub fn catalog_import(args: &Value) -> ToolResult {
    let mut catalog = catalog(args, true)?;
    let id = catalog.ingest(save(args)?, |_| {}).map_err(save_failed)?;
    Ok(json!({"snapshot": snapshot(catalog.snapshot(id).map_err(save_failed)?)}))
}

pub fn catalog_tables(args: &Value) -> ToolResult {
    let id = snapshot_id(args, "snapshot")?;
    let rows = catalog(args, false)?
        .table_counts(id)
        .map_err(save_failed)?;
    Ok(
        json!({"snapshot": id, "tables": rows.into_iter().map(|(name, count)|
        json!({"table": name, "count": count})).collect::<Vec<_>>()}),
    )
}

pub fn catalog_read(args: &Value) -> ToolResult {
    let id = snapshot_id(args, "snapshot")?;
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let name = table(args);
    let rows = catalog(args, false)?
        .table_rows(id, name, offset as u32, limit(args) as u32 + 1)
        .map_err(save_failed)?;
    page(rows, name, offset, limit(args), json!({"snapshot": id}))
}

pub fn catalog_compare(args: &Value) -> ToolResult {
    let catalog = catalog(args, false)?;
    let old = snapshot_id(args, "old")?;
    let new = snapshot_id(args, "new")?;
    if let Some(name) = args["table"].as_str() {
        let changes = catalog
            .compare_rows(old, new, name, limit(args) as u32)
            .map_err(save_failed)?;
        return Ok(
            json!({"old": old, "new": new, "table": name, "limit": limit(args),
            "changes": changes.into_iter().map(|row| json!({"key": row.key, "name": row.name,
                "change": format!("{:?}", row.change).to_lowercase(),
                "fields": row.fields.into_iter().map(|field| json!({"path": field.path,
                    "before": field.old, "after": field.new})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()}),
        );
    }
    let diff = catalog.compare(old, new).map_err(save_failed)?;
    Ok(json!({"old": snapshot(diff.old), "new": snapshot(diff.new),
        "tables": diff.tables.into_iter().map(|row| json!({"table": row.table, "key": row.key,
            "old_imported": row.old_imported, "new_imported": row.new_imported,
            "comparable": row.comparable, "old_rows": row.old_rows, "new_rows": row.new_rows,
            "unchanged": row.unchanged, "added": row.added, "removed": row.removed,
            "keys_added": row.keys_added, "keys_removed": row.keys_removed,
            "keys_changed": row.keys_changed})).collect::<Vec<_>>()}))
}

fn backup_info(copy: backup::Backup) -> Value {
    json!({"path": copy.path, "save_name": copy.save_name, "bytes": copy.bytes,
        "created": backup::timestamp(copy.created), "game_date": copy.game_date.map(|date| date.to_string())})
}

pub fn backup_list(args: &Value) -> ToolResult {
    let root = backup::root();
    let copies = if let Some(source) = args["save"].as_str() {
        backup::list_save(Path::new(source), &root)
    } else {
        backup::list(&root)
    }
    .map_err(save_failed)?;
    Ok(json!({"backups": copies.into_iter().map(backup_info).collect::<Vec<_>>()}))
}

pub fn backup_create(args: &Value) -> ToolResult {
    let keep = args["keep"].as_u64().unwrap_or(backup::DEFAULT_KEEP as u64) as usize;
    let (copy, evicted) =
        backup::backup(path(args, "save"), &backup::root(), keep).map_err(save_failed)?;
    Ok(json!({"backup": backup_info(copy), "evicted": evicted}))
}

pub fn backup_restore(args: &Value) -> ToolResult {
    let target = path(args, "save");
    let report = backup::restore_to_save(
        path(args, "backup"),
        target,
        &backup::root(),
        args["force"].as_bool().unwrap_or(false),
    )
    .map_err(save_failed)?;
    Ok(json!({"save": target, "previous": report.copy.map(backup_info), "evicted": report.evicted}))
}

pub fn presets(_: &Value) -> ToolResult {
    Ok(
        json!({"fields": patch::field_names(), "presets": patch::builtin_presets().into_iter()
        .map(|preset| preset.name).collect::<Vec<_>>()}),
    )
}

fn edit_report(report: patch::ApplyReport) -> Value {
    json!({"output": report.output, "journal": report.journal, "bytes": report.bytes,
        "edits": report.edits.into_iter().map(|edit| json!({"uid": edit.uid, "field": edit.field,
            "before": field_value(edit.before), "after": field_value(edit.after), "changed": edit.changed
        })).collect::<Vec<_>>()})
}

fn field_value(value: patch::FieldValue) -> Value {
    match value {
        patch::FieldValue::Number(number) => json!(number),
        patch::FieldValue::RangeCode(code) => json!({"range_code": code}),
        patch::FieldValue::Date(date) => json!(date.to_string()),
    }
}

fn journal_destination(args: &Value) -> Result<&Path, ToolError> {
    let journal = path(args, "journal");
    let output = path(args, "output");
    let destination = |file: &Path| {
        let parent = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = file.file_name().ok_or_else(|| {
            ToolError::invalid("expected a file path", "Pass a path ending in a file name.")
        })?;
        Ok::<_, ToolError>(parent.canonicalize().map_err(save_failed)?.join(name))
    };
    if destination(journal)? == destination(output)? || journal.symlink_metadata().is_ok() {
        return Err(ToolError::invalid(
            "journal must be a new file distinct from the output",
            "Pass a new journal path.",
        ));
    }
    Ok(journal)
}

fn patch_edits(args: &Value) -> Result<Vec<(u32, patch::Field, patch::PatchValue)>, ToolError> {
    args["edits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| {
            let name = edit["field"].as_str().unwrap();
            let field = patch::Field::named(name).ok_or_else(|| {
                ToolError::invalid(
                    format!("unknown field {name:?}"),
                    "Call save_presets_list for writable fields.",
                )
            })?;
            let value = match &edit["value"] {
                Value::Number(number) => {
                    let raw = number.as_u64().ok_or_else(|| {
                        ToolError::invalid(
                            format!("value {number} for {name} must be a non-negative integer"),
                            "Pass a non-negative integer or a formatted string (e.g. YYYY-MM-DD for date fields).",
                        )
                    })?;
                    u32::try_from(raw).map(patch::PatchValue::Number).map_err(|_| {
                        ToolError::invalid(
                            format!("value {raw} for {name} exceeds u32"),
                            "Pass a value within the field's range.",
                        )
                    })?
                }
                Value::String(text) => field.parse_input(text).map_err(|message| {
                    ToolError::invalid(
                        message,
                        "Pass a valid value (e.g. YYYY-MM-DD for dates, a squad status name/code, or an exact name or ID in the matching name table).",
                    )
                })?,
                other => {
                    return Err(ToolError::invalid(
                        format!("value {other} for {name} must be an integer or string"),
                        "Pass a non-negative integer or formatted string.",
                    ));
                }
            };
            let uid = edit["uid"].as_u64().and_then(|u| u32::try_from(u).ok()).ok_or_else(|| {
                ToolError::invalid("invalid person UID", "Pass a UID in the u32 range.")
            })?;
            Ok((uid, field, value))
        })
        .collect()
}

pub fn patch_fields(args: &Value) -> ToolResult {
    let edits = patch_edits(args)?;
    let report = patch::apply_values(
        path(args, "save"),
        path(args, "output"),
        &edits,
        false,
        Some(journal_destination(args)?),
        args["allow_borrowed_layout"].as_bool().unwrap_or(false),
    )
    .map_err(save_failed)?;
    Ok(edit_report(report))
}

pub fn patch_bulk(args: &Value) -> ToolResult {
    let name = args["preset"].as_str().unwrap();
    let preset = patch::builtin_preset(name).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown preset {name:?}"),
            "Call save_presets_list for preset names.",
        )
    })?;
    let uids: Vec<u32> = args["uids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|uid| uid.as_u64().unwrap() as u32)
        .collect();
    let report = patch::apply_preset(
        path(args, "save"),
        path(args, "output"),
        &uids,
        &preset,
        false,
        Some(journal_destination(args)?),
        args["allow_borrowed_layout"].as_bool().unwrap_or(false),
    )
    .map_err(save_failed)?;
    Ok(edit_report(report))
}

pub fn patch_undo(args: &Value) -> ToolResult {
    let report =
        patch::undo(path(args, "journal"), path(args, "output"), false).map_err(save_failed)?;
    Ok(json!({"output": report.path, "bytes": report.bytes,
        "restored": report.restored.into_iter().map(|row| json!({"uid": row.uid,
            "field": row.field, "value": field_value(row.value)})).collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_patch_keeps_name_inputs_typed_and_never_wraps_uids_or_ids() {
        let edits = patch_edits(&json!({"edits":[
            {"uid":1000,"field":"first_name_id","value":"Jane"},
            {"uid":2000,"field":"staff.surname_id","value":"De Sá"},
            {"uid":2000,"field":"staff.common_name_id","value":0}
        ]}))
        .unwrap();
        assert_eq!(edits[0].2, patch::PatchValue::Name("Jane".into()));
        assert_eq!(edits[1].1.name(), "staff.surname_id");
        assert_eq!(edits[1].2, patch::PatchValue::Name("De Sá".into()));
        assert_eq!(edits[2].2, patch::PatchValue::Number(0));
        assert!(
            presets(&Value::Null).unwrap()["fields"]
                .as_str()
                .unwrap()
                .contains("staff.common_name_id")
        );
        for (uid, value) in [
            (json!(4_294_967_296u64), json!(1)),
            (json!(1), json!(4_294_967_296u64)),
            (json!(1), json!(" ")),
        ] {
            assert!(
                patch_edits(&json!({"edits":[{"uid":uid,"field":"surname_id","value":value}]}))
                    .is_err()
            );
        }
    }

    #[test]
    fn a_table_page_offers_an_offset_only_when_more_rows_exist() {
        let rows = ["{\"id\":1}", "{\"id\":2}", "{\"id\":3}"];
        let args = json!({"snapshot": 7});
        let first = page(rows.map(String::from), "clubs", 0, 2, args.clone()).unwrap();
        assert_eq!(first["rows"], json!([{"id": 1}, {"id": 2}]));
        assert_eq!(first["next_offset"], json!(2));
        assert_eq!(first["snapshot"], json!(7));
        let last = page([rows[2].to_owned()], "clubs", 2, 2, args).unwrap();
        assert_eq!(last["rows"], json!([{"id": 3}]));
        assert!(last["next_offset"].is_null());
    }

    #[test]
    fn active_only_is_refused_for_tables_other_than_injuries() {
        let err = table_read(&json!({"table": "players", "active_only": true})).unwrap_err();
        assert!(err.message.contains("active_only applies only to injuries"));
    }
}
