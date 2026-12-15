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
    newgen::run(
        &location("FM_SCOUTR_NEWGEN_CATALOG")?,
        &location("FM_SCOUTR_NEWGEN_PACK")?,
        &location("FM_SCOUTR_NEWGEN_ROSTER")?,
        id,
        action,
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
    fn nine_guarded_actions_reject_arbitrary_files_and_origin_claims() {
        let all: Vec<_> = tools::TOOLS
            .iter()
            .filter(|t| t.name.starts_with("save_newgen_"))
            .collect();
        assert_eq!(all.len(), 9);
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
