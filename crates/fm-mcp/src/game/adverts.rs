use super::{secondary_tabs, ui, visible_actions::*};
use crate::reply::ToolResult;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LIST: &[&str] = &[
    "CurrentAdverts",
    "CurrentAdvertsList",
    "ActiveJobAdverts",
    "JobAdvertsTable",
];
fn root() -> R<ui::Element> {
    let centre = panel(&["JobCentreCard"])?;
    unique(named(&centre, LIST)?, "active staff adverts list")
}
fn counts(xs: &[String]) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::new();
    for x in xs {
        *result.entry(x.clone()).or_default() += 1
    }
    result
}
fn removed(before: &[String], after: &[String], role: &str) -> bool {
    let mut b = counts(before);
    b.remove(role) == Some(1) && b == counts(after)
}
fn snapshot(root: &ui::Element) -> R<(Vec<String>, Option<usize>)> {
    let rows = named(root, &["advert-title", "JobRoleName", "primary-text"])?;
    let mut names = vec![];
    for e in rows {
        if !e.under("column-headers") {
            row_for(root, &e)?;
            if let Some(v) = ui::plain(&e) {
                names.push(v)
            }
        }
    }
    let total = named(root, &["advert-count", "ResultCount", "AdvertsCount"])?;
    let count = if total.len() == 1 {
        ui::plain(&total[0]).and_then(|s| s.parse().ok())
    } else {
        None
    };
    if names.is_empty() && count != Some(0) && named(root, &["EmptyState", "NoResults"])?.is_empty()
    {
        return Err(unavailable(
            "no rendered adverts or identifiable empty state",
        ));
    }
    Ok((names, count))
}
pub(crate) fn list() -> ToolResult {
    if !ui::panel_open("JobCentreCard")? {
        secondary_tabs::open_by_event("RecruitmentScreen", "JobCentreCard")?;
    }
    let (ads, count) = snapshot(&root()?)?;
    Ok(json!({"adverts":ads,"total":count,"scope":"visible_rows"}))
}
pub(crate) fn run(v: &Value) -> ToolResult {
    if v["action"].as_str().unwrap_or("list") == "list" {
        return list();
    }
    let title = required(v, "advert")?;
    let (before, count) = snapshot(&root()?)?;
    if count != Some(before.len()) || before.iter().filter(|x| x.as_str() == title).count() != 1 {
        return Err(unavailable(
            "removal needs a complete counted advert list and one exact advert",
        ));
    }
    checked_click(|| {
        let root = root()?;
        if snapshot(&root)? != (before.clone(), count) {
            return Err(unavailable("advert list changed; removal refused"));
        }
        button(
            &target(&root, title)?,
            &["EventFmxRemoveJobAdvert"],
            &["RemoveJobAdvertButton"],
        )
    })?;
    verified("remove staff advert", || {
        let (after, total) = snapshot(&root()?)?;
        Ok((total == Some(after.len()) && removed(&before, &after, title)).then_some(()))
    })?;
    Ok(json!({"removed":title,"verified":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_proves_same_other_adverts_and_refuses_homonyms_in_pt_en() {
        for target in ["Preparador", "Coach"] {
            let a = vec![target.to_string(), "X".into()];
            assert!(removed(&a, &["X".into()], target));
            assert!(!removed(&a, &["Y".into()], target));
            assert!(!removed(&[target.into(), target.into()], &[], target));
        }
    }
}
