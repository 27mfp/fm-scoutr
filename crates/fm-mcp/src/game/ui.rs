//! The shared moves of the Rust-composed game flows (ADR 0011): find elements, press them, wait
//! for a screen, and say when a step did not land.
//!
//! Every flow module (manager profiles, inbox and induction, match day) builds on these over the
//! UI bridge primitives; none of them sends a pointer event.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::game::{bridge, labels};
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

/// How many reads a write gets to show in the game before it counts as not confirmed (about
/// three seconds).
pub(crate) const READ_BACK_TRIES: u32 = 8;

/// How many polls a dialog or card gets to close after its confirm press (about four seconds).
pub(crate) const MODAL_TRIES: u32 = 10;

/// How many polls a dropdown or submenu gets to open after its press (about two seconds).
pub(crate) const MENU_TRIES: u32 = 5;

/// How many reads a stepper's value gets to change after a press. A value that stays put after
/// these is the end of its options; one read alone took a slow frame for the end.
pub(crate) const STEP_READS: u32 = 4;

/// How far one step of [`scan_list`] scrolls a virtualised list, in the scroll view's units.
pub(crate) const LIST_STEP: f64 = 250.0;

/// How many views [`scan_list`] reads before giving up on a list.
pub(crate) const LIST_VIEWS: u32 = 20;

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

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
    /// The element's USS classes: where the game keeps a state its template names do not show,
    /// such as which segment of a segmented button is chosen.
    pub(crate) classes: Vec<String>,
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
            ancestors: strings(&value["ancestors"]),
            classes: strings(&value["classes"]),
        }
    }

    /// Whether this is the chosen segment of a segmented button row. The template's name says
    /// "active" for one segment whichever is chosen; the class the style setter adds does not.
    pub(crate) fn is_active_segment(&self) -> bool {
        self.classes
            .iter()
            .any(|class| class.starts_with("buttons-segmented-button-row-active"))
    }

    pub(crate) fn under(&self, anchor: &str) -> bool {
        self.ancestors.iter().any(|name| name == anchor)
    }

    pub(crate) fn contains(&self, other: &Element) -> bool {
        other.path.starts_with(&format!("{}/", self.path))
    }
}

/// The number of leading path segments two paths share.
pub(crate) fn shared_segments(a: &str, b: &str) -> usize {
    a.split('/')
        .zip(b.split('/'))
        .take_while(|(x, y)| x == y)
        .count()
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

/// Whether `panel` is among the panels the game reports open.
pub(crate) fn panel_open(panel: &str) -> Result<bool, ToolError> {
    Ok(open_panels()?.iter().any(|open| open == panel))
}

/// An element's text without its rich-text tags, or `None` when that leaves nothing.
pub(crate) fn plain(element: &Element) -> Option<String> {
    let text = strip_markup(element.text.as_deref()?);
    (!text.is_empty()).then_some(text)
}

/// Whether `label` reads as one of `candidates` in the client's language, ignoring case and
/// surrounding space ([`labels::is_label`]).
pub(crate) fn matches_any(label: &str, candidates: &[&str]) -> bool {
    labels::is_label(label, candidates)
}

/// Read with `read` until `done` holds, pausing before each of up to `tries` reads. Returns
/// whether it held and the last read, so a caller can report what the game showed instead.
pub(crate) fn read_until<T: Default>(
    tries: u32,
    mut read: impl FnMut() -> Result<T, ToolError>,
    done: impl Fn(&T) -> bool,
) -> Result<(bool, T), ToolError> {
    let mut last = T::default();
    for _ in 0..tries {
        pause();
        last = read()?;
        if done(&last) {
            return Ok((true, last));
        }
    }
    Ok((false, last))
}

/// The screen's secondary navigation bar entry labelled one of `labels`, when the bar shows it.
/// The bar shows as many entries as the window fits and folds the rest under "Mais"
/// (`MoreText`): at 1896x1030 the recruitment bar shows "Listas Preferenciais" and
/// "Recrutamento de Equipa Técnica" itself and keeps "Mais" hidden.
pub(crate) fn nav_entry(wanted: &[&str]) -> Result<Option<Element>, ToolError> {
    let localized = labels::localized(wanted);
    for label in &localized {
        if let Some(entry) = shown(json!({ "text": label, "limit": 20 }))?
            .into_iter()
            .find(|el| {
                el.under("ButtonOrDropdownSwitch")
                    && plain(el).is_some_and(|text| localized.contains(&labels::norm(&text)))
            })
        {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

/// The shown elements matching `query` whose text reads as one of `wanted` in the client's
/// language. `query` is a `ui_find` query without `text`; one `ui_find` runs per localized label,
/// since the bridge filters text by substring and knows no language.
pub(crate) fn shown_labelled(query: Value, wanted: &[&str]) -> Result<Vec<Element>, ToolError> {
    let localized = labels::localized(wanted);
    let mut out: Vec<Element> = Vec::new();
    for label in &localized {
        let mut query = query.clone();
        query["text"] = json!(label);
        for element in shown(query)? {
            if plain(&element).is_some_and(|text| localized.contains(&labels::norm(&text)))
                && !out.iter().any(|seen| seen.path == element.path)
            {
                out.push(element);
            }
        }
    }
    Ok(out)
}

/// The bar's "Mais" button, when the window is too narrow for every entry.
pub(crate) fn more_tab() -> Result<Option<Element>, ToolError> {
    Ok(shown(json!({ "name": "MoreText", "limit": 5 }))?
        .into_iter()
        .next())
}

/// Read with `read` until two reads in a row agree, up to `tries` reads, and return the last.
/// For a screen that binds in stages: an element path read before it settles stops resolving.
pub(crate) fn settled<T: PartialEq>(
    tries: u32,
    mut read: impl FnMut() -> Result<T, ToolError>,
) -> Result<T, ToolError> {
    let mut last = read()?;
    for _ in 1..tries {
        pause();
        let now = read()?;
        if now == last {
            return Ok(now);
        }
        last = now;
    }
    Ok(last)
}

/// Walk the virtualised list behind `scroll` from the top, `step` at a time for at most `views`
/// views. At each offset, once the rows have had a pause to bind, `visit` reads them; the walk
/// stops at the first `Some` and leaves the list at that offset, so the paths `visit` found stay
/// good for a press. A list's row paths are valid only at the offset they were read at.
pub(crate) fn scan_list<T>(
    scroll: &str,
    step: f64,
    views: u32,
    mut visit: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<Option<T>, ToolError> {
    let max = bridge::ui_set_value(scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut offset = 0.0;
    for _ in 0..views {
        pause();
        if let Some(found) = visit()? {
            return Ok(Some(found));
        }
        if offset >= max {
            break;
        }
        offset = (offset + step).min(max);
        bridge::ui_set_value(scroll, json!(offset))?;
    }
    Ok(None)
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

/// Look up the live display label of a valid `FMSubtabActionEntry` in the current screen's
/// secondary tab dropdowns by its internal `action` id (for example
/// `"PersonMutualTerminationContract"`, `"PersonApproachToSign"`,
/// `"PersonReleaseClubFreeTransfer"`, `"PersonOfferContract"`) via `ui_bindings(subtabs: true)`
/// (#93, ADR 0012). Returns `Ok(None)` on an older bridge that predates `ui_bindings` or when the
/// action is not valid for the current screen, so callers fall back cleanly.
pub(crate) fn subtab_action_item(action_id: &str) -> Result<Option<Value>, ToolError> {
    let Some(reply) = bridge::ui_bindings(&[], true)? else {
        return Ok(None);
    };
    Ok(subtab_action_item_from(&reply, action_id).cloned())
}

pub(crate) fn subtab_action_label(action_id: &str) -> Result<Option<String>, ToolError> {
    let Some(reply) = bridge::ui_bindings(&[], true)? else {
        return Ok(None);
    };
    Ok(subtab_action_label_from(&reply, action_id))
}

/// Pure helper extracting the first item of a valid `action_id` entry from a
/// `ui_bindings(subtabs: true)` reply.
pub(crate) fn subtab_action_item_from<'a>(reply: &'a Value, action_id: &str) -> Option<&'a Value> {
    reply
        .get("subtabs")?
        .as_array()?
        .iter()
        .find(|entry| {
            entry.get("is_valid").and_then(Value::as_bool) == Some(true)
                && entry
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.eq_ignore_ascii_case(action_id))
        })
        .and_then(|entry| entry.get("items")?.as_array()?.first())
}

/// Pure helper extracting the display text for `action_id` from a `ui_bindings(subtabs: true)`
/// reply.
pub(crate) fn subtab_action_label_from(reply: &Value, action_id: &str) -> Option<String> {
    subtab_action_item_from(reply, action_id)?
        .get("Text")?
        .as_str()
        .map(strip_markup)
        .filter(|s| !s.is_empty())
}

/// Look up the live display label (`ActionTitle`) of a `NewsResponseOptionalButtons` SpeakTo
/// action button by its bound `ActionResponseValue` FourCC (for example `1852272752` / `"ngpp"`
/// for Offer Player, `1849970502` / `"nDOF"` for Director of Football Suggestion) via
/// `ui_bindings` (#96, ADR 0012). Returns `Ok(None)` on an older bridge or when no active button
/// carries that response value, so callers fall back cleanly.
pub(crate) fn speak_to_action_label(response_value: i64) -> Result<Option<String>, ToolError> {
    let Some(reply) = bridge::ui_bound_records(
        Some("NewsResponseOptionalButtons"),
        &["ActionTitle", "ActionResponseValue"],
    )?
    else {
        return Ok(None);
    };
    Ok(speak_to_action_label_from(&reply, response_value))
}

/// Pure helper extracting the `ActionTitle` for `response_value` from a `ui_bindings` records
/// reply.
pub(crate) fn speak_to_action_label_from(reply: &Value, response_value: i64) -> Option<String> {
    reply.get("records")?.as_array()?.iter().find_map(|entry| {
        let rec = entry.get("record")?;
        let val = rec.get("ActionResponseValue").and_then(Value::as_i64)?;
        if val != response_value {
            return None;
        }
        let title = rec.get("ActionTitle").and_then(Value::as_str)?;
        let clean = strip_markup(title);
        (!clean.is_empty()).then_some(clean)
    })
}

/// Maximum number of paths accepted per `ui_bindings` request (`UiBindings.MaxPaths`).
const UI_BINDINGS_MAX_PATHS: usize = 64;

/// Pure helper filtering `buttons` to those whose corresponding `items` entry in `bindings_reply`
/// (matching `item["path"] == button.path`) has an `events` object with
/// `ev["event_name"].as_str() == Some(event_name)`.
pub(crate) fn filter_buttons_by_event(
    buttons: &[Element],
    bindings_reply: &Value,
    event_name: &str,
) -> Vec<Element> {
    let Some(items) = bindings_reply.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    buttons
        .iter()
        .filter(|button| {
            items.iter().any(|item| {
                item.get("path").and_then(Value::as_str) == Some(button.path.as_str())
                    && item
                        .get("events")
                        .and_then(Value::as_array)
                        .is_some_and(|events| {
                            events.iter().any(|ev| {
                                ev.get("event_name").and_then(Value::as_str) == Some(event_name)
                            })
                        })
            })
        })
        .cloned()
        .collect()
}

/// Find shown `SIButton`s under `under` (limit 120) whose bound `SIButton.Events` carry
/// `event_name` (such as an `EventToPluginContext` enum name). Chunks paths into batches of at
/// most 64 (`UiBindings.MaxPaths`). Returns `Ok(None)` if the bridge predates `ui_bindings`.
#[allow(dead_code)]
pub(crate) fn buttons_by_event(
    under: &str,
    event_name: &str,
) -> Result<Option<Vec<Element>>, ToolError> {
    let buttons = shown(json!({ "type": "SIButton", "under": under, "limit": 120 }))?;
    let mut matched = Vec::new();
    for chunk in buttons.chunks(UI_BINDINGS_MAX_PATHS) {
        let paths: Vec<String> = chunk.iter().map(|button| button.path.clone()).collect();
        let Some(reply) = bridge::ui_bindings(&paths, false)? else {
            return Ok(None);
        };
        matched.extend(filter_buttons_by_event(chunk, &reply, event_name));
    }
    Ok(Some(matched))
}

/// Pause, then check, up to `tries` times until `check` yields a value. `None` when it never
/// did: for something optional, or a caller that retries or reports the miss itself.
pub(crate) fn poll_for<T>(
    tries: u32,
    mut check: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<Option<T>, ToolError> {
    for _ in 0..tries {
        pause();
        if let Some(found) = check()? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Poll until `check` yields a value, pausing between tries.
pub(crate) fn wait_for<T>(
    step: &str,
    what: &str,
    check: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<T, ToolError> {
    wait_tries(step, what, WAIT_TRIES, check)
}

/// The bridge refused a path that stopped resolving: the element it named was torn down or
/// rebound since it was found ("path … no longer resolves at step N; call ui_find again").
pub(crate) fn is_stale_path(error: &ToolError) -> bool {
    error.code == Code::BackendError && error.message.contains("no longer resolves")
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
        let Some(dialog) = shown(json!({ "name": TUTORIAL }))?.into_iter().next() else {
            return Ok(());
        };
        let buttons = shown(json!({ "type": "SIButton", "under": dialog.path }))?;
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

/// Pause, then check, up to `tries` times for `panel` to close. True when it did; the caller
/// decides whether a panel that stayed open is an error.
pub(crate) fn panel_closes(panel: &str, tries: u32) -> Result<bool, ToolError> {
    for _ in 0..tries {
        pause();
        if !panel_open(panel)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Check, then pause, up to `tries` times for `panel` to open. True when it did.
pub(crate) fn panel_opens(panel: &str, tries: u32) -> Result<bool, ToolError> {
    for _ in 0..tries {
        if panel_open(panel)? {
            return Ok(true);
        }
        pause();
    }
    Ok(false)
}

/// Poll until `panel` is no longer open.
pub(crate) fn wait_for_panel_closed(step: &str, panel: &str) -> Result<(), ToolError> {
    wait_for(step, &format!("the {panel} screen closing"), || {
        Ok((!panel_open(panel)?).then_some(()))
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    /// A list whose scroll view reports `max`, recording every offset it is set to.
    fn list_server(max: f64, offsets: Arc<Mutex<Vec<f64>>>) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "ui_set_value" => {
                    let offset = request["value"].as_f64().unwrap();
                    offsets.lock().unwrap().push(offset);
                    json!({"value": offset, "max": max})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    /// A screen whose only elements are `elements`, answering `ui_find` by the bridge's own
    /// case-insensitive text filter.
    fn screen_server(elements: Vec<Value>) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            assert_eq!(request["op"], "ui_find", "only reads run");
            let text = request["text"].as_str().unwrap_or("").to_lowercase();
            let matches: Vec<&Value> = elements
                .iter()
                .filter(|el| el["text"].as_str().unwrap().to_lowercase().contains(&text))
                .collect();
            json!({"id": id_of(line), "ok": true, "result": {"matches": matches}}).to_string()
        })
    }

    fn tab(path: &str, text: &str) -> Value {
        json!({"path": path, "text": text, "shown": true, "ancestors": ["ButtonOrDropdownSwitch"]})
    }

    #[test]
    fn a_tab_is_found_in_a_client_language_the_flow_was_not_written_in() {
        // The client runs in German: neither the Portuguese nor the English word is on screen.
        labels::testing::translate("calendário", "Kalender");
        labels::testing::translate("visão geral", "Übersicht");
        let server = screen_server(vec![tab("0/1", "Übersicht"), tab("0/2", "Kalender")]);
        let _env = BridgeEnv::set(server.addr());
        let entry = nav_entry(&["Calendário", "Calendar"])
            .unwrap()
            .expect("the tab is found");
        assert_eq!(entry.path, "0/2");
        assert!(nav_entry(&["Mensagens", "Inbox"]).unwrap().is_none());
    }

    #[test]
    fn shown_labelled_matches_whole_labels_in_the_clients_language() {
        labels::testing::translate("calendário", "Kalender");
        let server = screen_server(vec![tab("0/1", "Kalenderwoche"), tab("0/2", " kalender ")]);
        let _env = BridgeEnv::set(server.addr());
        let found = shown_labelled(json!({"limit": 20}), &["Calendário"]).unwrap();
        assert_eq!(
            found.iter().map(|el| el.path.as_str()).collect::<Vec<_>>(),
            ["0/2"]
        );
    }

    #[test]
    fn scan_list_walks_to_the_end_and_stops_there() {
        let offsets = Arc::new(Mutex::new(Vec::new()));
        let server = list_server(600.0, offsets.clone());
        let _env = BridgeEnv::set(server.addr());
        let mut views = 0;
        let found: Option<()> = scan_list("list", 250.0, 20, || {
            views += 1;
            Ok(None)
        })
        .unwrap();
        assert_eq!(found, None);
        // From the top, two full steps, then clamped to max; the view at max is read too.
        assert_eq!(*offsets.lock().unwrap(), vec![0.0, 250.0, 500.0, 600.0]);
        assert_eq!(views, 4);
    }

    #[test]
    fn scan_list_stops_at_the_first_find_and_leaves_the_list_there() {
        let offsets = Arc::new(Mutex::new(Vec::new()));
        let server = list_server(10_000.0, offsets.clone());
        let _env = BridgeEnv::set(server.addr());
        let mut views = 0;
        let found = scan_list("list", 250.0, 20, || {
            views += 1;
            Ok((views == 2).then_some("row"))
        })
        .unwrap();
        assert_eq!(found, Some("row"));
        assert_eq!(*offsets.lock().unwrap(), vec![0.0, 250.0]);
    }

    #[test]
    fn scan_list_gives_up_after_its_views() {
        let offsets = Arc::new(Mutex::new(Vec::new()));
        let server = list_server(10_000.0, offsets.clone());
        let _env = BridgeEnv::set(server.addr());
        let found: Option<()> = scan_list("list", 250.0, 3, || Ok(None)).unwrap();
        assert_eq!(found, None);
        assert_eq!(*offsets.lock().unwrap(), vec![0.0, 250.0, 500.0, 750.0]);
    }

    /// `game_state` reports `panel` open for the first `open_for` reads, then closed.
    fn panel_server(panel: &'static str, open_for: usize) -> ScriptedServer {
        let mut reads = 0;
        ScriptedServer::start(move |line| {
            reads += 1;
            let panels = if reads <= open_for {
                vec![panel]
            } else {
                vec![]
            };
            json!({"id": id_of(line), "ok": true, "result": {"open_panels": panels}}).to_string()
        })
    }

    #[test]
    fn panel_closes_reports_whether_the_panel_went() {
        let server = panel_server("Card", 2);
        let _env = BridgeEnv::set(server.addr());
        assert!(panel_closes("Card", 5).unwrap());
        drop(_env);
        let server = panel_server("Card", 10);
        let _env = BridgeEnv::set(server.addr());
        assert!(!panel_closes("Card", 3).unwrap());
    }

    #[test]
    fn panel_opens_checks_before_it_pauses() {
        let server = panel_server("Card", 1);
        let _env = BridgeEnv::set(server.addr());
        assert!(panel_opens("Card", 1).unwrap());
        assert!(!panel_opens("Card", 2).unwrap());
    }

    #[test]
    fn read_until_returns_the_last_read_when_it_never_holds() {
        let mut n = 0;
        let (held, last) = read_until(
            3,
            || {
                n += 1;
                Ok(n)
            },
            |value| *value == 10,
        )
        .unwrap();
        assert!(!held);
        assert_eq!(last, 3);
        let (held, last) = read_until(5, || Ok(7), |value| *value == 7).unwrap();
        assert!(held);
        assert_eq!(last, 7);
    }

    #[test]
    fn subtab_action_label_reads_valid_entry_in_any_language() {
        let reply = json!({
            "subtabs": [
                {
                    "parent": "Contract",
                    "action": "PersonMutualTerminationContract",
                    "is_valid": false,
                    "items": [{"Text": "Should Be Ignored"}]
                },
                {
                    "parent": "Contract",
                    "action": "PersonMutualTerminationContract",
                    "is_valid": true,
                    "items": [{"Text": "Einvernehmliche Vertragsauflösung"}]
                },
                {
                    "parent": "Contract",
                    "action": "PersonApproachToSign",
                    "is_valid": true,
                    "items": [{"Text": "Vertragsangebot unterbreiten"}]
                }
            ]
        });
        assert_eq!(
            subtab_action_label_from(&reply, "PersonMutualTerminationContract").as_deref(),
            Some("Einvernehmliche Vertragsauflösung")
        );
        assert_eq!(
            subtab_action_label_from(&reply, "PersonApproachToSign").as_deref(),
            Some("Vertragsangebot unterbreiten")
        );
        assert_eq!(subtab_action_label_from(&reply, "UnknownAction"), None);
    }

    #[test]
    fn speak_to_action_label_matches_bound_response_value() {
        let reply = json!({
            "records": [
                {
                    "path": "x.NewsResponseOptionalButtons1.items0.0.Action",
                    "record": {
                        "ActionTitle": "Spieler anbieten",
                        "ActionResponseValue": 1_852_272_752_i64
                    }
                },
                {
                    "path": "x.NewsResponseOptionalButtons1.items0.1.Action",
                    "record": {
                        "ActionTitle": "Vorschlag von Mário Branco nutzen",
                        "ActionResponseValue": 1_849_970_502_i64
                    }
                },
                {
                    "path": "x.NewsResponseOptionalButtons1.items0.2.Action",
                    "record": {
                        "ActionTitle": "Angebot verhandeln",
                        "ActionResponseValue": 1_852_272_231_i64
                    }
                }
            ]
        });
        assert_eq!(
            speak_to_action_label_from(&reply, 1_852_272_752).as_deref(),
            Some("Spieler anbieten")
        );
        assert_eq!(
            speak_to_action_label_from(&reply, 1_849_970_502).as_deref(),
            Some("Vorschlag von Mário Branco nutzen")
        );
        assert_eq!(
            speak_to_action_label_from(&reply, 1_852_272_231).as_deref(),
            Some("Angebot verhandeln")
        );
        assert_eq!(speak_to_action_label_from(&reply, 999), None);
    }

    #[test]
    fn ui_bindings_falls_back_cleanly_on_older_bridge() {
        let server = ScriptedServer::start(|line| {
            let request: Value = serde_json::from_str(line).unwrap();
            match request["op"].as_str().unwrap() {
                "ui_find" => json!({
                    "id": id_of(line),
                    "ok": true,
                    "result": {
                        "matches": [
                            {"path": "0/1/btn", "shown": true, "enabled": true}
                        ]
                    }
                })
                .to_string(),
                _ => json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "NotSupportedException: unknown op 'ui_bindings'"
                })
                .to_string(),
            }
        });
        let _env = BridgeEnv::set(server.addr());
        assert_eq!(
            subtab_action_label("PersonMutualTerminationContract").unwrap(),
            None
        );
        assert_eq!(speak_to_action_label(1_852_272_752).unwrap(), None);
        assert_eq!(buttons_by_event("0/1", "SomePluginEvent").unwrap(), None);
    }

    #[test]
    fn filter_buttons_by_event_matches_and_ignores_non_matching_or_missing() {
        let buttons = vec![
            Element::parse(&json!({"path": "0/btn-match", "shown": true})),
            Element::parse(&json!({"path": "0/btn-other", "shown": true})),
            Element::parse(&json!({"path": "0/btn-no-events", "shown": true})),
            Element::parse(&json!({"path": "0/btn-unlisted", "shown": true})),
        ];
        let reply = json!({
            "items": [
                {
                    "path": "0/btn-match",
                    "events": [
                        {"type": "GenericActionEventContext", "event_name": "OtherEvent"},
                        {"type": "EventToPluginContext", "event_id": 42, "event_name": "TargetEvent"}
                    ]
                },
                {
                    "path": "0/btn-other",
                    "events": [
                        {"type": "EventToPluginContext", "event_id": 7, "event_name": "WrongEvent"}
                    ]
                },
                {
                    "path": "0/btn-no-events",
                    "bindings": []
                }
            ]
        });
        let matched = filter_buttons_by_event(&buttons, &reply, "TargetEvent");
        assert_eq!(
            matched.iter().map(|b| b.path.as_str()).collect::<Vec<_>>(),
            vec!["0/btn-match"]
        );
        assert!(filter_buttons_by_event(&buttons, &reply, "MissingEvent").is_empty());
        assert!(filter_buttons_by_event(&buttons, &json!({}), "TargetEvent").is_empty());
    }

    #[test]
    fn buttons_by_event_chunks_batches_at_64_and_collects_matches() {
        let batch_sizes = Arc::new(Mutex::new(Vec::new()));
        let recorded = batch_sizes.clone();
        let all_buttons: Vec<Value> = (0..70)
            .map(|i| json!({"path": format!("0/root/{i}"), "shown": true}))
            .collect();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            match request["op"].as_str().unwrap() {
                "ui_find" => {
                    assert_eq!(request["type"], "SIButton");
                    assert_eq!(request["under"], "0/root");
                    assert_eq!(request["limit"], 120);
                    json!({"id": id_of(line), "ok": true, "result": {"matches": all_buttons}})
                        .to_string()
                }
                "ui_bindings" => {
                    let paths = request["paths"].as_array().unwrap();
                    recorded.lock().unwrap().push(paths.len());
                    let items: Vec<Value> = paths
                        .iter()
                        .map(|p| {
                            let path = p.as_str().unwrap();
                            let event_name = if path == "0/root/2" || path == "0/root/68" {
                                "ConfirmAction"
                            } else {
                                "OtherAction"
                            };
                            json!({
                                "path": path,
                                "events": [{"type": "EventToPluginContext", "event_name": event_name}]
                            })
                        })
                        .collect();
                    json!({"id": id_of(line), "ok": true, "result": {"items": items}}).to_string()
                }
                op => panic!("unexpected op {op}"),
            }
        });
        let _env = BridgeEnv::set(server.addr());
        let matched = buttons_by_event("0/root", "ConfirmAction")
            .unwrap()
            .expect("bridge supports ui_bindings");
        assert_eq!(*batch_sizes.lock().unwrap(), vec![64, 6]);
        assert_eq!(
            matched.iter().map(|b| b.path.as_str()).collect::<Vec<_>>(),
            vec!["0/root/2", "0/root/68"]
        );
    }
}

/// A fake `ui_find` for tests that script a small screen: elements as the bridge reports them,
/// filtered by `name`, `type`, `under` and `limit`.
#[cfg(test)]
pub(crate) mod fake {
    use serde_json::{Value, json};

    /// One shown, enabled element. `ancestors` run nearest first, as `ui_find` reports them.
    pub(crate) fn element(
        path: &str,
        name: Option<&str>,
        kind: &str,
        text: Option<&str>,
        ancestors: &[&str],
    ) -> Value {
        json!({
            "path": path,
            "name": name,
            "type": kind,
            "text": text,
            "shown": true,
            "enabled": true,
            "children": 0,
            "ancestors": ancestors,
            "classes": [],
        })
    }

    /// The reply to a `ui_find` request over `elements`.
    pub(crate) fn find(elements: &[Value], request: &Value) -> Value {
        let limit = request["limit"].as_u64().unwrap_or(50) as usize;
        let matches: Vec<&Value> = elements
            .iter()
            .filter(|el| request["name"].is_null() || el["name"] == request["name"])
            .filter(|el| request["type"].is_null() || el["type"] == request["type"])
            .filter(|el| {
                // The plugin visits `under` itself first (depth 0), then its descendants.
                request["under"].as_str().is_none_or(|under| {
                    el["path"]
                        .as_str()
                        .is_some_and(|p| p == under || p.starts_with(&format!("{under}/")))
                })
            })
            .take(limit)
            .collect();
        json!({ "matches": matches, "complete": true })
    }
}
