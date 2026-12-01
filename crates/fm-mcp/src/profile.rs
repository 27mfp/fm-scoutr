//! Manager profiles and new careers, composed in Rust over the UI bridge primitives (ADR 0011).
//!
//! The plugin only finds elements, presses a game control and sets a field (`ui_find`,
//! `ui_press`, `ui_set_value`); every decision lives here: which screen comes next, which element
//! name anchors each control, what to choose when the caller leaves a choice open, and when a step
//! counts as done. A step is done only when a read shows it: a pressed button is never reported
//! as a finished screen.
//!
//! The anchors are element names and screen (panel) names, never on-screen text, so the flow does
//! not depend on the game's language. The choices themselves are the labels the game shows, in its
//! language, because that is all a caller can see. The flow and its anchors are recorded in
//! `docs/game/README.md` ("New manager profile and career").

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::bridge;
use crate::reply::{Backend, Code, ToolError, ToolResult};

/// How long the UI gets to settle after a press, and between polls.
#[cfg(not(test))]
const SETTLE: Duration = Duration::from_millis(400);
#[cfg(test)]
const SETTLE: Duration = Duration::from_millis(1);
/// How long the appearance screen gets to load its 3D avatar, before a preset is pressed and
/// again before the choice is confirmed. Confirming while the avatar was still loading crashed
/// the game natively (2026-11-30); the screen reports no load state to wait on instead.
#[cfg(not(test))]
const AVATAR_SETTLE: Duration = Duration::from_secs(3);
#[cfg(test)]
const AVATAR_SETTLE: Duration = Duration::from_millis(1);
/// How many polls a screen change gets before it counts as not happening (about 16 seconds).
const WAIT_TRIES: u32 = 40;
/// How many polls loading the game database gets (a few minutes).
const DATABASE_TRIES: u32 = 600;

/// Screens, as `game_state` lists them in `open_panels`.
const PROFILES: &str = "GameCreationManagerSelectionScreen";
const APPEARANCE: &str = "ManagerCreationScreen";
const BIOGRAPHY: &str = "ManagerPersonaDetailsScreenContainer";
const HISTORY: &str = "ManagerPersonaBackgroundScreenContainer";
const STYLE: &str = "ManagerPersonaManagementStyleScreenContainer";
const SUMMARY: &str = "ManagerPersonaSummaryScreen";
const START_JOURNEY: &str = "GameCreationStartJourneyScreen";
/// "Escolher equipa": where a new career picks its club. The flow stops here.
pub const TEAM_CHOICE: &str = "GameCreationQuickStart";
const TUTORIAL: &str = "TutorialDialog";
/// "Configuração do Jogo": the database is loaded and the chosen club is named.
const GAME_SETUP: &str = "GameCreationGameSummaryScreen";
/// The world being created after "Iniciar Jogo", and later its "Iniciar Carreira" button.
pub const WORLD_CREATION: &str = "GameCreationLoadingScreen";

/// Element names that anchor the controls.
const PROFILES_BUTTON_ANCESTOR: &str = "manager-button-container";
const NEW_PROFILE_BUTTON: &str = "AddNewManagerButtonNewGame";
const PRESET_ANCESTOR: &str = "buttons-task-selection_picture-default";
const CONFIRM_APPEARANCE: &str = "buttons-button-primary-default";
const NEXT_BUTTON: &str = "button-primary-trailing-icon-label";
const WIZARD_NEXT_ANCESTOR: &str = "EnabledNextButton";
const START_CAREER_ANCESTOR: &str = "newGameSelection";
const QUICK_START_TILE: &str = "QuickStartTilePanel";
const TILE_CONTENT: &str = "main-container";
const SELECTION_COUNT: &str = "SelectionText";
const FIRST_NAME: &str = "first-name";
const LAST_NAME: &str = "last-name";
const PRONOUNS: &str = "pronouns";
const NATIONALITY: &str = "nationality-dropdown";
const LANGUAGE: &str = "language-dropdown";
const BIRTHPLACE: &str = "db-city-set";
const CHECKBOX: &str = "CheckboxDefault";
const PROFILE_FIRST_NAME: &str = "firstname";
const CHILD_DROPDOWN: &str = "ChildDropdown";
const DATE_WIDGET: &str = "DateSelectorWidget";
const DATE_BAR: &str = "MonthandYearBar";
const MONTH_DROPDOWN: &str = "monthDropdown";
const DAY_CELL: &str = "DayCell";
const DATE_CONFIRM: &str = "confirmButton";
const DATE_TEXT: &str = "dateSelectedText";
const FAVOURITE_CLUB: &str = "favourite-club-dropdown";
/// The favourite club list opens with "none selected" and "recent teams" before the continents.
const FAVOURITE_LEADING_ROWS: usize = 2;
const ROLE_OPTIONS: &str = "RoleOptionsContainer";
const RECOGNITION_DROPDOWN: &str = "ReputationRankDropdown";
const CLUB_GRID: &str = "GridSelector";
const CLUB_FILTERS: &str = "ClubSectionLHS";
const LEAGUE_LIST: &str = "LeagueSelectionScroll";
const LEAGUE_HEADER: &str = "TopBlock";
const LEAGUE_HEADER_NAME: &str = "Description";
const CLUB_NAME: &str = "ClubName";
const GAME_START_BUTTON: &str = "GameStart";
const SETUP_CLUB_ANCESTOR: &str = "ClubInfo";
const SETUP_NEXT_ANCESTOR: &str = "NavButtons";
const START_GAME_ANCESTOR: &str = "RightSideButtons";
const BEGIN_CAREER_BUTTON: &str = "continue-button";

/// How far one scroll step moves a dropdown list: less than the rows a virtualised list keeps
/// bound (about 32 of about 30 px), so consecutive steps overlap and no row is skipped.
const SCROLL_STEP: f64 = 600.0;

/// The UI bridge's own cap on `ui_find` matches.
const FIND_LIMIT: i64 = 200;

/// One element as `ui_find` reports it.
#[derive(Clone, Debug, PartialEq)]
struct Element {
    path: String,
    name: Option<String>,
    text: Option<String>,
    value: Option<String>,
    enabled: bool,
    shown: bool,
    ancestors: Vec<String>,
}

impl Element {
    fn parse(value: &Value) -> Self {
        let text = |key: &str| value[key].as_str().map(str::to_string);
        Self {
            path: text("path").unwrap_or_default(),
            name: text("name"),
            text: text("text"),
            value: text("value"),
            enabled: value["enabled"].as_bool().unwrap_or(true),
            shown: value["shown"].as_bool().unwrap_or(false),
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

    fn under(&self, anchor: &str) -> bool {
        self.ancestors.iter().any(|name| name == anchor)
    }

    fn contains(&self, other: &Element) -> bool {
        other.path.starts_with(&format!("{}/", self.path))
    }
}

/// A small deterministic generator (xorshift64*), so a run can be replayed from its seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn from_clock() -> (Self, u64) {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(1);
        (Self::new(seed), seed)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..bound`; `bound` must not be zero.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    /// `count` distinct indexes in `0..bound`, in the order drawn.
    pub fn sample(&mut self, bound: usize, count: usize) -> Vec<usize> {
        let mut pool: Vec<usize> = (0..bound).collect();
        let mut drawn = Vec::new();
        while drawn.len() < count && !pool.is_empty() {
            drawn.push(pool.swap_remove(self.below(pool.len())));
        }
        drawn
    }
}

/// The `N/M` in a selection counter ("2/3 seleccionados"), whatever the language around it.
pub fn parse_count(text: &str) -> Option<(u32, u32)> {
    let (before, after) = text.split_once('/')?;
    let done: String = before
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let total: String = after.chars().take_while(char::is_ascii_digit).collect();
    Some((done.parse().ok()?, total.parse().ok()?))
}

/// Where a label sits among `options`: equal ignoring case, or `None`.
pub fn position(options: &[String], want: &str) -> Option<usize> {
    let want = want.trim().to_lowercase();
    options
        .iter()
        .position(|option| option.trim().to_lowercase() == want)
}

/// The group a city falls under in the birthplace list: its first letter, upper-cased (the game
/// groups accented initials apart, so "Á" is its own group).
pub fn initial(city: &str) -> Option<String> {
    city.trim()
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(parent, _)| parent)
}

/// The longest path both share, segment by segment.
fn common_prefix<'a>(paths: impl Iterator<Item = &'a str>) -> String {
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

fn pause() {
    std::thread::sleep(SETTLE);
}

/// A step that did not land: the read after it did not show what the press should have done.
fn not_confirmed(step: &str, message: impl Into<String>) -> ToolError {
    ToolError::new(
        Code::NotConfirmed,
        Backend::GameBridge,
        message,
        "Call game_state and game_ui_find to see the screen, then finish the step with game_ui_press or retry from the profiles screen.",
    )
    .with_details(json!({ "step": step }))
}

fn invalid_choice(step: &str, want: &str, options: &[String]) -> ToolError {
    ToolError::invalid(
        format!("{step}: {want:?} is not one of the options the game shows"),
        "Pass one of the listed options exactly as the game shows it, or leave the argument out for a random one.",
    )
    .with_details(json!({ "step": step, "options": options }))
}

fn find(query: Value) -> Result<Vec<Element>, ToolError> {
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

fn shown(query: Value) -> Result<Vec<Element>, ToolError> {
    Ok(find(query)?
        .into_iter()
        .filter(|element| element.shown)
        .collect())
}

fn shown_under(anchor: &str, kind: &str) -> Result<Vec<Element>, ToolError> {
    Ok(shown(json!({ "type": kind }))?
        .into_iter()
        .filter(|element| element.under(anchor))
        .collect())
}

fn press(element: &Element) -> Result<Value, ToolError> {
    bridge::ui_press(&element.path, None, false)
}

fn open_panels() -> Result<Vec<String>, ToolError> {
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
fn wait_for<T>(
    step: &str,
    what: &str,
    check: impl FnMut() -> Result<Option<T>, ToolError>,
) -> Result<T, ToolError> {
    wait_tries(step, what, WAIT_TRIES, check)
}

fn wait_tries<T>(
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
fn wait_for_panel(step: &str, panel: &str) -> Result<(), ToolError> {
    wait_for_panel_tries(step, panel, WAIT_TRIES)
}

fn wait_for_panel_tries(step: &str, panel: &str, tries: u32) -> Result<(), ToolError> {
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
fn dismiss_tutorials() -> Result<(), ToolError> {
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

/// The selection counter of the page on screen, as `(done, total)`.
fn selection_count() -> Result<Option<(u32, u32)>, ToolError> {
    Ok(shown(json!({ "name": SELECTION_COUNT }))?
        .iter()
        .find_map(|counter| counter.text.as_deref().and_then(parse_count)))
}

fn require_complete(step: &str) -> Result<(), ToolError> {
    wait_for(
        step,
        "the page's selection counter reaching its total",
        || {
            Ok(match selection_count()? {
                Some((done, total)) if done >= total => Some(()),
                None => Some(()),
                _ => None,
            })
        },
    )
}

/// Press the wizard's "Próximo".
fn next(step: &str) -> Result<(), ToolError> {
    let buttons: Vec<Element> = shown(json!({ "name": NEXT_BUTTON }))?
        .into_iter()
        .filter(|button| button.enabled && !button.under(START_CAREER_ANCESTOR))
        .collect();
    let button = buttons
        .iter()
        .find(|button| button.under(WIZARD_NEXT_ANCESTOR))
        .or(buttons.first())
        .ok_or_else(|| {
            not_confirmed(
                step,
                format!(
                    "{step}: the page's next button is not enabled; a required choice is missing"
                ),
            )
        })?;
    press(button)?;
    pause();
    Ok(())
}

/// The label of each element: the first non-empty `SIText` below it, read in one `ui_find`.
fn labels(elements: &[Element]) -> Result<Vec<Option<String>>, ToolError> {
    if elements.is_empty() {
        return Ok(Vec::new());
    }
    let under = common_prefix(elements.iter().map(|element| element.path.as_str()));
    let under = if elements.len() == 1 {
        elements[0].path.clone()
    } else {
        under
    };
    let texts = find(json!({ "type": "SIText", "under": under }))?;
    Ok(elements
        .iter()
        .map(|element| {
            texts
                .iter()
                .filter(|text| element.contains(text))
                .find_map(|text| text.text.clone().filter(|text| !text.trim().is_empty()))
        })
        .collect())
}

/// Labelled options: the elements with a label, beside their labels.
fn labelled(elements: Vec<Element>) -> Result<(Vec<Element>, Vec<String>), ToolError> {
    let labels = labels(&elements)?;
    Ok(elements
        .into_iter()
        .zip(labels)
        .filter_map(|(element, label)| label.map(|label| (element, label)))
        .unzip())
}

/// The radio page on screen: choose `want` (or a random option), press it and wait
/// for the counter to complete. Returns the chosen label.
fn radio_page(step: &str, want: Option<&str>, rng: &mut Rng) -> Result<String, ToolError> {
    let (radios, options) = labelled(shown(json!({ "type": "SIRadioButton" }))?)?;
    if options.is_empty() {
        return Err(not_confirmed(step, format!("{step}: no options on screen")));
    }
    let index = match want {
        Some(want) => {
            position(&options, want).ok_or_else(|| invalid_choice(step, want, &options))?
        }
        None => rng.below(options.len()),
    };
    press(&radios[index])?;
    pause();
    require_complete(step)?;
    Ok(options[index].clone())
}

/// The checkbox page on screen: tick `wants` (or as many random options as the counter allows)
/// and confirm the counter shows them. Returns the ticked labels.
fn checkbox_page(
    step: &str,
    wants: Option<&[String]>,
    rng: &mut Rng,
) -> Result<Vec<String>, ToolError> {
    let (boxes, options) = labelled(shown(json!({ "name": CHECKBOX }))?)?;
    let total = selection_count()?.map_or(1, |(_, total)| total as usize);
    let chosen: Vec<usize> = match wants {
        Some(wants) => {
            if wants.len() > total {
                return Err(ToolError::invalid(
                    format!(
                        "{step}: {} choices given, the page takes at most {total}",
                        wants.len()
                    ),
                    "Pass fewer choices.",
                )
                .with_details(json!({ "step": step, "options": options })));
            }
            wants
                .iter()
                .map(|want| {
                    position(&options, want).ok_or_else(|| invalid_choice(step, want, &options))
                })
                .collect::<Result<_, _>>()?
        }
        None => rng.sample(options.len(), total.min(options.len())),
    };
    for &index in &chosen {
        press(&boxes[index])?;
        pause();
    }
    let expected = chosen.len() as u32;
    wait_for(step, "the counter showing every ticked option", || {
        Ok(selection_count()?
            .is_some_and(|(done, _)| done == expected)
            .then_some(()))
    })?;
    Ok(chosen
        .into_iter()
        .map(|index| options[index].clone())
        .collect())
}

/// The labels of the options on screen, to tell one page from the next on the same screen.
fn page_signature(kind: Value) -> Result<Vec<String>, ToolError> {
    Ok(labelled(shown(kind)?)?.1)
}

fn wait_for_new_page(step: &str, kind: Value, before: &[String]) -> Result<(), ToolError> {
    wait_for(step, "the next page appearing", || {
        let now = page_signature(kind.clone())?;
        Ok((!now.is_empty() && now != before).then_some(()))
    })
}

/// The dropdown lists open now, by the path of the element holding their rows.
fn open_lists() -> Result<BTreeSet<String>, ToolError> {
    Ok(shown(json!({ "type": "DropdownRow" }))?
        .iter()
        .map(|row| parent(&row.path).to_string())
        .collect())
}

/// Run `open`, then wait for a dropdown list that was not open before; returns its row holder.
fn open_list(
    step: &str,
    open: impl FnOnce() -> Result<Value, ToolError>,
) -> Result<String, ToolError> {
    let before = open_lists()?;
    open()?;
    pause();
    wait_for(step, "the dropdown list opening", || {
        Ok(open_lists()?
            .into_iter()
            .find(|list| !before.contains(list)))
    })
}

/// The rows of the list held at `list`, with their labels, as bound now.
fn list_rows(list: &str) -> Result<(Vec<Element>, Vec<String>), ToolError> {
    let rows: Vec<Element> = find(json!({ "type": "DropdownRow", "under": list }))?
        .into_iter()
        .filter(|row| parent(&row.path) == list)
        .collect();
    labelled(rows)
}

/// Find `want` in the list held at `list` (or a random row), scrolling the virtualised list so
/// every row is reachable. Returns the row and its label.
fn choose_row(
    step: &str,
    list: &str,
    want: Option<&str>,
    rng: &mut Rng,
) -> Result<(Element, String), ToolError> {
    let scroll = parent(list);
    let top = bridge::ui_set_value(scroll, json!(0))?;
    let max = top["max"].as_f64().unwrap_or(0.0).max(0.0);
    pause();
    match want {
        None => {
            let offset = (rng.below(max as usize + 1)) as f64;
            bridge::ui_set_value(scroll, json!(offset))?;
            pause();
            let (rows, labels) = list_rows(list)?;
            if rows.is_empty() {
                return Err(not_confirmed(step, format!("{step}: the list is empty")));
            }
            let index = rng.below(rows.len());
            Ok((rows[index].clone(), labels[index].clone()))
        }
        Some(want) => {
            let mut seen: Vec<String> = Vec::new();
            let mut offset = 0.0;
            loop {
                let (rows, labels) = list_rows(list)?;
                if let Some(index) = position(&labels, want) {
                    return Ok((rows[index].clone(), labels[index].clone()));
                }
                for label in labels {
                    if !seen.contains(&label) {
                        seen.push(label);
                    }
                }
                if offset >= max {
                    return Err(invalid_choice(step, want, &seen));
                }
                offset = (offset + SCROLL_STEP).min(max);
                bridge::ui_set_value(scroll, json!(offset))?;
                pause();
            }
        }
    }
}

/// Open the dropdown whose button sits under `anchor` and pick a leaf row, drilling through one
/// nested list per entry of `path` (each `None` a random row). Returns the labels picked.
fn dropdown(
    step: &str,
    anchor: &str,
    path: &[Option<&str>],
    rng: &mut Rng,
) -> Result<Vec<String>, ToolError> {
    let button = shown_under(anchor, "SIButton")?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, format!("{step}: the dropdown is not on screen")))?;
    let mut list = open_list(step, || press(&button))?;
    let mut picked = Vec::new();
    for (level, want) in path.iter().enumerate() {
        let (row, label) = choose_row(step, &list, *want, rng)?;
        picked.push(label);
        if level + 1 == path.len() {
            press(&row)?;
            pause();
        } else {
            let child = find(json!({ "name": CHILD_DROPDOWN, "under": row.path }))?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    not_confirmed(
                        step,
                        format!("{step}: {:?} opens no nested list", picked.last()),
                    )
                })?;
            list = open_list(step, || press(&child))?;
        }
    }
    Ok(picked)
}

/// Set the text field under `anchor` and read the value back.
fn text_field(step: &str, anchor: &str, value: &str) -> Result<(), ToolError> {
    let field = shown_under(anchor, "TextField")?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, format!("{step}: the field is not on screen")))?;
    let reply = bridge::ui_set_value(&field.path, json!(value))?;
    if reply["value"].as_str() != Some(value) {
        return Err(not_confirmed(
            step,
            format!(
                "{step}: the field holds {} after setting {value:?}",
                reply["value"]
            ),
        ));
    }
    Ok(())
}

/// Reach the profiles screen from where the game is: there already, or the main menu.
fn open_profiles() -> Result<(), ToolError> {
    dismiss_tutorials()?;
    if open_panels()?.iter().any(|panel| panel == PROFILES) {
        return Ok(());
    }
    let state = bridge::game_state()?;
    if state["phase"] != "main_menu" {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "the game is neither at the main menu nor on the profiles screen (phase {}, panels {})",
                state["phase"], state["open_panels"]
            ),
            "Return the game to the main menu (game_state phase main_menu), then retry.",
        ));
    }
    // The phase turns main_menu before the menu has drawn its buttons.
    let button = wait_for(
        "profiles",
        "the main menu's manager profiles button appearing",
        || {
            Ok(shown_under(PROFILES_BUTTON_ANCESTOR, "SIButton")?
                .into_iter()
                .next())
        },
    )?;
    press(&button)?;
    wait_for_panel("profiles", PROFILES)
}

/// The attribute lists on the summary screen, by their element names.
const COACHING_ATTRIBUTES: &str = "coaching-attributes";
const MENTAL_ATTRIBUTES: &str = "mental-attributes";

/// The summary screen's attributes, `{"coaching": {label: level}, "mental": {label: level}}`, in
/// the game's language. Each list is searched on its own: the screen's panel also holds the
/// earlier pages, hidden, and a search from the panel runs out of matches before the lists.
fn summary_attributes() -> Result<Value, ToolError> {
    let mut attributes = Map::new();
    for (key, list) in [
        ("coaching", COACHING_ATTRIBUTES),
        ("mental", MENTAL_ATTRIBUTES),
    ] {
        let rows = match shown(json!({ "name": list }))?.into_iter().next() {
            Some(root) => {
                let texts = shown(json!({ "type": "SIText", "under": root.path }))?;
                let views: Vec<String> = find(json!({ "name": "View", "under": root.path }))?
                    .into_iter()
                    .map(|view| view.path)
                    .collect();
                attribute_rows(&texts, &views, list)
            }
            None => Map::new(),
        };
        attributes.insert(key.into(), Value::Object(rows));
    }
    Ok(Value::Object(attributes))
}

/// The label and level of each row in the list named `list`: a row is a child of the list's
/// `View` (the one of `views` holding most of its texts; the headers sit outside it), its first
/// text the label and its last the level.
fn attribute_rows(texts: &[Element], views: &[String], list: &str) -> Map<String, Value> {
    let texts: Vec<&Element> = texts
        .iter()
        .filter(|text| {
            text.under(list) && text.text.as_deref().is_some_and(|t| !t.trim().is_empty())
        })
        .collect();
    let inside = |view: &str, text: &Element| text.path.starts_with(&format!("{view}/"));
    let Some(view) = views
        .iter()
        .max_by_key(|view| texts.iter().filter(|text| inside(view, text)).count())
    else {
        return Map::new();
    };
    let texts: Vec<&Element> = texts
        .into_iter()
        .filter(|text| inside(view, text))
        .collect();
    let depth = view.split('/').count() + 1;
    let mut rows: Vec<(String, Vec<String>)> = Vec::new();
    for text in texts {
        let row = text
            .path
            .split('/')
            .take(depth)
            .collect::<Vec<_>>()
            .join("/");
        let value = text.text.clone().unwrap_or_default();
        match rows.iter_mut().find(|(key, _)| *key == row) {
            Some((_, values)) => values.push(value),
            None => rows.push((row, vec![value])),
        }
    }
    rows.into_iter()
        .filter(|(_, values)| values.len() >= 2)
        .map(|(_, values)| (values[0].clone(), json!(values[values.len() - 1])))
        .collect()
}

fn text_arg<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn list_arg(arguments: &Value, name: &str) -> Option<Vec<String>> {
    arguments.get(name).and_then(Value::as_array).map(|values| {
        values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

/// The `game_manager_profile_create` tool: create a manager profile through the game's profile
/// screens, from the main menu or the profiles screen, and land back on the profiles screen with
/// it selected. Every choice the caller leaves out is drawn from what the screen offers.
pub fn create(arguments: &Value) -> ToolResult {
    let first_name = text_arg(arguments, "first_name").unwrap_or_default().trim();
    let last_name = text_arg(arguments, "last_name").unwrap_or_default().trim();
    if first_name.is_empty() || last_name.is_empty() {
        return Err(ToolError::invalid(
            "first_name and last_name must not be blank",
            "Pass both names.",
        ));
    }
    if text_arg(arguments, "birthplace").is_some()
        && text_arg(arguments, "birthplace_country").is_none()
    {
        return Err(ToolError::invalid(
            "birthplace names a city without its country",
            "Pass birthplace_country too, as the birthplace list shows it.",
        ));
    }
    let (mut rng, seed) = match arguments.get("seed").and_then(Value::as_u64) {
        Some(seed) => (Rng::new(seed), seed),
        None => Rng::from_clock(),
    };

    open_profiles()?;
    let new_profile = shown(json!({ "name": NEW_PROFILE_BUTTON }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                "profiles",
                "the profiles screen shows no new profile button",
            )
        })?;
    press(&new_profile)?;
    wait_for_panel("appearance", APPEARANCE)?;
    std::thread::sleep(AVATAR_SETTLE);

    // Appearance: one of the preset looks.
    let presets = shown_under(PRESET_ANCESTOR, "SIButton")?;
    if presets.is_empty() {
        return Err(not_confirmed("appearance", "no preset looks on screen"));
    }
    let appearance = match arguments.get("appearance").and_then(Value::as_u64) {
        Some(index) if (index as usize) < presets.len() => index as usize,
        Some(index) => {
            return Err(ToolError::invalid(
                format!(
                    "appearance {index} is out of range; the screen offers {}",
                    presets.len()
                ),
                format!(
                    "Pass 0 to {}, or leave it out for a random one.",
                    presets.len() - 1
                ),
            ));
        }
        None => rng.below(presets.len()),
    };
    press(&presets[appearance])?;
    std::thread::sleep(AVATAR_SETTLE);
    let confirm = wait_for("appearance", "the confirm button enabling", || {
        Ok(shown(json!({ "name": CONFIRM_APPEARANCE }))?
            .into_iter()
            .find(|button| button.enabled))
    })?;
    press(&confirm)?;
    wait_for_panel("biography", BIOGRAPHY)?;

    // Biography 1/3: names and pronoun.
    text_field("first_name", FIRST_NAME, first_name)?;
    text_field("last_name", LAST_NAME, last_name)?;
    let pronouns = shown_under(PRONOUNS, "SIRadioButton")?;
    if pronouns.len() < 2 {
        return Err(not_confirmed(
            "pronoun",
            "the pronoun choice is not on screen",
        ));
    }
    let pronoun = match text_arg(arguments, "pronoun") {
        Some("she") => "she",
        Some(_) => "he",
        None => ["he", "she"][rng.below(2)],
    };
    press(&pronouns[usize::from(pronoun == "she")])?;
    pause();
    let birth_date = birth_date(text_arg(arguments, "birth_date"), &mut rng)?;
    require_complete("biography")?;
    next("biography")?;

    // Biography 2/3: nationality, language and birthplace, all required.
    wait_for("biography", "the nationality dropdown appearing", || {
        Ok((!shown_under(NATIONALITY, "SIButton")?.is_empty()).then_some(()))
    })?;
    let nationality = dropdown(
        "nationality",
        NATIONALITY,
        &[text_arg(arguments, "nationality")],
        &mut rng,
    )?;
    let language = dropdown(
        "language",
        LANGUAGE,
        &[text_arg(arguments, "language")],
        &mut rng,
    )?;
    let city = text_arg(arguments, "birthplace");
    let city_initial = city.and_then(initial);
    let birthplace = dropdown(
        "birthplace",
        BIRTHPLACE,
        &[
            text_arg(arguments, "birthplace_country"),
            city_initial.as_deref(),
            city,
        ],
        &mut rng,
    )?;
    require_complete("birthplace")?;
    next("birthplace")?;

    // Biography 3/3: the favourite club, optional on screen.
    wait_for("biography", "the third biography page appearing", || {
        Ok((shown_under(NATIONALITY, "SIButton")?.is_empty()
            && !shown_under(FAVOURITE_CLUB, "SIButton")?.is_empty())
        .then_some(()))
    })?;
    let favourite = if arguments["no_favourite_club"].as_bool().unwrap_or(false) {
        Value::Null
    } else {
        favourite_club(arguments, &mut rng)?
    };
    next("favourite_club")?;
    wait_for_panel("playing_career", HISTORY)?;

    // Career history: three radio pages.
    let radios = || json!({ "type": "SIRadioButton" });
    let playing_career = radio_page(
        "playing_career",
        text_arg(arguments, "playing_career"),
        &mut rng,
    )?;
    let before = page_signature(radios())?;
    next("playing_career")?;
    wait_for_new_page("technical_role", radios(), &before)?;
    let technical_role = technical_role(arguments, &mut rng)?;
    let before = page_signature(radios())?;
    next("technical_role")?;
    wait_for_new_page("qualification", radios(), &before)?;
    let qualification = radio_page(
        "qualification",
        text_arg(arguments, "qualification"),
        &mut rng,
    )?;
    next("qualification")?;
    wait_for_panel("styles", STYLE)?;

    // Style and personality: checkbox pages on one screen.
    let boxes = || json!({ "name": CHECKBOX });
    let styles = checkbox_page("styles", list_arg(arguments, "styles").as_deref(), &mut rng)?;
    let before = page_signature(boxes())?;
    next("styles")?;
    wait_for_new_page("personality", boxes(), &before)?;
    let personality = checkbox_page(
        "personality",
        list_arg(arguments, "personality").as_deref(),
        &mut rng,
    )?;
    next("personality")?;
    wait_for_panel("summary", SUMMARY)?;
    let attributes = summary_attributes()?;

    next("summary")?;
    wait_for_panel("profiles", PROFILES)?;
    wait_for("profiles", "the new profile listed", || {
        Ok(shown(json!({ "name": PROFILE_FIRST_NAME }))?
            .iter()
            .any(|label| label.text.as_deref() == Some(first_name))
            .then_some(()))
    })?;

    Ok(json!({
        "created": true,
        "first_name": first_name,
        "last_name": last_name,
        "choices": {
            "appearance": appearance,
            "pronoun": pronoun,
            "birth_date": birth_date,
            "favourite_club": favourite,
            "nationality": nationality.first(),
            "language": language.first(),
            "birthplace": { "country": birthplace.first(), "city": birthplace.last() },
            "playing_career": playing_career,
            "technical_role": technical_role,
            "qualification": qualification,
            "styles": styles,
            "personality": personality,
        },
        "attributes": attributes,
        "seed": seed,
        "screen": PROFILES,
        "next_step": "Call game_new_career to start a career with this profile.",
    }))
}

/// The `game_new_career` tool: from the main menu or the profiles screen, start a new career with
/// a manager profile (the selected one, or the one named) and stop on the team choice screen.
pub fn new_career(arguments: &Value) -> ToolResult {
    open_profiles()?;
    let labels = shown(json!({ "name": PROFILE_FIRST_NAME }))?;
    if let Some(want) = text_arg(arguments, "profile") {
        let names: Vec<String> = labels
            .iter()
            .filter_map(|label| label.text.clone())
            .collect();
        let matching: Vec<&Element> = labels
            .iter()
            .filter(|label| {
                label
                    .text
                    .as_deref()
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case(want.trim()))
            })
            .collect();
        match matching.as_slice() {
            [label] => {
                press(label)?;
                pause();
            }
            [] => {
                return Err(ToolError::new(
                    Code::NotFound,
                    Backend::GameBridge,
                    format!("no manager profile named {want:?}"),
                    "Pass one of the listed first names, or create one with game_manager_profile_create.",
                )
                .with_details(json!({ "profiles": names })));
            }
            _ => {
                return Err(ToolError::invalid(
                    format!("{} profiles share the first name {want:?}", matching.len()),
                    "Select the profile with game_ui_press, then call game_new_career without profile.",
                )
                .with_details(json!({ "profiles": names })));
            }
        }
    }
    let selected = selected_profile(&labels)?;
    if let (Some(want), Some(selected)) = (text_arg(arguments, "profile"), selected.as_deref())
        && !selected.trim().eq_ignore_ascii_case(want.trim())
    {
        return Err(not_confirmed(
            "profile",
            format!("selecting {want:?} left {selected:?} selected"),
        ));
    }

    let start = shown(json!({ "name": NEXT_BUTTON }))?
        .into_iter()
        .find(|button| button.under(START_CAREER_ANCESTOR) && button.enabled)
        .ok_or_else(|| {
            not_confirmed(
                "start",
                "the start career button is not enabled; is a profile selected?",
            )
        })?;
    press(&start)?;
    wait_for_panel("start", START_JOURNEY)?;

    let tile = shown(json!({ "name": QUICK_START_TILE }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed("quick_start", "the quick start tile is not on screen"))?;
    // The tile has no control object: an element inside it handles the controller's submit, and
    // the event only bubbles up, so it goes to the tile's content, not to the tile.
    let content = shown(json!({ "name": TILE_CONTENT, "under": tile.path }))?
        .into_iter()
        .next()
        .ok_or_else(|| {
            not_confirmed(
                "quick_start",
                "the quick start tile has no content to press",
            )
        })?;
    bridge::ui_press(&content.path, None, true)?;
    wait_for_panel("team_choice", TEAM_CHOICE)?;

    Ok(json!({
        "screen": TEAM_CHOICE,
        "profile": selected,
        "open_panels": open_panels()?,
        "next_step": "Call game_new_career_club to choose the club; nothing has been chosen yet.",
    }))
}

fn require_panel(panel: &str, next_step: &str) -> Result<Vec<String>, ToolError> {
    let panels = open_panels()?;
    if panels.iter().any(|open| open == panel) {
        return Ok(panels);
    }
    Err(ToolError::new(
        Code::PreconditionFailed,
        Backend::GameBridge,
        format!("the {panel} screen is not open"),
        next_step,
    )
    .with_details(json!({ "open_panels": panels })))
}

/// The `game_new_career_club` tool: on the team choice screen, choose a club (the one named, or
/// one drawn from the league on screen), confirm it on the game setup screen, confirm the
/// profile, and start creating the world. Returns while the world is being created.
pub fn choose_club(arguments: &Value) -> ToolResult {
    require_panel(
        TEAM_CHOICE,
        "Call game_new_career first; it stops on the team choice screen.",
    )?;
    let (mut rng, seed) = match arguments["seed"].as_u64() {
        Some(seed) => (Rng::new(seed), seed),
        None => Rng::from_clock(),
    };
    let flag = |name: &str| arguments[name].as_bool().unwrap_or(false);
    let continent = text_arg(arguments, "continent");
    let nation_arg = text_arg(arguments, "nation");
    let nation = if continent.is_some() || nation_arg.is_some() || flag("random_nation") {
        Some(choose_nation(continent, nation_arg, &mut rng)?)
    } else {
        None
    };
    let league = choose_league(
        text_arg(arguments, "league"),
        flag("random_league"),
        &mut rng,
    )?;
    let names: Vec<Element> = shown(json!({ "name": CLUB_NAME }))?
        .into_iter()
        .filter(|name| name.under(CLUB_GRID) && name.text.is_some())
        .collect();
    let options: Vec<String> = names.iter().filter_map(|name| name.text.clone()).collect();
    if options.is_empty() {
        return Err(not_confirmed(
            "club",
            "the team choice screen lists no clubs",
        ));
    }
    let index = match text_arg(arguments, "club") {
        Some(want) => {
            position(&options, want).ok_or_else(|| invalid_choice("club", want, &options))?
        }
        None => rng.below(options.len()),
    };
    let club = options[index].clone();
    // The club name sits in the tile's button, inside the navigatable element that takes the
    // controller's submit; pressing the button itself does not select the club.
    let tile = parent(parent(&names[index].path)).to_string();
    bridge::ui_press(&tile, None, false)?;
    pause();

    let start = shown(json!({ "name": GAME_START_BUTTON }))?
        .into_iter()
        .find(|button| button.enabled)
        .ok_or_else(|| {
            not_confirmed(
                "club",
                "the team choice screen's next button is not enabled",
            )
        })?;
    press(&start)?;
    wait_for_panel_tries("game_setup", GAME_SETUP, DATABASE_TRIES)?;

    let summary = wait_for("game_setup", "the chosen club showing", || {
        Ok(shown(json!({ "name": CLUB_NAME }))?
            .into_iter()
            .find(|name| name.under(SETUP_CLUB_ANCESTOR))
            .and_then(|name| name.text))
    })?;
    if !summary.to_lowercase().contains(&club.to_lowercase()) {
        return Err(not_confirmed(
            "game_setup",
            format!("choosing {club:?} led to a game setup for {summary:?}"),
        ));
    }
    let setup_next = shown(json!({ "name": NEXT_BUTTON }))?
        .into_iter()
        .find(|button| button.enabled && button.under(SETUP_NEXT_ANCESTOR))
        .ok_or_else(|| {
            not_confirmed("game_setup", "the game setup's next button is not enabled")
        })?;
    press(&setup_next)?;
    wait_for_panel("profile", PROFILES)?;

    let labels = shown(json!({ "name": PROFILE_FIRST_NAME }))?;
    let profile = selected_profile(&labels)?;
    let start_game = shown(json!({ "name": NEXT_BUTTON }))?
        .into_iter()
        .find(|button| {
            button.enabled
                && button.under(START_GAME_ANCESTOR)
                && !button.under(START_CAREER_ANCESTOR)
        })
        .ok_or_else(|| not_confirmed("profile", "the start game button is not enabled"))?;
    press(&start_game)?;
    wait_for_panel("world", WORLD_CREATION)?;

    Ok(json!({
        "nation": nation.as_ref().map(|(continent, nation)| json!({ "continent": continent, "nation": nation })),
        "league": league,
        "club": club,
        "game_setup": summary,
        "profile": profile,
        "seed": seed,
        "screen": WORLD_CREATION,
        "next_step": "The game is creating the world, which took one to five minutes on FM27: call game_new_career_begin with wait_seconds, or poll it, until it presses the start career button.",
    }))
}

/// Every dropdown list open now, with its labels.
fn open_lists_labelled() -> Result<BTreeSet<(String, Vec<String>)>, ToolError> {
    open_lists()?
        .into_iter()
        .map(|list| Ok((list.clone(), list_rows(&list)?.1)))
        .collect()
}

/// Open the nested list of `row` (its `ChildDropdown`) and return the holder of the rows that
/// appear. A nested list reuses the path of the one it replaces, so a list counts as new when its
/// path or its labels are.
fn open_child(step: &str, row: &Element) -> Result<String, ToolError> {
    let child = find(json!({ "name": CHILD_DROPDOWN, "under": row.path }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, format!("{step}: the row opens no nested list")))?;
    let before = open_lists_labelled()?;
    press(&child)?;
    pause();
    wait_for(step, "the nested list opening", || {
        Ok(open_lists_labelled()?
            .into_iter()
            .find(|(list, labels)| {
                !labels.is_empty() && !before.contains(&(list.clone(), labels.clone()))
            })
            .map(|(list, _)| list))
    })
}

/// In a continent → nation list held at `level0`, find the nation's row: in the continent named,
/// in every continent when only the nation is named, or drawn at random. The first `skip` rows
/// are not continents. Returns `(continent, nation row, nation)`.
fn nation_row(
    step: &str,
    level0: &str,
    skip: usize,
    continent: Option<&str>,
    nation: Option<&str>,
    rng: &mut Rng,
) -> Result<(String, Element, String), ToolError> {
    let (rows, continents) = list_rows(level0)?;
    let first = skip.min(rows.len());
    let candidates: Vec<usize> = match continent {
        Some(want) => vec![
            position(&continents[first..], want)
                .map(|index| index + first)
                .ok_or_else(|| invalid_choice("continent", want, &continents[first..]))?,
        ],
        None if nation.is_some() => (first..rows.len()).collect(),
        None if first < rows.len() => vec![first + rng.below(rows.len() - first)],
        None => Vec::new(),
    };
    let mut seen: Vec<String> = Vec::new();
    for index in candidates {
        let list = open_child(step, &rows[index])?;
        match choose_row(step, &list, nation, rng) {
            Ok((row, label)) => return Ok((continents[index].clone(), row, label)),
            Err(error) if error.code == Code::InvalidArgument => {
                if let Some(options) = error.details.as_ref().and_then(|d| d["options"].as_array())
                {
                    seen.extend(options.iter().filter_map(Value::as_str).map(str::to_string));
                }
            }
            Err(error) => return Err(error),
        }
    }
    Err(invalid_choice(step, nation.unwrap_or_default(), &seen))
}

/// Choose the team choice screen's nation: its dropdown lists continents, each opening its
/// nations. Returns `(continent, nation)` as the lists show them.
fn choose_nation(
    continent: Option<&str>,
    nation: Option<&str>,
    rng: &mut Rng,
) -> Result<(String, String), ToolError> {
    let step = "nation";
    let dropdown = shown(json!({ "type": "SIDropdown" }))?
        .into_iter()
        .find(|dropdown| dropdown.under(CLUB_FILTERS))
        .ok_or_else(|| not_confirmed(step, "the team choice screen shows no nation dropdown"))?;
    let level0 = open_list(step, || press(&dropdown))?;
    let (continent, row, label) = nation_row(step, &level0, 0, continent, nation, rng)?;
    press(&row)?;
    pause();
    let shown_label = wait_for(step, "the dropdown showing the nation", || {
        Ok(find(json!({ "type": "SIText", "under": dropdown.path }))?
            .into_iter()
            .find_map(|text| text.text.filter(|text| text.trim() == label.trim())))
    })?;
    Ok((continent, shown_label))
}

/// A short single-level dropdown: choose `want` (or a random row other than the placeholder it
/// shows before a choice), and read the choice back from the dropdown.
fn short_dropdown(
    step: &str,
    dropdown: &Element,
    want: Option<&str>,
    rng: &mut Rng,
) -> Result<String, ToolError> {
    let placeholder = labels(std::slice::from_ref(dropdown))?.pop().flatten();
    let list = open_list(step, || press(dropdown))?;
    let (rows, options): (Vec<Element>, Vec<String>) = list_rows(&list)?
        .0
        .into_iter()
        .zip(list_rows(&list)?.1)
        .filter(|(_, label)| Some(label) != placeholder.as_ref())
        .unzip();
    if options.is_empty() {
        return Err(not_confirmed(step, format!("{step}: the list is empty")));
    }
    let index = match want {
        Some(want) => {
            position(&options, want).ok_or_else(|| invalid_choice(step, want, &options))?
        }
        None => rng.below(options.len()),
    };
    press(&rows[index])?;
    pause();
    let label = options[index].clone();
    wait_for(step, "the dropdown showing the choice", || {
        Ok((labels(std::slice::from_ref(dropdown))?
            .pop()
            .flatten()
            .as_deref()
            == Some(label.as_str()))
        .then_some(()))
    })?;
    Ok(label)
}

/// Whether a list's labels are initials ("1", "A", "Á"), not names.
pub fn are_initials(labels: &[String]) -> bool {
    !labels.is_empty() && labels.iter().all(|label| label.trim().chars().count() == 1)
}

/// A `YYYY-MM-DD` date, checked against the calendar.
pub fn parse_date(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.trim().split('-');
    let year: u32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day).then_some((year, month, day))
}

/// Which cell of a month grid is `day` of the month shown: the grid opens with the previous
/// month's last days, so the month starts at the first "1".
pub fn day_cell(cells: &[String], day: u32) -> Option<usize> {
    let start = cells.iter().position(|cell| cell.trim() == "1")?;
    let day = day.to_string();
    cells[start..]
        .iter()
        .position(|cell| cell.trim() == day)
        .map(|index| index + start)
}

/// Whether a date as the game prints it (`14/3/1985`, in the locale's order) is the date given.
pub fn shows_date(text: &str, (year, month, day): (u32, u32, u32)) -> bool {
    let numbers: Vec<u32> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect();
    let mut rest: Vec<u32> = numbers.iter().copied().filter(|&n| n != year).collect();
    let mut want = vec![month, day];
    rest.sort_unstable();
    want.sort_unstable();
    numbers.len() == 3 && numbers.contains(&year) && rest == want
}

/// Set the date of birth through the biography's calendar. Returns it as `YYYY-MM-DD`.
fn birth_date(want: Option<&str>, rng: &mut Rng) -> Result<String, ToolError> {
    let step = "birth_date";
    let date = match want {
        Some(text) => parse_date(text).ok_or_else(|| {
            ToolError::invalid(
                format!("birth_date {text:?} is not a YYYY-MM-DD date"),
                "Pass the date as YYYY-MM-DD, for example 1985-03-14.",
            )
        })?,
        None => (
            1950 + rng.below(51) as u32,
            1 + rng.below(12) as u32,
            1 + rng.below(28) as u32,
        ),
    };
    let (year, month, day) = date;
    let widget = shown(json!({ "name": DATE_WIDGET }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the date of birth is not on screen"))?;
    press(&widget)?;
    let bar = wait_for(step, "the calendar opening", || {
        let dropdowns: Vec<Element> = shown(json!({ "type": "SIDropdown" }))?
            .into_iter()
            .filter(|dropdown| dropdown.under(DATE_BAR))
            .collect();
        Ok((dropdowns.len() >= 2).then_some(dropdowns))
    })?;
    let (months, years): (Vec<Element>, Vec<Element>) = bar
        .into_iter()
        .partition(|dropdown| dropdown.under(MONTH_DROPDOWN));
    let (Some(month_dropdown), Some(year_dropdown)) = (months.first(), years.first()) else {
        return Err(not_confirmed(
            step,
            "the calendar has no month and year lists",
        ));
    };
    let list = open_list(step, || press(year_dropdown))?;
    let (row, _) = choose_row(step, &list, Some(&year.to_string()), rng)?;
    press(&row)?;
    pause();
    let list = open_list(step, || press(month_dropdown))?;
    let (rows, _) = list_rows(&list)?;
    if rows.len() != 12 {
        return Err(not_confirmed(
            step,
            format!("the month list holds {} rows", rows.len()),
        ));
    }
    press(&rows[month as usize - 1])?;
    pause();
    let cells = shown(json!({ "type": DAY_CELL }))?;
    let texts: Vec<String> = labels(&cells)?
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect();
    let index = day_cell(&texts, day)
        .ok_or_else(|| not_confirmed(step, format!("the calendar shows no day {day}")))?;
    press(&cells[index])?;
    pause();
    let confirm = shown(json!({ "name": DATE_CONFIRM }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the calendar has no confirm button"))?;
    press(&confirm)?;
    pause();
    wait_for(step, "the date of birth showing the date", || {
        Ok(shown(json!({ "name": DATE_TEXT }))?
            .iter()
            .any(|text| {
                text.text
                    .as_deref()
                    .is_some_and(|text| shows_date(text, date))
            })
            .then_some(()))
    })?;
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

/// Choose the favourite club: continent → nation → men's or women's football → initial → club.
/// Returns `{continent, nation, club}`.
fn favourite_club(arguments: &Value, rng: &mut Rng) -> Result<Value, ToolError> {
    let step = "favourite_club";
    let club = text_arg(arguments, "favourite_club");
    let nation = text_arg(arguments, "favourite_club_nation");
    if club.is_some() && nation.is_none() {
        return Err(ToolError::invalid(
            "favourite_club needs favourite_club_nation: the list reaches a club through its nation",
            "Pass favourite_club_nation as well, for example Portugal.",
        ));
    }
    let button = shown_under(FAVOURITE_CLUB, "SIButton")?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the favourite club list is not on screen"))?;
    let level0 = open_list(step, || press(&button))?;
    let (continent, row, nation) = nation_row(
        step,
        &level0,
        FAVOURITE_LEADING_ROWS,
        text_arg(arguments, "favourite_club_continent"),
        nation,
        rng,
    )?;
    let sections = open_child(step, &row)?;
    let (section_rows, _) = list_rows(&sections)?;
    let section = section_rows
        .first()
        .ok_or_else(|| not_confirmed(step, "the nation lists no clubs"))?;
    // A nation with many clubs groups them by initial; one with few lists them at once.
    let next_list = open_child(step, section)?;
    let clubs = if are_initials(&list_rows(&next_list)?.1) {
        let wanted_initial = club.and_then(initial);
        let (initial_row, _) = choose_row(step, &next_list, wanted_initial.as_deref(), rng)?;
        open_child(step, &initial_row)?
    } else {
        next_list
    };
    let (club_row, label) = choose_row(step, &clubs, club, rng)?;
    press(&club_row)?;
    pause();
    wait_for(step, "the favourite club showing", || {
        Ok(shown_under(FAVOURITE_CLUB, "TextField")?
            .iter()
            .any(|field| field.value.as_deref() == Some(label.as_str()))
            .then_some(()))
    })?;
    Ok(json!({ "continent": continent, "nation": nation, "club": label }))
}

/// The technical role page: an area radio, then for any area but "none" the job in it and how
/// well known the manager was for it. Returns `{role, job, recognition}`.
fn technical_role(arguments: &Value, rng: &mut Rng) -> Result<Value, ToolError> {
    let step = "technical_role";
    let (radios, options) = labelled(shown(json!({ "type": "SIRadioButton" }))?)?;
    if options.is_empty() {
        return Err(not_confirmed(step, "technical_role: no options on screen"));
    }
    let index = match text_arg(arguments, "technical_role") {
        Some(want) => {
            position(&options, want).ok_or_else(|| invalid_choice(step, want, &options))?
        }
        None => rng.below(options.len()),
    };
    press(&radios[index])?;
    pause();
    let role = options[index].clone();
    if matches!(selection_count()?, Some((done, total)) if done >= total)
        || selection_count()?.is_none()
    {
        return Ok(json!({ "role": role, "job": null, "recognition": null }));
    }
    let job_dropdown = wait_for(step, "the role's job list enabling", || {
        Ok(shown(json!({ "type": "SIDropdown" }))?
            .into_iter()
            .find(|dropdown| dropdown.enabled && dropdown.under(ROLE_OPTIONS)))
    })?;
    let job = short_dropdown(
        "technical_job",
        &job_dropdown,
        text_arg(arguments, "technical_job"),
        rng,
    )?;
    let recognition_dropdown =
        shown(json!({ "name": RECOGNITION_DROPDOWN, "type": "SIDropdown" }))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed(step, "the recognition list is not on screen"))?;
    let recognition = short_dropdown(
        "technical_recognition",
        &recognition_dropdown,
        text_arg(arguments, "technical_recognition"),
        rng,
    )?;
    require_complete(step)?;
    Ok(json!({ "role": role, "job": job, "recognition": recognition }))
}

/// The league radios of the team choice screen, beside their names.
fn league_radios() -> Result<(Vec<Element>, Vec<String>), ToolError> {
    labelled(
        shown(json!({ "type": "SIRadioButton" }))?
            .into_iter()
            .filter(|radio| radio.under(LEAGUE_LIST))
            .collect(),
    )
}

/// The league the club grid shows, from its header.
fn league_header() -> Result<Option<String>, ToolError> {
    Ok(shown(
        json!({ "type": "SIText" , "under": shown(json!({ "name": LEAGUE_HEADER_NAME }))?
            .into_iter()
            .find(|element| element.under(LEAGUE_HEADER))
            .map(|element| element.path)
            .unwrap_or_default() }),
    )?
    .into_iter()
    .find_map(|text| text.text))
}

/// Choose the league (the one named, a random one when `random`, or the one selected) and wait
/// for the club grid's header to show it. Returns the league's name.
fn choose_league(want: Option<&str>, random: bool, rng: &mut Rng) -> Result<String, ToolError> {
    let step = "league";
    let (radios, leagues) = wait_for(step, "the nation's leagues listing", || {
        let (radios, leagues) = league_radios()?;
        Ok((!leagues.is_empty()).then_some((radios, leagues)))
    })?;
    let index = match want {
        Some(want) => {
            position(&leagues, want).ok_or_else(|| invalid_choice(step, want, &leagues))?
        }
        None if random => rng.below(leagues.len()),
        None => radios
            .iter()
            .position(|radio| radio.value.as_deref() == Some("true"))
            .unwrap_or(0),
    };
    if radios[index].value.as_deref() != Some("true") {
        press(&radios[index])?;
        pause();
    }
    let league = leagues[index].clone();
    wait_for(step, "the club grid showing the league", || {
        Ok(league_header()?
            .filter(|header| header.trim().eq_ignore_ascii_case(league.trim()))
            .map(|_| ()))
    })?;
    pause();
    Ok(league)
}

/// The start career button of the world creation screen, once the world exists.
fn begin_button() -> Result<Option<Element>, ToolError> {
    Ok(shown(json!({ "name": BEGIN_CAREER_BUTTON }))?
        .into_iter()
        .find(|button| button.enabled))
}

/// The `game_new_career_begin` tool: once the world is created, press "Iniciar Carreira" and wait
/// for the career to open.
pub fn begin(arguments: &Value) -> ToolResult {
    let state = bridge::game_state()?;
    if state["phase"] == "in_game" {
        return Ok(json!({
            "phase": "in_game",
            "pressed": false,
            "open_panels": state["open_panels"],
            "next_step": "The career is open already. Call game_save to write its save file.",
        }));
    }
    require_panel(
        WORLD_CREATION,
        "Call game_new_career_club first; it starts creating the world.",
    )?;
    let wait = arguments["wait_seconds"].as_u64().unwrap_or(0).min(900);
    let deadline = std::time::Instant::now() + Duration::from_secs(wait);
    let button = loop {
        if let Some(button) = begin_button()? {
            break button;
        }
        if std::time::Instant::now() >= deadline {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("the world is still being created after {wait} s"),
                "Call game_new_career_begin again, with wait_seconds to wait in the call.",
            ));
        }
        std::thread::sleep(SETTLE * 5);
    };
    press(&button)?;
    let state = wait_for("begin", "the career opening", || {
        let state = bridge::game_state()?;
        Ok((state["phase"] == "in_game").then_some(state))
    })?;
    Ok(json!({
        "phase": "in_game",
        "pressed": true,
        "open_panels": state["open_panels"],
        "next_step": "Call game_save to write the new career's save file, then save_list to see it.",
    }))
}

/// The first name of the profile whose radio is on, when the plugin reports radio values.
fn selected_profile(labels: &[Element]) -> Result<Option<String>, ToolError> {
    let radios = shown(json!({ "type": "SIRadioButton" }))?;
    let on: Vec<&Element> = radios
        .iter()
        .filter(|radio| radio.value.as_deref() == Some("true"))
        .collect();
    Ok(on.iter().find_map(|radio| {
        labels
            .iter()
            .find(|label| radio.contains(label))
            .and_then(|label| label.text.clone())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_are_told_from_club_names() {
        let labels = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        assert!(are_initials(&labels(&["1", "A", "Á", "B"])));
        assert!(!are_initials(&labels(&["AmaZulu", "Cape Town City"])));
        assert!(!are_initials(&labels(&["A", "NWU"])));
        assert!(!are_initials(&[]));
    }

    #[test]
    fn a_date_is_checked_against_the_calendar() {
        assert_eq!(parse_date("1985-03-14"), Some((1985, 3, 14)));
        assert_eq!(parse_date("2000-02-29"), Some((2000, 2, 29)));
        assert_eq!(parse_date("1900-02-29"), None);
        assert_eq!(parse_date("1985-04-31"), None);
        assert_eq!(parse_date("14/03/1985"), None);
    }

    #[test]
    fn a_day_is_found_after_the_previous_months_tail() {
        let cells: Vec<String> = [
            "25", "26", "27", "28", "1", "2", "3", "26", "27", "31", "1", "2",
        ]
        .map(str::to_string)
        .to_vec();
        assert_eq!(day_cell(&cells, 26), Some(7));
        assert_eq!(day_cell(&cells, 2), Some(5));
        assert_eq!(day_cell(&cells, 30), None);
    }

    #[test]
    fn a_printed_date_matches_in_either_order() {
        assert!(shows_date("14/3/1985", (1985, 3, 14)));
        assert!(shows_date("3/14/1985", (1985, 3, 14)));
        assert!(!shows_date("1/1/2000", (1985, 3, 14)));
        assert!(!shows_date("14/3/1986", (1985, 3, 14)));
    }

    #[test]
    fn a_counter_reads_in_any_language() {
        assert_eq!(parse_count("2/3 seleccionados"), Some((2, 3)));
        assert_eq!(parse_count("selected 0/1"), Some((0, 1)));
        assert_eq!(parse_count("no counter"), None);
    }

    #[test]
    fn options_match_ignoring_case_and_padding() {
        let options = vec!["Brasileiro".to_string(), "Licença Nacional B".to_string()];
        assert_eq!(position(&options, " licença nacional b "), Some(1));
        assert_eq!(position(&options, "Brasil"), None);
    }

    #[test]
    fn a_city_falls_under_its_first_letter() {
        assert_eq!(initial("balcarce (BA)").as_deref(), Some("B"));
        assert_eq!(initial("Ávila").as_deref(), Some("Á"));
        assert_eq!(initial("  "), None);
    }

    #[test]
    fn a_seeded_draw_repeats_and_never_repeats_an_index() {
        let mut first = Rng::new(42);
        let mut second = Rng::new(42);
        let drawn = first.sample(9, 3);
        assert_eq!(drawn, second.sample(9, 3));
        let unique: BTreeSet<usize> = drawn.iter().copied().collect();
        assert_eq!(unique.len(), 3);
        assert!(drawn.iter().all(|&index| index < 9));
        assert_eq!(Rng::new(7).sample(2, 5).len(), 2);
    }

    #[test]
    fn paths_share_their_common_segments() {
        let paths = ["0/19/0/0/1/0/0/0/0/3", "0/19/0/0/1/0/0/0/0/31"];
        assert_eq!(common_prefix(paths.into_iter()), "0/19/0/0/1/0/0/0/0");
        assert_eq!(parent("0/19/0/1"), "0/19/0");
    }

    #[test]
    fn attribute_rows_pair_each_label_with_its_level() {
        let text = |path: &str, text: &str, list: &str| {
            Element::parse(
                &json!({"path": path, "text": text, "shown": true, "ancestors": ["root", "View", list]}),
            )
        };
        let texts = vec![
            text("0/5/0/0/0", "Atributos de Treino", "coaching-attributes"),
            text("0/5/0/0/1", "Nível", "coaching-attributes"),
            text("0/5/2/0/0/0/0/0/1", "Posse", "coaching-attributes"),
            text("0/5/2/0/0/0/1/0/0/0/0", "Mediano", "coaching-attributes"),
            text("0/5/2/0/1/0/0/0/1", "Táctico", "coaching-attributes"),
            text("0/5/2/0/1/1/0/0/0/0", "Competente", "coaching-attributes"),
            text("0/6/2/0/0/0/0/0/1", "Motivação", "mental-attributes"),
            text("0/6/2/0/0/1/0/0/0/0", "Mediano", "mental-attributes"),
        ];
        let views = vec!["0/5/2/0".to_string(), "0/6/2/0".to_string()];
        let coaching = attribute_rows(&texts, &views, "coaching-attributes");
        assert_eq!(
            Value::Object(coaching),
            json!({"Posse": "Mediano", "Táctico": "Competente"})
        );
        let mental = attribute_rows(&texts, &views, "mental-attributes");
        assert_eq!(Value::Object(mental), json!({"Motivação": "Mediano"}));
    }

    #[test]
    fn a_label_is_the_first_text_inside_the_element_only() {
        let row = Element::parse(&json!({"path": "0/1/3", "shown": true}));
        let inside = Element::parse(&json!({"path": "0/1/3/0/1"}));
        let sibling = Element::parse(&json!({"path": "0/1/31/0"}));
        assert!(row.contains(&inside));
        assert!(!row.contains(&sibling));
    }
}
