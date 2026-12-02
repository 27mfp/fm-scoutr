//! The shared moves of the Rust-composed game flows (ADR 0011): find elements, press them, wait
//! for a screen, and say when a step did not land.
//!
//! Every flow module (manager profiles, inbox and induction, match day) builds on these over the
//! UI bridge primitives; none of them sends a pointer event.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::game::bridge;
use crate::reply::{Backend, Code, ToolError};

/// The first-visit tutorial dialog, as `game_state` lists it in `open_panels`.
pub(crate) const TUTORIAL: &str = "TutorialDialog";

/// How long the UI gets to settle after a press, and between polls.
#[cfg(not(test))]
pub(crate) const SETTLE: Duration = Duration::from_millis(400);
#[cfg(test)]
pub(crate) const SETTLE: Duration = Duration::from_millis(1);

/// How many polls a screen change gets before it counts as not happening (about 16 seconds).
pub(crate) const WAIT_TRIES: u32 = 40;

/// The UI bridge's own cap on `ui_find` matches.
pub(crate) const FIND_LIMIT: i64 = 200;

/// One element as `ui_find` reports it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Element {
    pub(crate) path: String,
    pub(crate) name: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) value: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) shown: bool,
    pub(crate) children: usize,
    pub(crate) ancestors: Vec<String>,
}

impl Element {
    pub(crate) fn parse(value: &Value) -> Self {
        let text = |key: &str| value[key].as_str().map(str::to_string);
        Self {
            path: text("path").unwrap_or_default(),
            name: text("name"),
            text: text("text"),
            value: text("value"),
            enabled: value["enabled"].as_bool().unwrap_or(true),
            shown: value["shown"].as_bool().unwrap_or(false),
            children: value["children"].as_u64().unwrap_or(0) as usize,
            ancestors: value["ancestors"]
                .as_array()
                .map(|names| {
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub(crate) fn under(&self, anchor: &str) -> bool {
        self.ancestors.iter().any(|name| name == anchor)
    }

    pub(crate) fn contains(&self, other: &Element) -> bool {
        other.path.starts_with(&format!("{}/", self.path))
    }
}

/// A small deterministic generator (xorshift64*), so a run can be replayed from its seed.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(crate) fn from_clock() -> (Self, u64) {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(1);
        (Self::new(seed), seed)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..bound`; `bound` must not be zero.
    pub(crate) fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    /// `count` distinct indexes in `0..bound`, in the order drawn.
    pub(crate) fn sample(&mut self, bound: usize, count: usize) -> Vec<usize> {
        let mut pool: Vec<usize> = (0..bound).collect();
        let mut drawn = Vec::new();
        while drawn.len() < count && !pool.is_empty() {
            drawn.push(pool.swap_remove(self.below(pool.len())));
        }
        drawn
    }
}

/// Where a label sits among `options`: equal ignoring case, or `None`.
pub(crate) fn position(options: &[String], want: &str) -> Option<usize> {
    let want = want.trim().to_lowercase();
    options
        .iter()
        .position(|option| option.trim().to_lowercase() == want)
}

pub(crate) fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(parent, _)| parent)
}

/// The longest path both share, segment by segment.
pub(crate) fn common_prefix<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let mut prefix: Option<Vec<&str>> = None;
    for path in paths {
        let segments: Vec<&str> = path.split('/').collect();
        prefix = Some(match prefix {
            None => segments,
            Some(prefix) => prefix
                .iter()
                .zip(&segments)
                .take_while(|(left, right)| left == right)
                .map(|(left, _)| *left)
                .collect(),
        });
    }
    prefix.unwrap_or_default().join("/")
}

pub(crate) fn pause() {
    std::thread::sleep(SETTLE);
}

/// A step that did not land: the read after it did not show what the press should have done.
pub(crate) fn not_confirmed(step: &str, message: impl Into<String>) -> ToolError {
    ToolError::new(
        Code::NotConfirmed,
        Backend::GameBridge,
        message,
        "Call game_state and game_ui_find to see the screen, then finish the step with game_ui_press.",
    )
    .with_details(json!({ "step": step }))
}

pub(crate) fn invalid_choice(step: &str, want: &str, options: &[String]) -> ToolError {
    ToolError::invalid(
        format!("{step}: {want:?} is not one of the options the game shows"),
        "Pass one of the listed options exactly as the game shows it, or leave the argument out for a random one.",
    )
    .with_details(json!({ "step": step, "options": options }))
}

pub(crate) fn find(query: Value) -> Result<Vec<Element>, ToolError> {
    let Value::Object(mut query) = query else {
        return Ok(Vec::new());
    };
    query.entry("limit").or_insert(json!(FIND_LIMIT));
    let reply = bridge::ui_find(query)?;
    Ok(reply["matches"]
        .as_array()
        .map(|matches| matches.iter().map(Element::parse).collect())
        .unwrap_or_default())
}

pub(crate) fn shown(query: Value) -> Result<Vec<Element>, ToolError> {
    Ok(find(query)?
        .into_iter()
        .filter(|element| element.shown)
        .collect())
}

pub(crate) fn shown_under(anchor: &str, kind: &str) -> Result<Vec<Element>, ToolError> {
    Ok(shown(json!({ "type": kind }))?
        .into_iter()
        .filter(|element| element.under(anchor))
        .collect())
}

/// The innermost scroll view around `element`: the one that virtualises its list.
pub(crate) fn scroll_of(element: &Element) -> Result<Option<String>, ToolError> {
    Ok(find(json!({ "type": "SIScrollView" }))?
        .into_iter()
        .filter(|scroll| scroll.contains(element))
        .max_by_key(|scroll| scroll.path.len())
        .map(|scroll| scroll.path))
}

pub(crate) fn press(element: &Element) -> Result<Value, ToolError> {
    bridge::ui_press(&element.path, None, false)
}

pub(crate) fn open_panels() -> Result<Vec<String>, ToolError> {
    let state = bridge::game_state()?;
    Ok(state["open_panels"]
        .as_array()
        .map(|panels| {
            panels
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

/// Poll until `check` yields a value, pausing between tries.
pub(crate) fn wait_for<T>(
    step: &str,
    what: &str,
    check: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<T, ToolError> {
    wait_tries(step, what, WAIT_TRIES, check)
}

pub(crate) fn wait_tries<T>(
    step: &str,
    what: &str,
    tries: u32,
    mut check: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<T, ToolError> {
    for _ in 0..tries {
        if let Some(found) = check()? {
            return Ok(found);
        }
        pause();
    }
    Err(not_confirmed(
        step,
        format!("{step}: {what} did not happen"),
    ))
}

/// Wait for `panel` to open, then dismiss any tutorial that opened with it.
pub(crate) fn wait_for_panel(step: &str, panel: &str) -> Result<(), ToolError> {
    wait_for_panel_tries(step, panel, WAIT_TRIES)
}

pub(crate) fn wait_for_panel_tries(step: &str, panel: &str, tries: u32) -> Result<(), ToolError> {
    wait_tries(step, &format!("the {panel} screen opening"), tries, || {
        Ok(open_panels()?
            .iter()
            .any(|open| open == panel)
            .then_some(()))
    })?;
    pause();
    dismiss_tutorials()
}

/// Close the first-visit tutorial dialogs, pressing their buttons until none is open.
pub(crate) fn dismiss_tutorials() -> Result<(), ToolError> {
    for _ in 0..10 {
        if !open_panels()?.iter().any(|panel| panel == TUTORIAL) {
            return Ok(());
        }
        let buttons: Vec<Element> = shown(json!({ "type": "SIButton" }))?
            .into_iter()
            .filter(|button| {
                button
                    .ancestors
                    .iter()
                    .any(|name| name.to_lowercase().contains("tutorial"))
            })
            .collect();
        let Some(button) = buttons.first() else {
            return Err(not_confirmed(
                "tutorial",
                "a tutorial dialog is open and holds no button to close it",
            ));
        };
        press(button)?;
        pause();
        pause();
    }
    Err(not_confirmed(
        "tutorial",
        "the tutorial dialogs kept opening",
    ))
}

/// The label of each element: the first non-empty `SIText` below it, read in one `ui_find`.
pub(crate) fn labels(elements: &[Element]) -> Result<Vec<Option<String>>, ToolError> {
    labels_named(elements, None)
}

/// The same, taking only the `SIText` elements named `name` when one is given (a list row that
/// also carries a description or a badge names its title).
pub(crate) fn labels_named(
    elements: &[Element],
    name: Option<&str>,
) -> Result<Vec<Option<String>>, ToolError> {
    labels_named_except(elements, name, &[])
}

/// [`labels_named`], skipping texts under an ancestor named in `except` (a badge beside the
/// label that carries the same element name).
pub(crate) fn labels_named_except(
    elements: &[Element],
    name: Option<&str>,
    except: &[&str],
) -> Result<Vec<Option<String>>, ToolError> {
    if elements.is_empty() {
        return Ok(Vec::new());
    }
    let under = if elements.len() == 1 {
        elements[0].path.clone()
    } else {
        common_prefix(elements.iter().map(|element| element.path.as_str()))
    };
    let mut query = json!({ "type": "SIText", "under": under });
    if let (Some(name), Some(query)) = (name, query.as_object_mut()) {
        query.insert("name".into(), json!(name));
    }
    let texts = find(query)?;
    Ok(elements
        .iter()
        .map(|element| {
            texts
                .iter()
                .filter(|text| element.contains(text))
                .filter(|text| !except.iter().any(|badge| text.under(badge)))
                .find_map(|text| text.text.clone().filter(|text| !text.trim().is_empty()))
        })
        .collect())
}

/// Labelled options: the elements with a label, beside their labels.
pub(crate) fn labelled(elements: Vec<Element>) -> Result<(Vec<Element>, Vec<String>), ToolError> {
    let labels = labels(&elements)?;
    Ok(elements
        .into_iter()
        .zip(labels)
        .filter_map(|(element, label)| label.map(|label| (element, label)))
        .unzip())
}

/// Poll until `panel` is no longer open.
pub(crate) fn wait_for_panel_closed(step: &str, panel: &str) -> Result<(), ToolError> {
    wait_for(step, &format!("the {panel} screen closing"), || {
        Ok((!open_panels()?.iter().any(|open| open == panel)).then_some(()))
    })
}

/// A label without its rich-text tags.
/// The game's labels carry TextMeshPro rich text (`<link="0"><style="Norml">Houston</style>`).
pub(crate) fn strip_markup(text: &str) -> String {
    let mut plain = String::new();
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => plain.push(c),
            _ => {}
        }
    }
    plain.trim().to_string()
}
