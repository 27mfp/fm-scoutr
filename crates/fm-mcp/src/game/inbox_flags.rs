//! Never open a message to change its flags: opening can itself mark it read.
use super::{bridge, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};

fn identity<'a>(list: &'a Value, id: &str, key: &str) -> R<(&'a str, bool)> {
    let rows = list["messages"]
        .as_array()
        .ok_or_else(|| unavailable("no inbox list"))?;
    if list["partial"] == true || list["count"].as_u64() != Some(rows.len() as u64) {
        return Err(unavailable(
            "inbox list incomplete; cannot prove the target's identity",
        ));
    }
    let msg = unique(
        rows.iter()
            .filter(|m| m["id"].as_str() == Some(id))
            .collect(),
        "message ID",
    )?;
    let title = required(msg, "title")?;
    if rows
        .iter()
        .filter(|m| m["title"].as_str() == Some(title))
        .count()
        != 1
    {
        return Err(unavailable(
            "another message shares that title; cannot bind its visible row safely",
        ));
    }
    let flag = msg[key]
        .as_bool()
        .ok_or_else(|| unavailable("message flag absent or unknown"))?;
    Ok((title, flag))
}
pub(crate) fn run(v: &Value) -> ToolResult {
    let id = required(v, "message_id")?;
    let action = required(v, "action")?;
    let (field, want, ev, ids): (_, _, &[&str], &[&str]) = match action {
        "read" => (
            "read",
            true,
            &["EventFmxMarkNewsItemAsRead", "#75"],
            &["MarkAsReadButton"],
        ),
        "unread" => (
            "read",
            false,
            &["EventFmxMarkNewsItemAsUnread", "#138"],
            &["MarkAsUnreadButton"],
        ),
        "important" => (
            "important",
            true,
            &["EventFmxMarkNewsItemImportant"],
            &["MarkImportantButton"],
        ),
        _ => return Err(unavailable("unknown inbox flag")),
    };
    let initial = bridge::inbox_list(true, false)?;
    let (title, old) = identity(&initial, id, field)?;
    if old != want {
        checked_click(|| {
            let latest = bridge::inbox_list(true, false)?;
            if identity(&latest, id, field)? != (title, old) {
                return Err(unavailable(
                    "message identity or flag changed before dispatch",
                ));
            }
            // Do not open PortalMessagesTool: it can mark the first message read on focus.
            let root = panel(&["PortalMessagesTool"])?;
            let row = target(&root, title)?;
            button(&row, ev, ids)
        })?;
        verified("inbox flag", || {
            let now = bridge::inbox_list(true, false)?;
            Ok((identity(&now, id, field)? == (title, want)).then_some(()))
        })?;
    }
    Ok(json!({"message_id":id,"action":action,"changed":old!=want,"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_is_stable_across_reordering_but_not_duplicate_titles() {
        for title in ["Decisão do conselho", "Board decision"] {
            let mut l = json!({"count":2,"partial":false,"messages":[{"id":"b","title":"Other","read":true},{"id":"a","title":title,"read":false,"important":true}]});
            assert_eq!(identity(&l, "a", "read").unwrap(), (title, false));
            assert_eq!(identity(&l, "a", "important").unwrap(), (title, true));
            l["messages"][0]["title"] = json!(title);
            assert!(identity(&l, "a", "read").is_err());
            l["partial"] = json!(true);
            assert!(identity(&l, "a", "read").is_err());
        }
    }
}
