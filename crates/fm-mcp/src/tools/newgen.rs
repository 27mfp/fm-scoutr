//! Local-only NewGen pack operations. The tool schema accepts neither a path to
//! an arbitrary catalog/pack nor a list of allegedly generated people.
use crate::reply::{Backend, Code, ToolError, ToolResult};
use fm_store::newgen::{self, Action};
use serde_json::Value;
use std::path::PathBuf;

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::new(
        Code::PreconditionFailed,
        Backend::SaveReader,
        message,
        "Check the three host paths and the verified roster in docs/newgen.md; preview again before applying.",
    )
}

fn location(key: &str) -> Result<PathBuf, ToolError> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| invalid(format!("Set {key} to an absolute path on the host")))
}

fn run(args: &Value, action: Action<'_>) -> ToolResult {
    let id = args["snapshot"]
        .as_i64()
        .ok_or_else(|| invalid("snapshot out of range"))?;
    let apply = args["apply"].as_bool().unwrap_or(false);
    let catalog = location("FM_SCOUTR_NEWGEN_CATALOG")?;
    let roster = location("FM_SCOUTR_NEWGEN_ROSTER")?;
    if action == Action::Import && !apply && std::env::var_os("FM_SCOUTR_NEWGEN_PACK").is_none() {
        // Opt in from the host, never via a tool argument. Do not return absolute
        // directory names over MCP and never resolve an implicit pack for a write.
        let configured = fm_core::paths::env_override("FM_SCOUTR_GRAPHICS", "FM_SCOUT_GRAPHICS")
            .ok_or_else(|| {
                invalid(
                    "Set FM_SCOUTR_NEWGEN_PACK, or set FM_SCOUTR_GRAPHICS for a discovery preview",
                )
            })?;
        let roots: Vec<_> = std::env::split_paths(&configured).collect();
        let pack = newgen::discover(&roots)
            .map_err(|e| invalid(e.to_string()))?
            .ok_or_else(|| {
                invalid("No eligible unmapped NewGen pack in the configured graphics roots")
            })?;
        let mut result = newgen::run(
            &catalog,
            &pack.path,
            &roster,
            id,
            Action::ImportDiscovered,
            false,
        )
        .map_err(|e| invalid(e.to_string()))?;
        result["pack_discovered"] = Value::Bool(true);
        result["apply_requires"] =
            Value::String("Set FM_SCOUTR_NEWGEN_PACK to the intended folder on the host".into());
        return Ok(result);
    }
    newgen::run(
        &catalog,
        &location("FM_SCOUTR_NEWGEN_PACK")?,
        &roster,
        id,
        action,
        apply,
    )
    .map_err(|e| invalid(e.to_string()))
}
/// `save_newgen_roster`: builds the trusted roster from live NewGen flags (`game_newgen_flags`)
/// and the catalog's names and birth dates. The catalog and roster paths stay the host's.
pub(super) fn roster(args: &Value) -> ToolResult {
    let missing = |message: &str| {
        ToolError::invalid(
            message.to_string(),
            "Pass snapshot, profile, pack_sex and the flags rows from game_newgen_flags.",
        )
    };
    let snapshot = args["snapshot"]
        .as_i64()
        .ok_or_else(|| missing("snapshot out of range"))?;
    let profile = args["profile"]
        .as_str()
        .ok_or_else(|| missing("profile is required"))?;
    let pack_sex = args["pack_sex"]
        .as_str()
        .ok_or_else(|| missing("pack_sex is required"))?;
    let rows = args["flags"]
        .as_array()
        .ok_or_else(|| missing("flags is required"))?;
    let flag = |row: &Value, key: &str| -> Result<Option<bool>, ToolError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(missing(&format!("{key} must be a boolean"))),
        }
    };
    let mut flags = Vec::with_capacity(rows.len());
    for row in rows {
        let unique_id = row["unique_id"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok());
        let is_newgen = flag(row, "is_newgen")?;
        let is_person_female = flag(row, "is_person_female")?;
        let Some(unique_id) = unique_id else {
            // An unbound reference carries no uid and no flags: nothing to classify.
            if is_newgen.is_none() && is_person_female.is_none() {
                continue;
            }
            return Err(missing("a classified row arrived without a person UID"));
        };
        flags.push(newgen::FlagRow {
            unique_id,
            is_newgen,
            is_person_female,
        });
    }
    let truncated = args["truncated"].as_bool().unwrap_or(false);
    if truncated && !args["allow_truncated"].as_bool().unwrap_or(false) {
        return Err(missing(
            "the flag read was truncated, so the roster could miss people; raise the flag limit and read again, or pass allow_truncated: true",
        ));
    }
    let replace = args["replace"].as_bool().unwrap_or(false);
    let apply = args["apply"].as_bool().unwrap_or(false);
    newgen::write_roster(
        &location("FM_SCOUTR_NEWGEN_CATALOG")?,
        &location("FM_SCOUTR_NEWGEN_ROSTER")?,
        snapshot,
        profile,
        pack_sex,
        &flags,
        replace,
        apply,
    )
    .map_err(|e| invalid(e.to_string()))
}

pub(super) fn scan(args: &Value) -> ToolResult {
    run(args, Action::Scan)
}
pub(super) fn list(args: &Value) -> ToolResult {
    run(
        args,
        Action::List {
            offset: args["offset"].as_u64().unwrap_or(0) as usize,
            limit: args["limit"].as_u64().unwrap_or(50) as usize,
        },
    )
}
pub(super) fn facepack_import(args: &Value) -> ToolResult {
    run(args, Action::Import)
}
pub(super) fn facepack_status(args: &Value) -> ToolResult {
    run(args, Action::Status)
}
pub(super) fn assign(args: &Value) -> ToolResult {
    run(
        args,
        Action::Assign {
            unique_id: args["unique_id"]
                .as_u64()
                .ok_or_else(|| invalid("missing person UID"))?
                .try_into()
                .map_err(|_| invalid("invalid person UID"))?,
            face: args["face"]
                .as_str()
                .ok_or_else(|| invalid("missing face"))?,
            replace: args["replace"].as_bool().unwrap_or(false),
        },
    )
}
pub(super) fn assign_all(args: &Value) -> ToolResult {
    run(args, Action::AssignAll)
}
pub(super) fn sync(args: &Value) -> ToolResult {
    run(
        args,
        Action::Sync {
            activate: args["activate"].as_bool().unwrap_or(false),
        },
    )
}
pub(super) fn preview(args: &Value) -> ToolResult {
    run(args, Action::Preview)
}
pub(super) fn restore(args: &Value) -> ToolResult {
    run(args, Action::Restore)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        tools,
        write_guard::{GuardDecision, enforce_and_prepare},
    };
    use serde_json::json;
    #[test]
    fn ten_guarded_actions_reject_arbitrary_files_and_origin_claims() {
        let all: Vec<_> = tools::TOOLS
            .iter()
            .filter(|t| t.name.starts_with("save_newgen_"))
            .collect();
        assert_eq!(all.len(), 10);
        for t in all {
            assert_eq!(t.backend, Backend::SaveReader);
            for args in [
                json!({"snapshot":1,"pack":"/tmp/x"}),
                json!({"snapshot":1,"is_newgen":true}),
                json!({"snapshot":0}),
            ] {
                assert_eq!(
                    tools::execute(t.name, &args).unwrap().unwrap_err().code,
                    Code::InvalidArgument
                );
            }
            if !t.read_only {
                let GuardDecision::Run(prepared) =
                    enforce_and_prepare(t, &json!({"snapshot":1})).unwrap()
                else {
                    panic!("native previews required")
                };
                assert!(!prepared["apply"].as_bool().unwrap_or(false));
            }
        }
    }
}
