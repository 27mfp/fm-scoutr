//! User-visible inbox pages can be partial. The native operation resolves the persistent
//! ID against the manager's unhydrated list; it never opens a message or clicks a title.
use super::{bridge, visible_actions::required};
use crate::reply::{Backend, Code, ToolError, ToolResult};
use serde_json::{Value, json};

const CHECK_INBOX: &str =
    "Read the flag with game_inbox_list (detail: true) before repeating the action.";

fn checked_receipt(id: &str, action: &str, receipt: Value) -> ToolResult {
    let want = action != "unread";
    let before = receipt["before"].as_bool();
    let after = receipt["after"].as_bool();
    let dispatched = receipt["dispatched"].as_bool();
    if receipt["message_id"].as_str() != Some(id)
        || receipt["action"].as_str() != Some(action)
        || before.is_none()
        || after != Some(want)
        || dispatched != Some(before != after)
    {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            "The bridge did not confirm the requested flag on the same inbox message.",
            CHECK_INBOX,
        )
        .with_details(json!({"message_id":id,"action":action,"may_have_run":true})));
    }
    Ok(json!({"message_id":id,"action":action,"changed":before != after,"verified":true}))
}

pub(crate) fn run(v: &Value) -> ToolResult {
    let id = required(v, "message_id")?;
    let action = required(v, "action")?;
    if !matches!(action, "read" | "unread" | "important") {
        return Err(ToolError::invalid(
            "Unknown inbox flag.",
            "Use read, unread or important.",
        ));
    }
    // The common guard owns previews and refuses writes in a live/unknown match state.
    if v["apply"] != true {
        return Err(ToolError::invalid(
            "inbox mark was not confirmed.",
            "Preview through game_inbox_mark, then pass apply: true.",
        ));
    }
    let receipt = bridge::inbox_mark(id, action).map_err(|mut error| {
        // No automatic repeat if the transport lost a reply after accepting the operation.
        error.retryable = false;
        error.next_step = CHECK_INBOX.into();
        error
    })?;
    checked_receipt(id, action, receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_matching_native_observation_confirms_a_write_or_noop() {
        for (action, want) in [("unread", false), ("read", true), ("important", true)] {
            for before in [want, !want] {
                let receipt = json!({"message_id":"n:1","action":action,"before":before,
                    "after":want,"dispatched":before != want});
                assert_eq!(
                    checked_receipt("n:1", action, receipt.clone()).unwrap()["changed"],
                    before != want
                );
                for (field, invalid) in [
                    ("message_id", json!("n:2")),
                    ("action", json!("other")),
                    ("before", Value::Null),
                    ("after", json!(!want)),
                    ("after", Value::Null),
                    ("dispatched", json!(before == want)),
                ] {
                    let mut bad = receipt.clone();
                    bad[field] = invalid;
                    assert_eq!(
                        checked_receipt("n:1", action, bad).unwrap_err().code,
                        Code::NotConfirmed
                    );
                }
            }
        }
    }
}
