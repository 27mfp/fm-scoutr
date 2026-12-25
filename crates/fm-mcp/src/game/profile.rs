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
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::game::bridge;
use crate::game::ui::*;
use crate::reply::{Backend, Code, ToolError, ToolResult};

const MONTH_LABELS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

/// How long the appearance screen gets to load its 3D avatar, before a preset is pressed and
/// again before the choice is confirmed. Confirming while the avatar was still loading crashed
/// the game natively (2026-11-30); the screen reports no load state to wait on instead.
#[cfg(not(test))]
const AVATAR_SETTLE: Duration = Duration::from_secs(3);
#[cfg(test)]
const AVATAR_SETTLE: Duration = Duration::from_millis(1);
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
/// Advanced Career Setup screen ("Configuração Avançada").
const ADVANCED_SETUP: &str = "GameCreationAdvancedSetupScreen";
const ADVANCED_CHOOSE_TEAM: &str = "GameCreationAdvancedSetupChooseTeamScreen";
const LOAD_DATABASE_DIALOG: &str = "GameCreationLoadDataBaseDialogScreen";
const DATABASE_SELECTION_CARD: &str = "DatabaseSelectionCard";
const TRANSFER_MODE_CARD: &str = "TransferModeCard";
const ADVANCED_SETTINGS_CARD: &str = "AdvancedSettingsCard";
const ADD_NATIONS_MODAL: &str = "AddNationsModal";
/// "Escolher equipa": where a new career picks its club. The flow stops here.
pub const TEAM_CHOICE: &str = "GameCreationQuickStart";
/// The loading screen shown while a confirmed Advanced Setup loads its database.
const DATABASE_LOADING: &str = "LoadingScreen";
/// The league tabs above Advanced Setup's nations table, by gender and template anchor.
const MENS: &str = "men";
const WOMENS: &str = "women";
const LEAGUE_TABS: [(&str, &str); 2] = [(MENS, "MansOption"), (WOMENS, "WomansOption")];
const ACTIVE_TAB_CLASS: &str = "buttongroup__button--active";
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

/// The group a city falls under in the birthplace list: its first letter, upper-cased (the game
/// groups accented initials apart, so "Á" is its own group).
pub fn initial(city: &str) -> Option<String> {
    city.trim()
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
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

mod advanced_setup {
    use super::*;

    pub(super) const ADVANCED_BINDINGS_BATCH: usize = 64;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct AdvancedCareerArgs {
        pub(super) profile: Option<String>,
        pub(super) database_version: Option<String>,
        pub(super) game_mode: Option<String>,
        pub(super) nations: Vec<String>,
        pub(super) deselect_nations: Vec<String>,
        /// Nations whose men's leagues to drop, keeping their women's.
        pub(super) deselect_mens_leagues: Vec<String>,
        /// Nations whose women's leagues to drop, keeping their men's.
        pub(super) deselect_womens_leagues: Vec<String>,
        pub(super) database_size: Option<String>,
        pub(super) start_date: Option<String>,
        pub(super) options: Vec<String>,
        pub(super) confirm: bool,
    }

    fn parse_optional_string(arguments: &Value, key: &str) -> Result<Option<String>, ToolError> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
            }
            Some(_) => Err(ToolError::invalid(
                format!("{key} must be a string"),
                format!("Pass {key} as a string or omit it."),
            )),
        }
    }

    fn parse_string_list(arguments: &Value, key: &str) -> Result<Vec<String>, ToolError> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let Some(s) = item.as_str() else {
                        return Err(ToolError::invalid(
                            format!("{key} entries must be strings"),
                            format!("Pass {key} as an array of non-empty strings."),
                        ));
                    };
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        return Err(ToolError::invalid(
                            format!("{key} must not contain blank entries"),
                            format!("Pass {key} as an array of non-empty strings."),
                        ));
                    }
                    out.push(trimmed.to_owned());
                }
                Ok(out)
            }
            Some(_) => Err(ToolError::invalid(
                format!("{key} must be an array of strings"),
                format!("Pass {key} as an array of strings, or omit it."),
            )),
        }
    }

    pub(super) fn parse_advanced_args(arguments: &Value) -> Result<AdvancedCareerArgs, ToolError> {
        let profile = parse_optional_string(arguments, "profile")?;
        let database_version = parse_optional_string(arguments, "database_version")?;
        let game_mode = parse_optional_string(arguments, "game_mode")?;
        let nations = parse_string_list(arguments, "nations")?;
        let deselect_nations = parse_string_list(arguments, "deselect_nations")?;
        let deselect_mens_leagues = parse_string_list(arguments, "deselect_mens_leagues")?;
        let deselect_womens_leagues = parse_string_list(arguments, "deselect_womens_leagues")?;
        for want in &nations {
            if deselect_nations
                .iter()
                .any(|drop| drop.eq_ignore_ascii_case(want))
            {
                return Err(ToolError::invalid(
                    format!("nation {want:?} appears in both nations and deselect_nations"),
                    "List each nation in only one of nations or deselect_nations.",
                ));
            }
        }
        for want in deselect_mens_leagues.iter().chain(&deselect_womens_leagues) {
            if deselect_nations
                .iter()
                .any(|drop| drop.eq_ignore_ascii_case(want))
            {
                return Err(ToolError::invalid(
                    format!(
                        "nation {want:?} appears in deselect_nations and in a per-gender deselect list"
                    ),
                    "deselect_nations already drops both genders' leagues; list the nation once.",
                ));
            }
        }
        let database_size = parse_optional_string(arguments, "database_size")?;
        let start_date = parse_optional_string(arguments, "start_date")?;
        let options = parse_string_list(arguments, "options")?;
        let confirm = match arguments.get("confirm") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => {
                return Err(ToolError::invalid(
                    "confirm must be a boolean",
                    "Pass confirm as true or false.",
                ));
            }
        };
        Ok(AdvancedCareerArgs {
            profile,
            database_version,
            game_mode,
            nations,
            deselect_nations,
            deselect_mens_leagues,
            deselect_womens_leagues,
            database_size,
            start_date,
            options,
            confirm,
        })
    }

    /// Detect whether `panels` already includes an Advanced Setup screen: `GameCreationAdvancedSetupScreen`
    /// or any `GameCreation*` screen other than `PROFILES`, `START_JOURNEY`, `TEAM_CHOICE`,
    /// `GAME_SETUP`, `WORLD_CREATION`, or `*Background` backdrops (e.g. `GameCreationBackground`).
    pub(super) fn advanced_setup_panel_name(panels: &[String]) -> Option<String> {
        if panels.iter().any(|p| p == ADVANCED_SETUP) {
            return Some(ADVANCED_SETUP.to_owned());
        }
        panels
            .iter()
            .find(|panel| {
                panel.starts_with("GameCreation")
                    && !panel.ends_with("Background")
                    && !matches!(
                        panel.as_str(),
                        PROFILES | START_JOURNEY | TEAM_CHOICE | GAME_SETUP | WORLD_CREATION
                    )
            })
            .cloned()
    }

    /// Collect event names / types / identifiers from one `ui_bindings` item.
    fn binding_item_events(item: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let mut push = |s: &str| {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !out.iter().any(|existing: &String| existing == trimmed) {
                out.push(trimmed.to_owned());
            }
        };
        if let Some(events) = item.get("events").and_then(Value::as_array) {
            for ev in events {
                for key in ["event_name", "event", "type", "action", "action_id"] {
                    if let Some(s) = ev.get(key).and_then(Value::as_str) {
                        push(s);
                    }
                }
                if let Some(bound) = ev.get("bound").and_then(Value::as_object) {
                    for val in bound.values() {
                        if let Some(s) = val.as_str()
                            && (s.starts_with("Event") || s.contains("SetupGame"))
                        {
                            push(s);
                        }
                    }
                }
            }
        }
        if let Some(bindings) = item.get("bindings").and_then(Value::as_array) {
            for entry in bindings {
                if let Some(name) = entry.get("name").and_then(Value::as_str) {
                    push(name);
                }
                if let Some(values) = entry.get("values").and_then(Value::as_object) {
                    for (k, val) in values {
                        push(k);
                        if let Some(s) = val.as_str() {
                            push(s);
                        }
                    }
                }
            }
        }
        out
    }

    /// Inspect a JSON subtree for a boolean `IsQuickStart` / `is_quick_start` flag.
    fn find_is_quick_start_flag(value: &Value) -> Option<bool> {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    if (k.eq_ignore_ascii_case("IsQuickStart")
                        || k.eq_ignore_ascii_case("is_quick_start"))
                        && let Some(flag) = v.as_bool()
                    {
                        return Some(flag);
                    }
                }
                map.values().find_map(find_is_quick_start_flag)
            }
            Value::Array(arr) => arr.iter().find_map(find_is_quick_start_flag),
            _ => None,
        }
    }

    fn is_under_quick_start(el: &Element) -> bool {
        el.name.as_deref() == Some(QUICK_START_TILE) || el.under(QUICK_START_TILE)
    }

    fn is_advanced_tile_binding(item: &Value) -> bool {
        let Some(events) = item.get("events").and_then(Value::as_array) else {
            return false;
        };
        for ev in events {
            let matches_adv = ["event_name", "event", "type", "action"]
                .iter()
                .filter_map(|k| ev.get(*k).and_then(Value::as_str))
                .any(|s| s.eq_ignore_ascii_case("EventFmxLoadDatabaseAdvancedStart"));
            if matches_adv {
                return true;
            }
            let is_load_db = ["event_name", "event", "type"]
                .iter()
                .filter_map(|k| ev.get(*k).and_then(Value::as_str))
                .any(|s| s.eq_ignore_ascii_case("NewGameLoadDatabaseEvent"));
            if is_load_db && find_is_quick_start_flag(ev) == Some(false) {
                return true;
            }
        }
        false
    }

    fn is_quick_start_tile_binding(item: &Value) -> bool {
        let Some(events) = item.get("events").and_then(Value::as_array) else {
            return false;
        };
        for ev in events {
            let is_qs_event = ["event_name", "event", "type", "action"]
                .iter()
                .filter_map(|k| ev.get(*k).and_then(Value::as_str))
                .any(|s| s.eq_ignore_ascii_case("EventFmxLoadDatabaseQuickStart"));
            if is_qs_event {
                return true;
            }
            let is_load_db = ["event_name", "event", "type"]
                .iter()
                .filter_map(|k| ev.get(*k).and_then(Value::as_str))
                .any(|s| s.eq_ignore_ascii_case("NewGameLoadDatabaseEvent"));
            if is_load_db && find_is_quick_start_flag(ev) == Some(true) {
                return true;
            }
        }
        false
    }

    /// Select the **Advanced Setup** tile on `GameCreationStartJourneyScreen` (never
    /// `QuickStartTilePanel`):
    /// 1. Prefer an element whose `ui_bindings` emits `EventFmxLoadDatabaseAdvancedStart` or
    ///    `NewGameLoadDatabaseEvent` with `IsQuickStart == false`.
    /// 2. Fall back structurally to a shown `TILE_CONTENT` (`main-container`) or tile `SIButton`
    ///    outside `QuickStartTilePanel`.
    ///
    /// Returns `(element, use_submit)` where `use_submit` is `true` for tile content containers
    /// (matching `new_career`'s submit press on `QuickStartTilePanel`).
    pub(super) fn select_advanced_tile(
        buttons: &[Element],
        tile_contents: &[Element],
        binding_items: &[Value],
    ) -> Option<(Element, bool)> {
        let item_for = |path: &str| {
            binding_items
                .iter()
                .find(|item| item.get("path").and_then(Value::as_str) == Some(path))
        };

        // 1. Prefer explicit bound event on buttons, then tile contents.
        for btn in buttons {
            if btn.shown
                && btn.enabled
                && !is_under_quick_start(btn)
                && item_for(&btn.path).is_some_and(is_advanced_tile_binding)
            {
                return Some((btn.clone(), false));
            }
        }
        for content in tile_contents {
            if content.shown
                && !is_under_quick_start(content)
                && item_for(&content.path).is_some_and(is_advanced_tile_binding)
            {
                return Some((content.clone(), true));
            }
        }

        // 2. Structural fallback: non-QuickStartTilePanel `main-container` tile content.
        let tile_candidates: Vec<&Element> = tile_contents
            .iter()
            .filter(|el| {
                el.shown
                    && !is_under_quick_start(el)
                    && !item_for(&el.path).is_some_and(is_quick_start_tile_binding)
            })
            .collect();
        if let Some(adv) = tile_candidates.iter().find(|el| {
            el.ancestors.iter().any(|a| {
                let lower = a.to_ascii_lowercase();
                lower.contains("advanced") || lower.contains("tilepanel") || lower.contains("tile")
            })
        }) {
            return Some(((*adv).clone(), true));
        }
        if let Some(first) = tile_candidates.first() {
            return Some(((*first).clone(), true));
        }

        // 3. Structural button fallback outside QuickStartTilePanel:
        //    prefer an explicit Advanced tile button, then the second `layout-tile-interaction-button`
        //    (FM 27 StartJourney layout: [0] Quick Start, [1] Advanced Setup, [2] Fantasy Draft).
        if let Some(btn) = buttons.iter().find(|btn| {
            btn.shown
                && btn.enabled
                && !is_under_quick_start(btn)
                && !item_for(&btn.path).is_some_and(is_quick_start_tile_binding)
                && (btn
                    .name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().contains("advanced"))
                    || btn.ancestors.iter().any(|a| {
                        let lower = a.to_ascii_lowercase();
                        lower.contains("advanced") || lower.contains("tilepanel")
                    }))
        }) {
            return Some((btn.clone(), false));
        }
        let tile_buttons: Vec<&Element> = buttons
            .iter()
            .filter(|btn| {
                btn.shown
                    && btn.enabled
                    && !is_under_quick_start(btn)
                    && !item_for(&btn.path).is_some_and(is_quick_start_tile_binding)
                    && btn.name.as_deref() == Some("layout-tile-interaction-button")
            })
            .collect();
        if tile_buttons.len() >= 2 {
            return Some((tile_buttons[1].clone(), false));
        }
        tile_buttons.first().map(|btn| ((*btn).clone(), false))
    }

    fn has_advanced_setup_binding(items: &[Value]) -> bool {
        items.iter().any(|item| {
            binding_item_events(item).iter().any(|ev| {
                ev.eq_ignore_ascii_case("EventFmxConfirmDatabase")
                    || ev.eq_ignore_ascii_case("EventFmxCreateGame")
                    || ev.to_ascii_lowercase().contains("setupgame")
            })
        })
    }

    fn ui_bindings_batched(paths: &[String]) -> Result<Option<Vec<Value>>, ToolError> {
        if paths.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let mut items = Vec::new();
        for chunk in paths.chunks(ADVANCED_BINDINGS_BATCH) {
            let Some(reply) = bridge::ui_bindings(chunk, false)? else {
                return Ok(None);
            };
            if let Some(batch) = reply.get("items").and_then(Value::as_array) {
                items.extend(batch.iter().cloned());
            }
        }
        Ok(Some(items))
    }

    /// Detect whether the game is already showing an Advanced Setup screen via `open_panels` or
    /// live `ui_bindings` (`SetupGame` / `EventFmxConfirmDatabase` / `EventFmxCreateGame`).
    fn detect_advanced_setup_panel() -> Result<Option<String>, ToolError> {
        let panels = open_panels()?;
        if let Some(panel) = advanced_setup_panel_name(&panels) {
            return Ok(Some(panel));
        }
        if panels.iter().any(|p| {
            matches!(
                p.as_str(),
                PROFILES | START_JOURNEY | TEAM_CHOICE | WORLD_CREATION
            )
        }) {
            return Ok(None);
        }
        let buttons = shown(json!({ "type": "SIButton", "limit": 64 }))?;
        let paths: Vec<String> = buttons.iter().map(|b| b.path.clone()).collect();
        if let Some(items) = ui_bindings_batched(&paths)?
            && has_advanced_setup_binding(&items)
        {
            return Ok(Some(
                panels
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "SetupGame".to_owned()),
            ));
        }
        Ok(None)
    }

    #[derive(Clone, Debug)]
    struct SetupToggle {
        label: String,
        selected: bool,
        element: Element,
        event: Option<String>,
    }

    fn is_nation_control(el: &Element, binding_item: Option<&Value>) -> bool {
        if let Some(item) = binding_item
            && binding_item_events(item).iter().any(|ev| {
                ev.eq_ignore_ascii_case("EventSelectNation")
                    || ev.eq_ignore_ascii_case("EventDeselectNation")
            })
        {
            return true;
        }
        let matches_hint = |s: &str| {
            let lower = s.to_ascii_lowercase();
            lower.contains("nation")
                || lower.contains("country")
                || lower.contains("playableleague")
                || lower.contains("leagueselection")
        };
        el.name.as_deref().is_some_and(matches_hint) || el.ancestors.iter().any(|a| matches_hint(a))
    }

    pub(super) fn canonical_database_size_aliases(want: &str) -> &'static [&'static str] {
        match want.trim().to_lowercase().as_str() {
            "small" | "pequena" => &["small", "pequena"],
            "medium" | "média" | "media" => &["medium", "média", "media"],
            "large" | "grande" => &["large", "grande"],
            "custom" | "personalizada" => &["custom", "personalizada"],
            _ => &[],
        }
    }

    pub(super) fn canonical_game_mode_aliases(want: &str) -> &'static [&'static str] {
        match want.trim().to_lowercase().as_str() {
            "original" => &["original"],
            "real world" | "mundo real" => &["real world", "mundo real"],
            "your world" | "o teu mundo" | "o seu mundo" | "universo paralelo" => &[
                "your world",
                "o teu mundo",
                "o seu mundo",
                "universo paralelo",
            ],
            _ => &[],
        }
    }

    fn is_database_version_hint(s: &str) -> bool {
        s.contains("databaseversion")
            || s.contains("dbversion")
            || s.contains("database_version")
            || s.contains("databasetype")
            || s.contains("database_type")
            || s.contains("editordata")
    }

    fn is_database_size_hint(s: &str) -> bool {
        s.contains("dbsize")
            || s.contains("db_size")
            || s.contains("databasesize")
            || s.contains("database_size")
            || s.contains("databaseadjustments")
    }

    fn is_game_mode_hint(s: &str) -> bool {
        s.contains("gamemode")
            || s.contains("game_mode")
            || s.contains("worldmode")
            || s.contains("career_mode")
    }

    fn is_start_date_hint(s: &str) -> bool {
        s.contains("startdate") || s.contains("start_date") || s.contains("gamedate")
    }

    fn is_database_size_label(label: &str) -> bool {
        matches!(
            label.trim().to_lowercase().as_str(),
            "small"
                | "medium"
                | "large"
                | "custom"
                | "pequena"
                | "média"
                | "media"
                | "grande"
                | "personalizada"
                | "base de dados pequena"
                | "base de dados média"
                | "base de dados media"
                | "base de dados grande"
                | "base de dados personalizada"
        )
    }

    fn is_game_mode_label(label: &str) -> bool {
        matches!(
            label.trim().to_lowercase().as_str(),
            "original"
                | "real world"
                | "mundo real"
                | "your world"
                | "o teu mundo"
                | "o seu mundo"
                | "universo paralelo"
        )
    }

    fn is_database_version_label(label: &str) -> bool {
        if is_database_size_label(label) {
            return false;
        }
        let lower = label.trim().to_lowercase();
        lower.contains("27.")
            || lower.contains("football manager")
            || lower.contains("official")
            || lower.contains("default")
            || lower.contains("padrão")
            || lower.contains("padrao")
            || lower.contains("oficial")
            || lower.contains(".fmf")
    }

    fn is_start_date_label(label: &str) -> bool {
        label
            .split(|c: char| !c.is_ascii_digit())
            .any(|part| part.len() == 4 && part.starts_with("20"))
    }

    fn own_hints(el: &Element, binding_item: Option<&Value>) -> Vec<String> {
        let mut hints = Vec::new();
        if let Some(name) = el.name.as_deref() {
            hints.push(name.to_lowercase());
        }
        if let Some(item) = binding_item {
            for ev in binding_item_events(item) {
                hints.push(ev.to_lowercase());
            }
        }
        hints
    }

    fn ancestor_hints(el: &Element) -> Vec<String> {
        el.ancestors.iter().map(|a| a.to_lowercase()).collect()
    }

    fn classify_by_explicit_hints(hints: &[String]) -> Option<&'static str> {
        if hints.iter().any(|h| is_database_version_hint(h)) {
            return Some("database_version");
        }
        if hints.iter().any(|h| is_database_size_hint(h)) {
            return Some("database_size");
        }
        if hints.iter().any(|h| is_game_mode_hint(h)) {
            return Some("game_mode");
        }
        if hints.iter().any(|h| is_start_date_hint(h)) {
            return Some("start_date");
        }
        None
    }

    fn has_game_mode_hint(el: &Element, binding_item: Option<&Value>) -> bool {
        own_hints(el, binding_item)
            .iter()
            .chain(ancestor_hints(el).iter())
            .any(|h| is_game_mode_hint(h))
    }

    fn is_game_mode_control(el: &Element, label: &str, binding_item: Option<&Value>) -> bool {
        has_game_mode_hint(el, binding_item) || is_game_mode_label(label)
    }

    pub(super) fn classify_setup_dropdown(
        el: &Element,
        label: &str,
        binding_item: Option<&Value>,
    ) -> Option<&'static str> {
        let own = own_hints(el, binding_item);
        if let Some(role) = classify_by_explicit_hints(&own) {
            return Some(role);
        }
        let ancestors = ancestor_hints(el);
        if let Some(role) = classify_by_explicit_hints(&ancestors) {
            return Some(role);
        }

        if is_database_size_label(label) {
            return Some("database_size");
        }
        if is_database_version_label(label) {
            return Some("database_version");
        }
        if is_game_mode_label(label) {
            return Some("game_mode");
        }
        if is_start_date_label(label) {
            return Some("start_date");
        }

        if own
            .iter()
            .chain(ancestors.iter())
            .any(|h| h.contains("database"))
        {
            return Some("database_size");
        }
        None
    }

    fn find_advanced_start_button(
        buttons: &[Element],
        binding_items: &[Value],
    ) -> Option<(Element, Option<String>)> {
        let item_for = |path: &str| {
            binding_items
                .iter()
                .find(|item| item.get("path").and_then(Value::as_str) == Some(path))
        };
        for want_event in ["EventFmxCreateGame", "EventFmxConfirmDatabase"] {
            if let Some(btn) = buttons.iter().find(|btn| {
                btn.shown
                    && item_for(&btn.path).is_some_and(|item| {
                        binding_item_events(item)
                            .iter()
                            .any(|ev| ev.eq_ignore_ascii_case(want_event))
                    })
            }) {
                return Some((btn.clone(), Some(want_event.to_owned())));
            }
        }
        if let Some(btn) = buttons.iter().find(|btn| {
            btn.shown
                && (btn.under("LoadDatabaseButton")
                    || btn.name.as_deref() == Some("confirm-buttons-button-primary-default")
                    || btn.name.as_deref() == Some(GAME_START_BUTTON)
                    || btn.under(GAME_START_BUTTON))
        }) {
            return Some((btn.clone(), None));
        }
        buttons
            .iter()
            .find(|btn| {
                btn.shown
                    && btn.name.as_deref() == Some(NEXT_BUTTON)
                    && !btn.under(START_CAREER_ANCESTOR)
            })
            .map(|btn| (btn.clone(), None))
    }

    struct AdvancedSetupSnapshot {
        nations: Vec<SetupToggle>,
        options: Vec<SetupToggle>,
        game_mode_controls: Vec<SetupToggle>,
        dropdowns: Vec<(Option<&'static str>, Element, String)>,
        start_button: Option<(Element, Option<String>)>,
        /// Bound `SelectedDatabaseSizeAllowCustom.DisplayValue` when exposed by FM 27.
        bound_db_size: Option<String>,
        /// Secondary player-count text shown inside `DatabaseAdjustments`.
        total_players: Option<String>,
        /// Current mode shown on the `TransferModeSummary` tile (`Original`, `Mundo Real`, …).
        transfer_mode_summary: Option<String>,
        transfer_mode_tile: Option<Element>,
        advanced_settings_tile: Option<Element>,
        add_nations_button: Option<Element>,
    }

    /// Read the active database size display value from FM 27's `SetupGame` bound record
    /// (`SelectedDatabaseSizeAllowCustom.DisplayValue`). Returns `Ok(None)` when absent or on
    /// older bridges / unit tests.
    fn read_selected_database_size() -> Result<Option<String>, ToolError> {
        let Some(reply) =
            bridge::ui_bound_records_limit(Some("SelectedDatabaseSize"), &[], Some(10))?
        else {
            return Ok(None);
        };
        let Some(records) = reply.get("records").and_then(Value::as_array) else {
            return Ok(None);
        };
        for rec in records {
            if let Some(display) = rec
                .get("record")
                .and_then(|r| r.get("DisplayValue"))
                .and_then(Value::as_str)
            {
                let trimmed = display.trim();
                if !trimmed.is_empty() {
                    return Ok(Some(trimmed.to_owned()));
                }
            }
            let Some(values) = rec.get("values").and_then(Value::as_object) else {
                continue;
            };
            for val in values.values() {
                if let Some(display) = val.get("DisplayValue").and_then(Value::as_str) {
                    let trimmed = display.trim();
                    if !trimmed.is_empty() {
                        return Ok(Some(trimmed.to_owned()));
                    }
                }
            }
        }
        Ok(None)
    }

    fn read_total_players() -> Result<Option<String>, ToolError> {
        let texts = shown(json!({ "name": "secondary", "limit": 10 }))?;
        Ok(texts
            .into_iter()
            .find(|el| el.under("DatabaseAdjustments"))
            .and_then(|el| plain(&el)))
    }

    /// Walk up `levels` parent hops along a `/` path.
    fn ancestor_path(path: &str, levels: usize) -> String {
        let mut cur = path;
        for _ in 0..levels {
            cur = parent(cur);
        }
        cur.to_owned()
    }

    fn close_top_card(card_panel: &str) -> Result<(), ToolError> {
        let closes = shown(json!({ "name": "close-button", "limit": 10 }))?;
        if let Some(close) = closes.last() {
            press(close)?;
            let _ = poll_for(MENU_TRIES, || Ok((!panel_open(card_panel)?).then_some(())))?;
        }
        Ok(())
    }

    /// Visible loaded nations in FM 27's `NationsTableGameCreation` (`StreamedTable`), pairing
    /// each `NationLink` `primary-text` with its same-row `AddRemoveOptionsCell` remove button.
    fn visible_table_nations(buttons: &[Element]) -> Result<Vec<SetupToggle>, ToolError> {
        let nation_texts: Vec<Element> = shown(json!({ "name": "primary-text", "limit": 60 }))?
            .into_iter()
            .filter(|el| el.under("NationLink") && el.under("AddRemoveNationsCell"))
            .collect();
        if nation_texts.is_empty() {
            return Ok(Vec::new());
        }
        let remove_btns: Vec<&Element> = buttons
            .iter()
            .filter(|btn| {
                btn.shown
                    && btn.name.as_deref() == Some("buttons-controls-pc-default")
                    && btn.under("AddRemoveOptionsCell")
            })
            .collect();
        let mut out = Vec::new();
        for (idx, txt) in nation_texts.iter().enumerate() {
            let Some(label) = plain(txt) else {
                continue;
            };
            // Match remove button sharing the longest row prefix (row container `.../2/0/0/<row>`),
            // falling back to DOM row order when lengths match.
            let row_prefix = ancestor_path(&txt.path, 8);
            let remove_el = remove_btns
                .iter()
                .find(|btn| btn.path.starts_with(&format!("{row_prefix}/")))
                .or_else(|| remove_btns.get(idx))
                .copied();
            // A nation listed on one league tab but active only on the other shows "None" as its
            // league and a disabled remove button: it is not selected on this tab.
            let selected = remove_el.is_none_or(|btn| btn.enabled);
            let el = remove_el.cloned().unwrap_or_else(|| txt.clone());
            out.push(SetupToggle {
                label,
                selected,
                element: el,
                event: Some("EventDeselectNation".to_owned()),
            });
        }
        Ok(out)
    }

    /// Scroll view path for FM 27's `NationsTableGameCreation` `StreamedTable`.
    fn nations_table_scroll_container() -> Result<Option<String>, ToolError> {
        if let Some(sv) = find(json!({ "type": "SIScrollView", "limit": 60 }))?
            .into_iter()
            .find(|v| v.under("NationsTableGameCreation") && !v.under("ScrollView_Headers"))
        {
            return Ok(Some(sv.path));
        }
        let viewports = shown(json!({ "name": "unity-content-viewport", "limit": 30 }))?;
        Ok(viewports
            .into_iter()
            .find(|v| v.under("NationsTableGameCreation") && !v.under("ScrollView_Headers"))
            .map(|v| parent(parent(&v.path)).to_owned()))
    }

    /// Scan all loaded nations in `NationsTableGameCreation` (scrolling through the virtualised
    /// table and then returning to the top so subsequent operations start cleanly).
    fn read_all_table_nations() -> Result<Vec<SetupToggle>, ToolError> {
        Ok(scan_table(false)?.0)
    }

    /// The nations table's rows, and each nation's league as `(nation, league)`.
    type TableScan = (Vec<SetupToggle>, Vec<(String, String)>);

    /// [`read_all_table_nations`] with each nation's league, read on the same scroll page.
    fn read_all_table_rows() -> Result<TableScan, ToolError> {
        scan_table(true)
    }

    /// Every nation row from the table's top: the scroll view is reset to 0 first, as the table
    /// keeps the offset of the last scan (or of the other league tab), and again at the end.
    fn scan_table(with_leagues: bool) -> Result<TableScan, ToolError> {
        let scroll_path = nations_table_scroll_container()?;
        if let Some(path) = scroll_path.as_deref() {
            let _ = bridge::ui_set_value(path, json!(0.0));
            pause();
        }
        let page = || -> Result<TableScan, ToolError> {
            let buttons = shown(json!({ "type": "SIButton", "limit": 120 }))?;
            let nations = visible_table_nations(&buttons)?;
            let leagues = if with_leagues {
                visible_row_leagues()?
            } else {
                Vec::new()
            };
            Ok((nations, leagues))
        };
        let (mut seen, mut leagues) = page()?;
        let Some(scroll_path) = scroll_path.filter(|_| !seen.is_empty()) else {
            return Ok((seen, leagues));
        };
        let mut offset = 0.0_f64;
        for _ in 0..16 {
            offset += 240.0;
            let _ = bridge::ui_set_value(&scroll_path, json!(offset));
            pause();
            let (nations, page_leagues) = page()?;
            let mut added_any = false;
            for entry in nations {
                if !seen
                    .iter()
                    .any(|s| s.label.eq_ignore_ascii_case(&entry.label))
                {
                    seen.push(entry);
                    added_any = true;
                }
            }
            for (nation, league) in page_leagues {
                if !leagues.iter().any(|(n, _)| n.eq_ignore_ascii_case(&nation)) {
                    leagues.push((nation, league));
                }
            }
            if !added_any {
                break;
            }
        }
        let _ = bridge::ui_set_value(&scroll_path, json!(0.0));
        pause();
        Ok((seen, leagues))
    }

    /// The league tab buttons above FM 27's nations table ("Ligas Masculinas" / "Men's Leagues"
    /// and "Ligas Femininas" / "Women's Leagues"), by their template names, men's first. Each tab
    /// keeps its own table: a nation active only in women's leagues still lists on the men's tab,
    /// with "None" as its league and a disabled remove button.
    fn league_tabs() -> Result<Vec<(&'static str, Element)>, ToolError> {
        let buttons = shown(json!({ "type": "SIButton", "limit": 120 }))?;
        let mut tabs = Vec::new();
        for (gender, anchor) in LEAGUE_TABS {
            if let Some(button) = buttons.iter().find(|b| b.under(anchor)) {
                tabs.push((gender, button.clone()));
            }
        }
        Ok(tabs)
    }

    fn is_active_tab(button: &Element) -> bool {
        button.classes.iter().any(|c| c == ACTIVE_TAB_CLASS) || button.is_active_segment()
    }

    /// The league tab showing now, when the screen has league tabs.
    fn active_league_tab() -> Result<Option<&'static str>, ToolError> {
        Ok(league_tabs()?
            .into_iter()
            .find(|(_, button)| is_active_tab(button))
            .map(|(gender, _)| gender))
    }

    /// Show the `gender` league tab and wait for the game to mark it active.
    fn show_league_tab(gender: &str) -> Result<(), ToolError> {
        let tabs = league_tabs()?;
        let Some((_, button)) = tabs.iter().find(|(g, _)| *g == gender) else {
            return Err(not_confirmed(
                "league_tab",
                format!("the advanced setup screen has no {gender}'s leagues tab"),
            ));
        };
        if is_active_tab(button) {
            return Ok(());
        }
        press(button)?;
        pause();
        wait_for("league_tab", "the league tab switching", || {
            Ok(league_tabs()?
                .into_iter()
                .any(|(g, b)| g == gender && is_active_tab(&b))
                .then_some(()))
        })?;
        pause();
        Ok(())
    }

    /// The league each visible nation row plays, from its `AddRemoveLeagueRuleGroupCell` dropdown.
    fn visible_row_leagues() -> Result<Vec<(String, String)>, ToolError> {
        let nation_texts: Vec<Element> = shown(json!({ "name": "primary-text", "limit": 60 }))?
            .into_iter()
            .filter(|el| el.under("NationLink") && el.under("AddRemoveNationsCell"))
            .collect();
        let league_dropdowns: Vec<Element> = shown(json!({ "type": "SIDropdown", "limit": 60 }))?
            .into_iter()
            .filter(|dd| dd.under("AddRemoveLeagueRuleGroupCell"))
            .collect();
        let league_labels = labels(&league_dropdowns)?;
        let mut out = Vec::new();
        for txt in &nation_texts {
            let Some(nation) = plain(txt) else {
                continue;
            };
            let row_prefix = format!("{}/", ancestor_path(&txt.path, 8));
            if let Some(league) = league_dropdowns
                .iter()
                .zip(&league_labels)
                .find(|(dd, _)| dd.path.starts_with(&row_prefix))
                .and_then(|(_, label)| label.as_deref().map(strip_markup))
            {
                out.push((nation, league));
            }
        }
        Ok(out)
    }

    /// One nation row of one league tab.
    #[derive(Clone, Debug)]
    pub(super) struct LeagueRow {
        pub(super) gender: &'static str,
        pub(super) nation: String,
        pub(super) league: Option<String>,
        /// Whether the row's remove button is enabled: the nation has leagues on this tab.
        pub(super) active: bool,
    }

    /// Every nation row of every league tab, returning to the tab that was showing.
    pub(super) fn read_league_rows() -> Result<Vec<LeagueRow>, ToolError> {
        let tabs = league_tabs()?;
        if tabs.is_empty() {
            return Ok(Vec::new());
        }
        let original = active_league_tab()?;
        let mut rows = Vec::new();
        for (gender, _) in &tabs {
            show_league_tab(gender)?;
            let (toggles, leagues) = read_all_table_rows()?;
            for toggle in toggles {
                let league = leagues
                    .iter()
                    .find(|(nation, _)| nation.eq_ignore_ascii_case(&toggle.label))
                    .map(|(_, league)| league.clone());
                rows.push(LeagueRow {
                    gender,
                    nation: toggle.label,
                    league,
                    active: toggle.selected,
                });
            }
        }
        if let Some(gender) = original {
            show_league_tab(gender)?;
        }
        Ok(rows)
    }

    /// The nations with leagues on at least one tab, in first-seen order.
    pub(super) fn active_nations(rows: &[LeagueRow]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for row in rows.iter().filter(|r| r.active) {
            if !out.iter().any(|n| n.eq_ignore_ascii_case(&row.nation)) {
                out.push(row.nation.clone());
            }
        }
        out
    }

    /// The wanted `nations` that no league tab plays yet, which the add-nations modal must add.
    /// The table's buttons only remove (`EventDeselectNation`), and a nation active only on the
    /// other tab lists with a disabled one, so the table is read, never pressed, to add.
    pub(super) fn nations_to_add(rows: &[LeagueRow], nations: &[String]) -> Vec<String> {
        let active = active_nations(rows);
        nations
            .iter()
            .filter(|want| {
                let candidates = matching_candidates(want, &[]);
                let exact = active
                    .iter()
                    .any(|n| candidates.contains(&n.trim().to_lowercase()));
                let partial = || {
                    active.iter().any(|n| {
                        let n = n.trim().to_lowercase();
                        candidates.iter().any(|c| n.contains(c.as_str()))
                    })
                };
                !(exact || partial())
            })
            .cloned()
            .collect()
    }

    /// `{men: [{nation, league, active}], women: [...]}`, or null on a screen without league tabs.
    pub(super) fn league_rows_json(rows: &[LeagueRow]) -> Value {
        if rows.is_empty() {
            return Value::Null;
        }
        let mut by_gender = Map::new();
        for (gender, _) in LEAGUE_TABS {
            let list: Vec<Value> = rows
                .iter()
                .filter(|r| r.gender == gender)
                .map(|r| {
                    json!({
                        "nation": r.nation,
                        "league": r.league,
                        "active": r.active,
                    })
                })
                .collect();
            by_gender.insert(gender.to_owned(), Value::Array(list));
        }
        Value::Object(by_gender)
    }

    /// What became of one nation on the league tab showing.
    enum TableRemoval {
        Removed(String),
        Disabled(String),
        Missing,
    }

    /// Remove `want`'s leagues on each tab of `genders` where they are active (all of the
    /// screen's tabs when it has none of them, as on older layouts). Pressing the remove button on
    /// one tab drops only that tab's leagues while the other tab still has some, and the whole
    /// nation once it has none left. Returns `(nation, genders removed)`.
    pub(super) fn remove_nation_leagues(
        want: &str,
        genders: &[&'static str],
        available: &[String],
    ) -> Result<(String, Vec<&'static str>), ToolError> {
        let tabs: Vec<&'static str> = league_tabs()?.into_iter().map(|(g, _)| g).collect();
        let original = active_league_tab()?;
        let targets: Vec<Option<&'static str>> = if tabs.is_empty() {
            vec![None]
        } else {
            genders
                .iter()
                .filter(|g| tabs.contains(g))
                .map(|g| Some(*g))
                .collect()
        };
        let mut removed_label: Option<String> = None;
        let mut removed_on: Vec<&'static str> = Vec::new();
        let mut disabled: Vec<(String, &'static str)> = Vec::new();
        let mut late_disabled: Vec<&'static str> = Vec::new();
        for target in &targets {
            if let Some(gender) = target {
                show_league_tab(gender)?;
            }
            match remove_nation_from_table(want)? {
                TableRemoval::Removed(label) => {
                    removed_label.get_or_insert(label);
                    if let Some(gender) = target {
                        removed_on.push(gender);
                    }
                }
                TableRemoval::Disabled(label) => {
                    let tab = target.unwrap_or("current");
                    if removed_label.is_some() {
                        late_disabled.push(tab);
                    }
                    disabled.push((label, tab));
                }
                TableRemoval::Missing => {}
            }
        }
        if let Some(gender) = original
            && tabs.contains(&gender)
        {
            show_league_tab(gender)?;
        }
        if let Some(label) = removed_label {
            // A tab refused after another removed: the nation still plays there, so it is not
            // deselected. A refusal before the first removal is the tab it never played on.
            if !late_disabled.is_empty() {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!(
                        "nation {label:?} lost its {} leagues but its remove button stayed disabled on the {} tab(s): it is still playable there",
                        removed_on.join(" and "),
                        late_disabled.join(" and ")
                    ),
                    "Call game_new_career_advanced with confirm false to read the leagues field, then remove the remaining tab's leagues by hand with game_ui_press, or keep the nation.",
                )
                .with_details(json!({
                    "nation": label,
                    "removed": removed_on,
                    "tabs": late_disabled,
                })));
            }
            return Ok((label, removed_on));
        }
        if let Some((label, _)) = disabled.first() {
            let tabs_named: Vec<&str> = disabled.iter().map(|(_, g)| *g).collect();
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!(
                    "nation control {label:?} cannot be removed: it has no active leagues on the {} tab(s), or it is the last playable nation",
                    tabs_named.join(" and ")
                ),
                "Read the leagues field of a dry run: a nation shows active only on the tab whose leagues it plays. Keep at least one playable nation.",
            )
            .with_details(json!({ "nation": label, "tabs": tabs_named })));
        }
        let step = match genders {
            [MENS] => "deselect_mens_leagues",
            [WOMENS] => "deselect_womens_leagues",
            _ => "deselect_nations",
        };
        Err(invalid_choice(step, want, available))
    }

    fn read_advanced_setup_state() -> Result<AdvancedSetupSnapshot, ToolError> {
        let buttons = shown(json!({ "type": "SIButton", "limit": 120 }))?;
        let toggles = shown(json!({ "type": "Toggle", "limit": 120 }))?;
        let radios = shown(json!({ "type": "SIRadioButton", "limit": 120 }))?;
        let checkboxes = shown(json!({ "name": CHECKBOX, "limit": 120 }))?;
        // Skip per-nation row dropdowns (Rulegroup / Playable-ViewOnly) and GameSetup presets.
        let dropdowns_raw: Vec<Element> = shown(json!({ "type": "SIDropdown", "limit": 40 }))?
            .into_iter()
            .filter(|dd| {
                !dd.under("AddRemoveLeagueRuleGroupCell")
                    && !dd.under("AddRemoveSettingsCell")
                    && !dd.under("GameSetup")
            })
            .collect();

        let transfer_mode_tile = buttons
            .iter()
            .find(|b| {
                b.shown
                    && b.name.as_deref() == Some("layout-tile-interaction-button")
                    && b.under("TransferModeSummary")
            })
            .cloned();
        let advanced_settings_tile = buttons
            .iter()
            .find(|b| {
                b.shown
                    && b.name.as_deref() == Some("layout-tile-interaction-button")
                    && b.under("AdvancedSettingsSummary")
            })
            .cloned();
        let add_nations_button = buttons
            .iter()
            .find(|b| {
                b.shown
                    && b.name.as_deref() == Some("button-primary-trailing-icon-label")
                    && b.under("AdvancedStartLeague")
            })
            .cloned();

        let transfer_mode_summary = if transfer_mode_tile.is_some() {
            shown(json!({ "type": "SIText", "limit": 120 }))?
                .into_iter()
                .find(|t| {
                    t.under("TransferModeSummary")
                        && t.under("main-container")
                        && t.name.as_deref() == Some("text")
                        && plain(t).is_some()
                })
                .and_then(|t| plain(&t))
        } else {
            None
        };

        let mut binding_paths: Vec<String> = Vec::new();
        for el in buttons
            .iter()
            .chain(&toggles)
            .chain(&radios)
            .chain(&checkboxes)
            .chain(&dropdowns_raw)
        {
            if !binding_paths.iter().any(|p| p == &el.path) {
                binding_paths.push(el.path.clone());
            }
        }
        let binding_items = ui_bindings_batched(&binding_paths)?.unwrap_or_default();
        let item_for = |path: &str| {
            binding_items
                .iter()
                .find(|item| item.get("path").and_then(Value::as_str) == Some(path))
        };

        let start_button = find_advanced_start_button(&buttons, &binding_items);
        let start_path = start_button.as_ref().map(|(btn, _)| btn.path.as_str());

        let mut toggle_candidates: Vec<Element> = Vec::new();
        for el in toggles.into_iter().chain(radios).chain(checkboxes) {
            if !toggle_candidates.iter().any(|seen| seen.path == el.path) {
                toggle_candidates.push(el);
            }
        }
        let mut extra_buttons: Vec<Element> = Vec::new();
        for btn in &buttons {
            let b_item = item_for(&btn.path);
            let is_nation_btn = b_item.is_some_and(|item| {
                binding_item_events(item).iter().any(|ev| {
                    ev.eq_ignore_ascii_case("EventSelectNation")
                        || ev.eq_ignore_ascii_case("EventDeselectNation")
                })
            });
            let is_mode_btn =
                start_path != Some(btn.path.as_str()) && has_game_mode_hint(btn, b_item);
            if (is_nation_btn || is_mode_btn)
                && !toggle_candidates.iter().any(|seen| seen.path == btn.path)
            {
                toggle_candidates.push(btn.clone());
            } else if start_path != Some(btn.path.as_str())
                && !toggle_candidates.iter().any(|seen| seen.path == btn.path)
                && !btn.under("TransferModeSummary")
                && !btn.under("AdvancedSettingsSummary")
                && !btn.under("PreferencesFMMenu")
                && !btn.under("ContinueFlow")
                && !btn.under("AddRemoveOptionsCell")
                && !btn.under("CancelButton")
            {
                extra_buttons.push(btn.clone());
            }
        }

        let toggle_labels = labels(&toggle_candidates)?;
        let mut nations = Vec::new();
        let mut options = Vec::new();
        let mut game_mode_controls = Vec::new();
        for (el, lbl) in toggle_candidates.into_iter().zip(toggle_labels) {
            let label = lbl
                .map(|t| strip_markup(&t))
                .or_else(|| plain(&el))
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            let b_item = item_for(&el.path);
            let nation_event = b_item.and_then(|item| {
                binding_item_events(item).into_iter().find(|ev| {
                    ev.eq_ignore_ascii_case("EventSelectNation")
                        || ev.eq_ignore_ascii_case("EventDeselectNation")
                })
            });
            let selected = match nation_event.as_deref() {
                Some(ev) if ev.eq_ignore_ascii_case("EventDeselectNation") => true,
                Some(ev) if ev.eq_ignore_ascii_case("EventSelectNation") => false,
                _ => el.value.as_deref() == Some("true") || el.is_active_segment(),
            };
            let entry = SetupToggle {
                label: label.clone(),
                selected,
                element: el.clone(),
                event: nation_event,
            };
            if is_nation_control(&el, b_item) {
                nations.push(entry);
            } else if is_game_mode_control(&el, &label, b_item) {
                game_mode_controls.push(entry);
            } else {
                options.push(entry);
            }
        }

        if nations.is_empty() {
            nations = read_all_table_nations()?;
        }

        if !extra_buttons.is_empty() {
            let btn_labels = labels(&extra_buttons)?;
            for (btn, lbl) in extra_buttons.into_iter().zip(btn_labels) {
                let label = lbl
                    .map(|t| strip_markup(&t))
                    .or_else(|| plain(&btn))
                    .unwrap_or_default();
                if label.is_empty() || !is_game_mode_label(&label) {
                    continue;
                }
                let selected = btn.value.as_deref() == Some("true") || btn.is_active_segment();
                game_mode_controls.push(SetupToggle {
                    label,
                    selected,
                    element: btn,
                    event: None,
                });
            }
        }

        let bound_db_size = read_selected_database_size()?;
        let total_players = read_total_players()?;

        let dd_labels = labels(&dropdowns_raw)?;
        let dropdowns = dropdowns_raw
            .into_iter()
            .zip(dd_labels)
            .map(|(el, lbl)| {
                let raw_label = lbl.map(|t| strip_markup(&t)).unwrap_or_default();
                let role = classify_setup_dropdown(&el, &raw_label, item_for(&el.path));
                let label = if role == Some("database_size") {
                    bound_db_size.clone().unwrap_or(raw_label)
                } else {
                    raw_label
                };
                (role, el, label)
            })
            .collect();

        Ok(AdvancedSetupSnapshot {
            nations,
            options,
            game_mode_controls,
            dropdowns,
            start_button,
            bound_db_size,
            total_players,
            transfer_mode_summary,
            transfer_mode_tile,
            advanced_settings_tile,
            add_nations_button,
        })
    }

    fn matching_candidates(want: &str, aliases: &[&str]) -> Vec<String> {
        let mut out = Vec::with_capacity(1 + aliases.len());
        let primary = want.trim().to_lowercase();
        if !primary.is_empty() {
            out.push(primary);
        }
        for alias in aliases {
            let norm = alias.trim().to_lowercase();
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
        out
    }

    fn find_toggle_match<'a>(
        controls: &'a [SetupToggle],
        want: &str,
        aliases: &[&str],
    ) -> Option<&'a SetupToggle> {
        let candidates = matching_candidates(want, aliases);
        for cand in &candidates {
            if let Some(ctrl) = controls
                .iter()
                .find(|c| c.label.trim().to_lowercase() == *cand)
            {
                return Some(ctrl);
            }
        }
        for cand in &candidates {
            if let Some(ctrl) = controls
                .iter()
                .find(|c| c.label.trim().to_lowercase().contains(cand.as_str()))
            {
                return Some(ctrl);
            }
        }
        None
    }

    fn option_position_with_aliases(
        options: &[String],
        want: &str,
        aliases: &[&str],
    ) -> Option<usize> {
        let candidates = matching_candidates(want, aliases);
        for cand in &candidates {
            if let Some(idx) = options
                .iter()
                .position(|opt| opt.trim().to_lowercase() == *cand)
            {
                return Some(idx);
            }
        }
        for cand in &candidates {
            if let Some(idx) = options
                .iter()
                .position(|opt| opt.trim().to_lowercase().contains(cand.as_str()))
            {
                return Some(idx);
            }
        }
        None
    }

    fn select_setup_dropdown(
        step: &str,
        dropdown: &Element,
        before: &str,
        want: &str,
        aliases: &[&str],
    ) -> Result<(String, bool), ToolError> {
        let candidates = matching_candidates(want, aliases);
        let before_norm = before.trim().to_lowercase();
        if candidates.contains(&before_norm)
            || candidates
                .iter()
                .any(|c| before_norm.contains(c.as_str()) && is_database_size_label(&before_norm))
        {
            return Ok((before.to_owned(), false));
        }
        if !dropdown.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                format!("{step}: the dropdown is currently disabled"),
                "Check that the Advanced Setup screen has finished loading.",
            ));
        }
        let list = open_list(step, || press(dropdown))?;
        let (rows, options) = list_rows(&list)?;
        let Some(idx) = option_position_with_aliases(&options, want, aliases) else {
            let keep = position(&options, before)
                .and_then(|i| rows.get(i))
                .or_else(|| rows.iter().find(|r| r.enabled));
            if let Some(fallback) = keep {
                let _ = press(fallback);
            }
            return Err(invalid_choice(step, want, &options));
        };
        let chosen = options[idx].clone();
        press(&rows[idx])?;
        pause();
        let chosen_norm = chosen.trim().to_lowercase();
        let is_db_adjustments = step == "database_size" && dropdown.under("DatabaseAdjustments");
        let _ = read_until(
            READ_BACK_TRIES,
            || {
                if is_db_adjustments && let Some(bound) = read_selected_database_size()? {
                    return Ok(bound);
                }
                Ok(labels(std::slice::from_ref(dropdown))?
                    .pop()
                    .flatten()
                    .map(|t| strip_markup(&t))
                    .unwrap_or_default())
            },
            |after: &String| {
                let norm = after.trim().to_lowercase();
                norm == chosen_norm || candidates.iter().any(|c| norm.contains(c.as_str()))
            },
        )?;
        Ok((chosen, true))
    }

    /// Read the active database version button label on `GameCreationStartJourneyScreen`, and if
    /// `want_version` is requested (with `confirm == true`), open `DatabaseSelectionCard`, choose
    /// the requested version dropdown entry, and confirm.
    fn handle_start_journey_database_version(
        journey_buttons: &[Element],
        want_version: Option<&str>,
        confirm: bool,
    ) -> Result<(Option<String>, bool), ToolError> {
        let Some(db_btn) = journey_buttons
            .iter()
            .find(|b| b.shown && b.under("DatabaseSelectCardOrDropdown"))
        else {
            return Ok((None, false));
        };
        let current = shown(json!({ "type": "SIText", "under": db_btn.path, "limit": 8 }))?
            .into_iter()
            .filter_map(|t| plain(&t))
            .next_back();
        let Some(want) = want_version else {
            return Ok((current, false));
        };
        if !confirm {
            return Ok((current, false));
        }
        if current
            .as_deref()
            .is_some_and(|c| c.trim().eq_ignore_ascii_case(want.trim()))
        {
            return Ok((current, true));
        }
        press(db_btn)?;
        wait_for_panel("database_version", DATABASE_SELECTION_CARD)?;
        let dds: Vec<Element> = shown(json!({ "type": "SIDropdown", "limit": 10 }))?
            .into_iter()
            .filter(|d| d.under(DATABASE_SELECTION_CARD))
            .collect();
        let Some(dd) = dds.first() else {
            close_top_card(DATABASE_SELECTION_CARD)?;
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "no database version dropdown found inside DatabaseSelectionCard",
                "Check the database selection screen on GameCreationStartJourneyScreen.",
            ));
        };
        let before = labels(std::slice::from_ref(dd))?
            .pop()
            .flatten()
            .map(|t| strip_markup(&t))
            .unwrap_or_default();
        let res = select_setup_dropdown("database_version", dd, &before, want, &[]);
        match res {
            Ok((chosen, _)) => {
                let confirm_btn = shown(json!({ "name": "button-primary-label", "limit": 10 }))?
                    .into_iter()
                    .find(|b| b.under(DATABASE_SELECTION_CARD) && b.enabled);
                if let Some(btn) = confirm_btn {
                    press(&btn)?;
                    let _ = poll_for(MENU_TRIES, || {
                        Ok((!panel_open(DATABASE_SELECTION_CARD)?).then_some(()))
                    })?;
                } else {
                    close_top_card(DATABASE_SELECTION_CARD)?;
                }
                Ok((Some(chosen), true))
            }
            Err(err) => {
                let _ = close_top_card(DATABASE_SELECTION_CARD);
                Err(err)
            }
        }
    }

    fn panel_root_path(panel_name: &str) -> Result<Option<String>, ToolError> {
        Ok(shown(json!({ "name": panel_name, "limit": 5 }))?
            .into_iter()
            .next()
            .map(|el| el.path))
    }

    fn shown_in_panel(panel_name: &str, mut query: Value) -> Result<Vec<Element>, ToolError> {
        if let Some(root) = panel_root_path(panel_name)?
            && let Some(obj) = query.as_object_mut()
        {
            obj.insert("under".into(), json!(root));
            return shown(query);
        }
        Ok(shown(query)?
            .into_iter()
            .filter(|el| el.under(panel_name))
            .collect())
    }

    /// Select `want_mode` via FM 27's `TransferModeCard` popup (opened by pressing
    /// `transfer_mode_tile`), closing the card cleanly afterwards.
    fn select_game_mode_via_card(
        tile: &Element,
        want_mode: &str,
        aliases: &[&str],
    ) -> Result<String, ToolError> {
        press(tile)?;
        wait_for_panel("game_mode", TRANSFER_MODE_CARD)?;
        let radios = shown_in_panel(
            TRANSFER_MODE_CARD,
            json!({ "type": "SIRadioButton", "limit": 10 }),
        )?;
        let mut entries = Vec::new();
        for radio in radios {
            let label = shown(json!({ "type": "SIText", "under": radio.path, "limit": 6 }))?
                .into_iter()
                .filter_map(|t| plain(&t))
                .next()
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            entries.push(SetupToggle {
                label,
                selected: radio.value.as_deref() == Some("true"),
                element: radio,
                event: None,
            });
        }
        let available: Vec<String> = entries.iter().map(|e| e.label.clone()).collect();
        let chosen = match find_toggle_match(&entries, want_mode, aliases) {
            Some(ctrl) => {
                let label = ctrl.label.clone();
                if !ctrl.selected {
                    press(&ctrl.element)?;
                    pause();
                }
                Ok(label)
            }
            None => Err(invalid_choice("game_mode", want_mode, &available)),
        };
        let _ = close_top_card(TRANSFER_MODE_CARD);
        chosen
    }

    /// Toggle requested advanced options via FM 27's `AdvancedSettingsCard` popup (each
    /// `inputs-switch-toggle-default` `SICheckBox` sits 4 levels under its row container, whose
    /// `SIText` carries the option label).
    fn toggle_options_via_card(
        tile: &Element,
        want_options: &[String],
    ) -> Result<Vec<String>, ToolError> {
        press(tile)?;
        wait_for_panel("options", ADVANCED_SETTINGS_CARD)?;
        let cbs = shown_in_panel(
            ADVANCED_SETTINGS_CARD,
            json!({ "type": "SICheckBox", "limit": 30 }),
        )?;
        let mut entries = Vec::new();
        for cb in cbs {
            let row_path = ancestor_path(&cb.path, 4);
            let label = shown(json!({ "type": "SIText", "under": row_path, "limit": 5 }))?
                .into_iter()
                .filter_map(|t| plain(&t))
                .next()
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            entries.push(SetupToggle {
                label,
                selected: cb.value.as_deref() == Some("true"),
                element: cb,
                event: None,
            });
        }
        let available: Vec<String> = entries.iter().map(|e| e.label.clone()).collect();
        let mut toggled = Vec::new();
        for want in want_options {
            let Some(ctrl) = find_toggle_match(&entries, want, &[]) else {
                let _ = close_top_card(ADVANCED_SETTINGS_CARD);
                return Err(invalid_choice("options", want, &available));
            };
            if !ctrl.element.enabled {
                let _ = close_top_card(ADVANCED_SETTINGS_CARD);
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!("advanced setup option {:?} is disabled", ctrl.label),
                    "Inspect options from a dry-run call to see enabled options.",
                ));
            }
            press(&ctrl.element)?;
            pause();
            toggled.push(ctrl.label.clone());
        }
        let _ = close_top_card(ADVANCED_SETTINGS_CARD);
        Ok(toggled)
    }

    /// Add one or more nations via FM 27's `AddNationsModal`, scanning all continent tabs under
    /// `ContinentTabs` and confirming with `button-primary-label`.
    fn add_nations_via_modal(
        add_btn: &Element,
        want_nations: &[String],
    ) -> Result<Vec<String>, ToolError> {
        press(add_btn)?;
        wait_for_panel("nations", ADD_NATIONS_MODAL)?;

        let mut remaining: Vec<String> = want_nations.to_vec();
        let mut added: Vec<String> = Vec::new();
        let mut seen_labels: Vec<String> = Vec::new();

        let tabs: Vec<Element> = shown_in_panel(
            ADD_NATIONS_MODAL,
            json!({ "type": "SIRadioButton", "limit": 12 }),
        )?
        .into_iter()
        .filter(|r| r.under("ContinentTabs"))
        .collect();

        let tab_count = tabs.len().max(1);
        for tab_idx in 0..tab_count {
            if remaining.is_empty() {
                break;
            }
            if let Some(tab) = tabs.get(tab_idx) {
                press(tab)?;
                pause();
            }
            // Scan checkboxes in this continent tab (scrolling the modal scroll view if present).
            let scroll_path = shown_in_panel(
                ADD_NATIONS_MODAL,
                json!({ "type": "SIScrollView", "limit": 20 }),
            )?
            .into_iter()
            .next()
            .map(|v| v.path);
            if let Some(sp) = scroll_path.as_deref() {
                let _ = bridge::ui_set_value(sp, json!(0.0));
                pause();
            }
            let mut visited_in_tab: BTreeSet<String> = BTreeSet::new();
            let mut offset = 0.0_f64;
            for step in 0..16 {
                if step > 0 {
                    let Some(sp) = scroll_path.as_deref() else {
                        break;
                    };
                    offset += 360.0;
                    let _ = bridge::ui_set_value(sp, json!(offset));
                    pause();
                }
                let cbs =
                    shown_in_panel(ADD_NATIONS_MODAL, json!({ "name": CHECKBOX, "limit": 80 }))?;
                let mut new_in_page = false;
                for cb in cbs {
                    let row_path = ancestor_path(&cb.path, 2);
                    let label = shown(json!({ "type": "SIText", "under": row_path, "limit": 4 }))?
                        .into_iter()
                        .filter_map(|t| plain(&t))
                        .next()
                        .unwrap_or_default();
                    if label.is_empty() {
                        continue;
                    }
                    if visited_in_tab.insert(label.to_lowercase()) {
                        new_in_page = true;
                        if !seen_labels.iter().any(|s| s.eq_ignore_ascii_case(&label)) {
                            seen_labels.push(label.clone());
                        }
                    }
                    if let Some(pos) = remaining.iter().position(|want| {
                        let w = want.trim().to_lowercase();
                        let l = label.trim().to_lowercase();
                        l == w || l.contains(&w)
                    }) {
                        if cb.value.as_deref() != Some("true") {
                            press(&cb)?;
                            pause();
                        }
                        added.push(label);
                        remaining.remove(pos);
                    }
                }
                if !new_in_page || remaining.is_empty() {
                    break;
                }
            }
        }

        if !remaining.is_empty() {
            let cancel = shown_in_panel(
                ADD_NATIONS_MODAL,
                json!({ "name": "button-secondary-label", "limit": 10 }),
            )?
            .into_iter()
            .next();
            if let Some(btn) = cancel {
                let _ = press(&btn);
            } else {
                let _ = close_top_card(ADD_NATIONS_MODAL);
            }
            let _ = poll_for(MENU_TRIES, || {
                Ok((!panel_open(ADD_NATIONS_MODAL)?).then_some(()))
            });
            return Err(invalid_choice("nations", &remaining[0], &seen_labels));
        }

        let confirm_btn = shown_in_panel(
            ADD_NATIONS_MODAL,
            json!({ "name": "button-primary-label", "limit": 10 }),
        )?
        .into_iter()
        .find(|b| b.enabled);
        if let Some(btn) = confirm_btn {
            press(&btn)?;
        }
        let _ = poll_for(MENU_TRIES, || {
            Ok((!panel_open(ADD_NATIONS_MODAL)?).then_some(()))
        })?;
        Ok(added)
    }

    /// Remove one nation from FM 27's `NationsTableGameCreation` `StreamedTable`, scrolling the
    /// table to locate the row if it is not currently visible.
    fn remove_nation_from_table(want: &str) -> Result<TableRemoval, ToolError> {
        let scroll_path = nations_table_scroll_container()?;
        if let Some(sp) = scroll_path.as_deref() {
            let _ = bridge::ui_set_value(sp, json!(0.0));
            pause();
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut offset = 0.0_f64;
        for step in 0..16 {
            if step > 0 {
                let Some(sp) = scroll_path.as_deref() else {
                    break;
                };
                offset += 240.0;
                let _ = bridge::ui_set_value(sp, json!(offset));
                pause();
            }
            let btns = shown(json!({ "type": "SIButton", "limit": 120 }))?;
            let rows = visible_table_nations(&btns)?;
            if let Some(found) = find_toggle_match(&rows, want, &[]) {
                if !found.element.enabled {
                    return Ok(TableRemoval::Disabled(found.label.clone()));
                }
                let removed = found.label.clone();
                press(&found.element)?;
                pause();
                return Ok(TableRemoval::Removed(removed));
            }
            let mut new_row = false;
            for r in rows {
                if seen.insert(r.label.to_lowercase()) {
                    new_row = true;
                }
            }
            if !new_row {
                break;
            }
        }
        Ok(TableRemoval::Missing)
    }

    /// Select `start_date` on `GameStartDate`, supporting both flat dropdown rows (e.g. in tests)
    /// and FM 27's two-level cascading `ChildDropdown` (Nation -> Start Date options).
    fn select_start_date_dropdown(
        dropdown: &Element,
        before: &str,
        want: &str,
    ) -> Result<(String, bool), ToolError> {
        let before_norm = before.trim().to_lowercase();
        let want_norm = want.trim().to_lowercase();
        if !want_norm.is_empty() && before_norm == want_norm {
            return Ok((before.to_owned(), false));
        }
        if !dropdown.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "start_date: the dropdown is currently disabled",
                "Check that the Advanced Setup screen has finished loading.",
            ));
        }
        let list = open_list("start_date", || press(dropdown))?;
        let (rows, options) = list_rows(&list)?;

        let has_child = |row: &Element| -> Result<bool, ToolError> {
            Ok(!find(json!({ "name": CHILD_DROPDOWN, "under": row.path, "limit": 2 }))?.is_empty())
        };

        // Case 1: Direct match on top-level row (either flat date row or nation row with ChildDropdown).
        if let Some(idx) = option_position_with_aliases(&options, want, &[]) {
            let row = &rows[idx];
            if has_child(row)? {
                let child_list = open_child("start_date", row)?;
                let (child_rows, child_options) = list_rows(&child_list)?;
                if child_rows.is_empty() {
                    return Err(invalid_choice("start_date", want, &options));
                }
                let pick = option_position_with_aliases(&child_options, want, &[]).unwrap_or(0);
                let chosen = child_options[pick].clone();
                press(&child_rows[pick])?;
                pause();
                return Ok((chosen, true));
            }
            let chosen = options[idx].clone();
            press(row)?;
            pause();
            return Ok((chosen, true));
        }

        // Case 2: Cascading nation rows — scan each nation's ChildDropdown for a matching date.
        let mut all_child_options = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            if !has_child(row)? {
                continue;
            }
            let nation_label = options.get(idx).cloned().unwrap_or_default();
            let child_list = open_child("start_date", row)?;
            let (child_rows, child_options) = list_rows(&child_list)?;
            if let Some(c_idx) = option_position_with_aliases(&child_options, want, &[]) {
                let chosen = child_options[c_idx].clone();
                press(&child_rows[c_idx])?;
                pause();
                return Ok((chosen, true));
            }
            for opt in child_options {
                all_child_options.push(format!("{nation_label}: {opt}"));
            }
        }

        let all_opts = if all_child_options.is_empty() {
            options
        } else {
            all_child_options
        };
        if let Some(fallback) = rows.first() {
            let _ = press(fallback);
        }
        Err(invalid_choice("start_date", want, &all_opts))
    }

    fn dropdown_value(
        dropdowns: &[(Option<&'static str>, Element, String)],
        role: &str,
    ) -> Option<String> {
        dropdowns
            .iter()
            .find(|(r, _, _)| *r == Some(role))
            .map(|(_, _, label)| label.clone())
    }

    fn current_game_mode(snapshot: &AdvancedSetupSnapshot) -> Option<String> {
        dropdown_value(&snapshot.dropdowns, "game_mode")
            .or_else(|| {
                snapshot
                    .game_mode_controls
                    .iter()
                    .find(|c| c.selected)
                    .map(|c| c.label.clone())
            })
            .or_else(|| snapshot.transfer_mode_summary.clone())
    }

    fn dropdowns_to_json(dropdowns: &[(Option<&'static str>, Element, String)]) -> Vec<Value> {
        dropdowns
            .iter()
            .map(|(role, el, label)| {
                json!({
                    "role": role,
                    "value": label,
                    "label": label,
                    "enabled": el.enabled,
                    "path": el.path,
                })
            })
            .collect()
    }

    pub(super) fn run(arguments: &Value) -> ToolResult {
        let args = parse_advanced_args(arguments)?;

        let mut selected_profile_name: Option<String> = None;
        let mut start_journey_db_version: Option<String> = None;
        let mut db_version_applied_on_journey = false;
        let panel = if let Some(existing) = detect_advanced_setup_panel()? {
            existing
        } else {
            if !panel_open(START_JOURNEY)? {
                open_profiles()?;
                let profile_labels = shown(json!({ "name": PROFILE_FIRST_NAME }))?;
                if let Some(want) = args.profile.as_deref() {
                    let names: Vec<String> = profile_labels
                        .iter()
                        .filter_map(|label| label.text.clone())
                        .collect();
                    let matching: Vec<&Element> = profile_labels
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
                                format!(
                                    "{} profiles share the first name {want:?}",
                                    matching.len()
                                ),
                                "Select the profile with game_ui_press, then call game_new_career_advanced without profile.",
                            )
                            .with_details(json!({ "profiles": names })));
                        }
                    }
                }
                selected_profile_name = selected_profile(&profile_labels)?;
                if let (Some(want), Some(selected)) =
                    (args.profile.as_deref(), selected_profile_name.as_deref())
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
            }

            let journey_buttons = shown(json!({ "type": "SIButton", "limit": 64 }))?;
            let (journey_ver, applied_ver) = handle_start_journey_database_version(
                &journey_buttons,
                args.database_version.as_deref(),
                args.confirm,
            )?;
            start_journey_db_version = journey_ver;
            db_version_applied_on_journey = applied_ver;

            let journey_buttons = if applied_ver {
                shown(json!({ "type": "SIButton", "limit": 64 }))?
            } else {
                journey_buttons
            };
            let tile_contents = shown(json!({ "name": TILE_CONTENT, "limit": 20 }))?;
            let mut tile_paths: Vec<String> =
                journey_buttons.iter().map(|b| b.path.clone()).collect();
            for c in &tile_contents {
                if !tile_paths.iter().any(|p| p == &c.path) {
                    tile_paths.push(c.path.clone());
                }
            }
            let tile_bindings = ui_bindings_batched(&tile_paths)?.unwrap_or_default();
            let Some((tile, use_submit)) =
                select_advanced_tile(&journey_buttons, &tile_contents, &tile_bindings)
            else {
                return Err(not_confirmed(
                    "advanced_setup",
                    "the advanced setup tile is not on GameCreationStartJourneyScreen",
                ));
            };
            bridge::ui_press(&tile.path, None, use_submit)?;
            wait_tries(
                "advanced_setup",
                "the advanced setup screen loading",
                DATABASE_TRIES,
                detect_advanced_setup_panel,
            )?
        };

        let mut snapshot = read_advanced_setup_state()?;
        let league_rows = if snapshot.add_nations_button.is_some() {
            read_league_rows()?
        } else {
            Vec::new()
        };
        let selected_nations: Vec<String> = if league_rows.is_empty() {
            snapshot
                .nations
                .iter()
                .filter(|n| n.selected)
                .map(|n| n.label.clone())
                .collect()
        } else {
            active_nations(&league_rows)
        };
        let mut available_nations: Vec<String> =
            snapshot.nations.iter().map(|n| n.label.clone()).collect();
        for row in &league_rows {
            if !available_nations
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&row.nation))
            {
                available_nations.push(row.nation.clone());
            }
        }
        let current_db_version = dropdown_value(&snapshot.dropdowns, "database_version")
            .or_else(|| start_journey_db_version.clone());
        let current_mode = current_game_mode(&snapshot);
        let current_db_size = snapshot
            .bound_db_size
            .clone()
            .or_else(|| dropdown_value(&snapshot.dropdowns, "database_size"));
        let current_start_date = dropdown_value(&snapshot.dropdowns, "start_date");
        let options_json: Vec<Value> = snapshot
            .options
            .iter()
            .map(|o| {
                json!({
                    "label": o.label,
                    "checked": o.selected,
                    "enabled": o.element.enabled,
                    "path": o.element.path,
                })
            })
            .collect();
        let dropdowns_json = dropdowns_to_json(&snapshot.dropdowns);
        let can_start = snapshot
            .start_button
            .as_ref()
            .is_some_and(|(btn, _)| btn.enabled);

        if !args.confirm {
            return Ok(json!({
                "panel": panel,
                "profile": selected_profile_name,
                "selected_nations": selected_nations,
                "available_nations": available_nations,
                "leagues": league_rows_json(&league_rows),
                "database_version": current_db_version,
                "game_mode": current_mode,
                "database_size": current_db_size,
                "total_players": snapshot.total_players,
                "start_date": current_start_date,
                "options": options_json,
                "dropdowns": dropdowns_json,
                "can_start": can_start,
                "confirmed": false,
                "requested": {
                    "database_version": args.database_version,
                    "game_mode": args.game_mode,
                    "nations": args.nations,
                    "deselect_nations": args.deselect_nations,
                    "deselect_mens_leagues": args.deselect_mens_leagues,
                    "deselect_womens_leagues": args.deselect_womens_leagues,
                    "database_size": args.database_size,
                    "start_date": args.start_date,
                    "options": args.options,
                },
            }));
        }

        // 1. Apply game_mode (via dropdown, inline radio/tile controls, or FM 27 TransferModeCard).
        let mut applied_game_mode = current_mode;
        if let Some(want_mode) = args.game_mode.as_deref() {
            let aliases = canonical_game_mode_aliases(want_mode);
            if let Some((_, dd, before)) = snapshot
                .dropdowns
                .iter()
                .find(|(role, _, _)| *role == Some("game_mode"))
            {
                let (chosen, changed) =
                    select_setup_dropdown("game_mode", dd, before, want_mode, aliases)?;
                applied_game_mode = Some(chosen);
                if changed {
                    snapshot = read_advanced_setup_state()?;
                }
            } else if !snapshot.game_mode_controls.is_empty() {
                let mode_labels: Vec<String> = snapshot
                    .game_mode_controls
                    .iter()
                    .map(|c| c.label.clone())
                    .collect();
                let Some(ctrl) =
                    find_toggle_match(&snapshot.game_mode_controls, want_mode, aliases)
                else {
                    return Err(invalid_choice("game_mode", want_mode, &mode_labels));
                };
                if !ctrl.element.enabled {
                    return Err(ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!("game mode control {:?} is disabled", ctrl.label),
                        "Inspect game_mode controls from a dry-run call to see available modes.",
                    ));
                }
                let chosen = ctrl.label.clone();
                if !ctrl.selected {
                    press(&ctrl.element)?;
                    pause();
                    snapshot = read_advanced_setup_state()?;
                }
                applied_game_mode = Some(chosen);
            } else if let Some(tile) = snapshot.transfer_mode_tile.as_ref() {
                let candidates = matching_candidates(want_mode, aliases);
                let already_matches = applied_game_mode
                    .as_deref()
                    .is_some_and(|cur| candidates.contains(&cur.trim().to_lowercase()));
                if !already_matches {
                    let chosen = select_game_mode_via_card(tile, want_mode, aliases)?;
                    applied_game_mode = Some(chosen);
                    snapshot = read_advanced_setup_state()?;
                }
            } else {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "no game mode dropdown or option was found on the advanced setup screen",
                    "Inspect dropdowns from a dry-run call to see the available controls.",
                )
                .with_details(json!({ "dropdowns": dropdowns_to_json(&snapshot.dropdowns) })));
            }
        }

        // 2. Apply database_version (via dropdown if not already applied on StartJourney).
        let mut applied_db_version = dropdown_value(&snapshot.dropdowns, "database_version")
            .or_else(|| start_journey_db_version.clone());
        if let Some(want_ver) = args.database_version.as_deref()
            && !db_version_applied_on_journey
        {
            let Some((_, dd, before)) = snapshot
                .dropdowns
                .iter()
                .find(|(role, _, _)| *role == Some("database_version"))
            else {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "no database version dropdown was found on the advanced setup screen",
                    "On FM 27 database_version is chosen on GameCreationStartJourneyScreen before entering Advanced Setup.",
                )
                .with_details(json!({ "dropdowns": dropdowns_to_json(&snapshot.dropdowns) })));
            };
            let (chosen, changed) =
                select_setup_dropdown("database_version", dd, before, want_ver, &[])?;
            applied_db_version = Some(chosen);
            if changed {
                snapshot = read_advanced_setup_state()?;
            }
        }

        // 3. Apply database_size (using bilingual alias matching).
        let mut applied_db_size = snapshot
            .bound_db_size
            .clone()
            .or_else(|| dropdown_value(&snapshot.dropdowns, "database_size"));
        if let Some(want_db) = args.database_size.as_deref() {
            let Some((_, dd, before)) = snapshot
                .dropdowns
                .iter()
                .find(|(role, _, _)| *role == Some("database_size"))
            else {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "no database size dropdown was found on the advanced setup screen",
                    "Inspect dropdowns from a dry-run call to see the available controls.",
                )
                .with_details(json!({ "dropdowns": dropdowns_to_json(&snapshot.dropdowns) })));
            };
            let current_before = snapshot.bound_db_size.as_deref().unwrap_or(before.as_str());
            let (chosen, _) = select_setup_dropdown(
                "database_size",
                dd,
                current_before,
                want_db,
                canonical_database_size_aliases(want_db),
            )?;
            applied_db_size = Some(chosen);
        }

        // 4. Apply nation additions (inline toggles OR FM 27 AddNationsModal).
        let mut added_nations: Vec<String> = Vec::new();
        let mut modal_nations_to_add: Vec<String> = Vec::new();
        let inline_nations: &[String] = if snapshot.add_nations_button.is_some() {
            // FM 27's table: a nation counts as selected when any league tab plays it, and is
            // otherwise added through the modal; its row's button is never pressed to add.
            modal_nations_to_add = nations_to_add(&league_rows, &args.nations);
            &[]
        } else {
            &args.nations
        };
        for want in inline_nations {
            if let Some(ctrl) = find_toggle_match(&snapshot.nations, want, &[]) {
                if !ctrl.selected
                    || ctrl
                        .event
                        .as_deref()
                        .is_some_and(|ev| ev.eq_ignore_ascii_case("EventSelectNation"))
                {
                    if !ctrl.element.enabled {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!("nation control {:?} is disabled", ctrl.label),
                            "Check whether another setting prevents selecting this nation.",
                        ));
                    }
                    press(&ctrl.element)?;
                    pause();
                    added_nations.push(ctrl.label.clone());
                }
            } else {
                return Err(invalid_choice("nations", want, &available_nations));
            }
        }
        if !modal_nations_to_add.is_empty()
            && let Some(add_btn) = snapshot.add_nations_button.as_ref()
        {
            added_nations.extend(add_nations_via_modal(add_btn, &modal_nations_to_add)?);
        }

        // 5. Apply nation removals (virtualised NationsTableGameCreation, on every league tab the
        // nation plays on, OR inline toggles).
        let mut removed_nations: Vec<String> = Vec::new();
        let mut removed_leagues: Vec<Value> = Vec::new();
        let has_table_nations = snapshot.add_nations_button.is_some();
        if !has_table_nations
            && !(args.deselect_mens_leagues.is_empty() && args.deselect_womens_leagues.is_empty())
        {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "this advanced setup screen has no men's and women's league tabs",
                "Use deselect_nations instead.",
            ));
        }
        let per_gender = args
            .deselect_mens_leagues
            .iter()
            .map(|want| (want, &[MENS][..]))
            .chain(
                args.deselect_womens_leagues
                    .iter()
                    .map(|want| (want, &[WOMENS][..])),
            );
        for (want, genders) in per_gender {
            let (label, on) = remove_nation_leagues(want, genders, &available_nations)?;
            removed_leagues.push(json!({ "nation": label, "genders": on }));
        }
        for want in &args.deselect_nations {
            if has_table_nations {
                let (label, on) = remove_nation_leagues(want, &[MENS, WOMENS], &available_nations)?;
                if !on.is_empty() {
                    removed_leagues.push(json!({ "nation": label, "genders": on }));
                }
                removed_nations.push(label);
            } else {
                let Some(ctrl) = find_toggle_match(&snapshot.nations, want, &[]) else {
                    return Err(invalid_choice("deselect_nations", want, &available_nations));
                };
                if ctrl.selected
                    || ctrl
                        .event
                        .as_deref()
                        .is_some_and(|ev| ev.eq_ignore_ascii_case("EventDeselectNation"))
                {
                    if !ctrl.element.enabled {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!("nation control {:?} is disabled", ctrl.label),
                            "Check whether at least one playable nation must remain selected.",
                        ));
                    }
                    press(&ctrl.element)?;
                    pause();
                    removed_nations.push(ctrl.label.clone());
                }
            }
        }

        // 6. Apply start_date dropdown (after nation changes so newly added nations appear in GameStartDate).
        let mut applied_start_date = dropdown_value(&snapshot.dropdowns, "start_date");
        // Changing the playable nations moves the default start date (the earliest season start
        // among them): read it again so the reply shows the date the game will start on.
        if args.start_date.is_none()
            && !(added_nations.is_empty()
                && removed_nations.is_empty()
                && removed_leagues.is_empty())
            && let Some((_, dd, _)) = snapshot
                .dropdowns
                .iter()
                .find(|(role, _, _)| *role == Some("start_date"))
            && let Some(Some(now)) = labels(std::slice::from_ref(dd))?.pop()
        {
            applied_start_date = Some(strip_markup(&now));
        }
        if let Some(want_date) = args.start_date.as_deref() {
            let Some((_, dd, before)) = snapshot
                .dropdowns
                .iter()
                .find(|(role, _, _)| *role == Some("start_date"))
            else {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    "no start date dropdown was found on the advanced setup screen",
                    "Inspect dropdowns from a dry-run call to see the available controls.",
                )
                .with_details(json!({ "dropdowns": dropdowns_to_json(&snapshot.dropdowns) })));
            };
            let (chosen, _) = select_start_date_dropdown(dd, before, want_date)?;
            applied_start_date = Some(chosen);
        }

        // 7. Toggle requested advanced options (inline checkboxes OR FM 27 AdvancedSettingsCard).
        let mut toggled_options: Vec<String> = Vec::new();
        if !args.options.is_empty() {
            if snapshot.options.is_empty()
                && let Some(adv_tile) = snapshot.advanced_settings_tile.as_ref()
            {
                toggled_options = toggle_options_via_card(adv_tile, &args.options)?;
            } else {
                let option_labels: Vec<String> =
                    snapshot.options.iter().map(|o| o.label.clone()).collect();
                for want in &args.options {
                    let Some(ctrl) = find_toggle_match(&snapshot.options, want, &[]) else {
                        return Err(invalid_choice("options", want, &option_labels));
                    };
                    if !ctrl.element.enabled {
                        return Err(ToolError::new(
                            Code::PreconditionFailed,
                            Backend::GameBridge,
                            format!("advanced setup option {:?} is disabled", ctrl.label),
                            "Inspect options from a dry-run call to see enabled options.",
                        ));
                    }
                    press(&ctrl.element)?;
                    pause();
                    toggled_options.push(ctrl.label.clone());
                }
            }
        }

        let final_total_players = read_total_players()?;
        let final_dropdowns_json: Vec<Value> = snapshot
            .dropdowns
            .iter()
            .map(|(role, el, label)| {
                let effective = match *role {
                    Some("database_version") => applied_db_version.as_deref().unwrap_or(label),
                    Some("game_mode") => applied_game_mode.as_deref().unwrap_or(label),
                    Some("database_size") => applied_db_size.as_deref().unwrap_or(label),
                    Some("start_date") => applied_start_date.as_deref().unwrap_or(label),
                    _ => label.as_str(),
                };
                json!({
                    "role": role,
                    "value": effective,
                    "label": effective,
                    "enabled": el.enabled,
                    "path": el.path,
                })
            })
            .collect();

        // Re-read the start button in case selecting nations enabled it, then press confirm/start.
        let after_buttons = shown(json!({ "type": "SIButton", "limit": 120 }))?;
        let after_paths: Vec<String> = after_buttons.iter().map(|b| b.path.clone()).collect();
        let after_bindings = ui_bindings_batched(&after_paths)?.unwrap_or_default();
        let start_entry =
            find_advanced_start_button(&after_buttons, &after_bindings).or(snapshot.start_button);
        let Some((start_btn, start_event)) = start_entry else {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the advanced setup confirm/start button is unavailable",
                "Check open_panels and ensure at least one playable nation is selected.",
            ));
        };
        if !start_btn.enabled {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "the advanced setup confirm/start button is disabled",
                "Select at least one playable nation before confirming.",
            ));
        }

        press(&start_btn)?;
        // FM 27 shows `GameCreationLoadDataBaseDialogScreen` ("Confirmar configuração avançada")
        // after pressing `LoadDatabaseButton`. Confirm it automatically when it opens, or fall
        // back to the generic `ModalDialog` handler.
        let load_dialog_opened = poll_for(12, || {
            let now = open_panels()?;
            if now.iter().any(|p| p == LOAD_DATABASE_DIALOG) {
                return Ok(Some(true));
            }
            if !now.iter().any(|p| p == &panel)
                || now.iter().any(|p| {
                    p == WORLD_CREATION
                        || p == TEAM_CHOICE
                        || p == ADVANCED_CHOOSE_TEAM
                        || p == GAME_SETUP
                })
            {
                return Ok(Some(false));
            }
            Ok(None)
        })?
        .unwrap_or(false);
        let (dialog_title, dialog_message, dialog_handled) = if load_dialog_opened {
            let texts: Vec<String> = shown_in_panel(
                LOAD_DATABASE_DIALOG,
                json!({ "type": "SIText", "limit": 10 }),
            )?
            .into_iter()
            .filter_map(|t| plain(&t))
            .collect();
            let title = texts.first().cloned();
            let message = texts.get(1).cloned();
            let handled = if let Some(confirm_btn) = shown_in_panel(
                LOAD_DATABASE_DIALOG,
                json!({ "type": "SIButton", "limit": 10 }),
            )?
            .into_iter()
            .find(|b| {
                b.enabled
                    && (b.under("Confirm")
                        || b.name.as_deref() == Some("confirm-buttons-button-primary-default"))
            }) {
                press(&confirm_btn)?;
                true
            } else {
                false
            };
            (title, message, handled)
        } else {
            crate::game::club::wait_for_modal_and_handle(true)?
        };

        let resulting_panels = poll_for(DATABASE_TRIES, || {
            let now = open_panels()?;
            if now.iter().any(|p| {
                p == WORLD_CREATION
                    || p == TEAM_CHOICE
                    || p == ADVANCED_CHOOSE_TEAM
                    || p == GAME_SETUP
            }) {
                return Ok(Some(now));
            }
            // Also return if the setup screen closed to a non-background screen (e.g. unit tests).
            // `LoadingScreen` is the database still loading: keep waiting for the screen after it.
            let has_non_bg = now.iter().any(|p| {
                !p.ends_with("Background")
                    && p != "GameVersion"
                    && p != "Watermark"
                    && p != DATABASE_LOADING
            });
            if !now.iter().any(|p| p == &panel) && has_non_bg {
                return Ok(Some(now));
            }
            Ok(None)
        })?
        .unwrap_or(open_panels()?);
        let creating_world = resulting_panels.iter().any(|p| p == WORLD_CREATION);
        let choosing_club = resulting_panels
            .iter()
            .any(|p| p == TEAM_CHOICE || p == ADVANCED_CHOOSE_TEAM);
        let resulting_screen = if creating_world {
            WORLD_CREATION.to_owned()
        } else if resulting_panels.iter().any(|p| p == ADVANCED_CHOOSE_TEAM) {
            ADVANCED_CHOOSE_TEAM.to_owned()
        } else if choosing_club {
            TEAM_CHOICE.to_owned()
        } else {
            resulting_panels
                .last()
                .cloned()
                .unwrap_or_else(|| panel.clone())
        };
        let next_step = if creating_world {
            "The game is creating the world: call game_new_career_begin with wait_seconds, or poll it, until it presses the start career button."
        } else if choosing_club {
            "Database loaded on the team choice screen: call game_new_career_club with nation, league and club (it also confirms the profile and starts creating the world), then game_new_career_begin."
        } else {
            "Check open_panels; call game_new_career_advanced again to continue setup, or game_new_career_begin once GameCreationLoadingScreen opens."
        };

        Ok(json!({
            "panel": panel,
            "screen": resulting_screen,
            "open_panels": resulting_panels,
            "profile": selected_profile_name,
            "confirmed": true,
            "start_event": start_event,
            "database_version": applied_db_version,
            "game_mode": applied_game_mode,
            "added_nations": added_nations,
            "removed_nations": removed_nations,
            "removed_leagues": removed_leagues,
            "database_size": applied_db_size,
            "total_players": final_total_players,
            "start_date": applied_start_date,
            "toggled_options": toggled_options,
            "dropdowns": final_dropdowns_json,
            "modal": dialog_handled.then(|| json!({
                "title": dialog_title,
                "message": dialog_message,
            })),
            "next_step": next_step,
        }))
    }
}

/// The `game_new_career_advanced` tool: open (or reuse) the Advanced Career Setup / Database
/// screen, inspect its database version, game mode, playable nations, database size, start date
/// and advanced options, and on `confirm: true` apply requested changes and press confirm/start
/// game.
pub fn new_career_advanced(arguments: &Value) -> ToolResult {
    advanced_setup::run(arguments)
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

mod advanced_nation;

/// The `game_new_career_club` tool: on the team choice screen, choose a club (the one named, or
/// one drawn from the league on screen), confirm it on the game setup screen, confirm the
/// profile, and start creating the world. Returns while the world is being created.
pub fn choose_club(arguments: &Value) -> ToolResult {
    let panels = open_panels()?;
    if text_arg(arguments, "team_type") == Some("nation") {
        if !panels.iter().any(|p| p == ADVANCED_CHOOSE_TEAM)
            || panels.iter().any(|p| p == TEAM_CHOICE)
        {
            return Err(ToolError::new(
                Code::PreconditionFailed,
                Backend::GameBridge,
                "national-team selection requires the Advanced Setup team-choice screen",
                "Open Advanced Setup first; Quick Start only supports club selection.",
            )
            .with_details(json!({"open_panels":panels})));
        }
        return advanced_nation::run(arguments);
    }
    if arguments.get("start_world").is_some() {
        return Err(ToolError::invalid(
            "start_world is an option for team_type: nation only",
            "The existing club workflow starts world creation when applied.",
        ));
    }
    if panels.iter().any(|p| p == ADVANCED_CHOOSE_TEAM) && !panels.iter().any(|p| p == TEAM_CHOICE)
    {
        return advanced_club::run(arguments);
    }
    require_panel(
        TEAM_CHOICE,
        "Call game_new_career (or game_new_career_advanced) first; each stops on a team choice screen.",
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
    let start_game = start_game_button(false)?;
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

/// The profiles screen's start game button ("Iniciar Jogo") once a club is chosen. After the quick
/// start it sits beside the start career button; after Advanced Setup it takes that button's place
/// under `newGameSelection`, which `advanced` allows.
fn start_game_button(advanced: bool) -> Result<Element, ToolError> {
    let buttons: Vec<Element> = shown(json!({ "name": NEXT_BUTTON }))?
        .into_iter()
        .filter(|button| button.enabled && button.under(START_GAME_ANCESTOR))
        .collect();
    buttons
        .iter()
        .find(|button| !button.under(START_CAREER_ANCESTOR))
        .or_else(|| advanced.then(|| buttons.first()).flatten())
        .cloned()
        .ok_or_else(|| not_confirmed("profile", "the start game button is not enabled"))
}

/// `game_new_career_club` on `GameCreationAdvancedSetupChooseTeamScreen`, the team choice screen
/// Advanced Setup opens once its database is loaded. Its league dropdown drills nation → men's or
/// women's football → competition; the clubs are a streamed table whose rows select through their
/// radio `Toggle`; "Next - Profile Selection" (`ClubNext`) leads to the profiles screen, whose
/// start game button begins creating the world, as after the quick start.
mod advanced_club {
    use super::*;

    const CLUB_TAB: &str = "ClubTabButton";
    const CLUB_SETTER: &str = "AdvancedSelectionClubSetter";
    const LEAGUE_DROPDOWN: &str = "SelectedleagueDropdown";
    const NATION_NAME: &str = "NationName";
    const COMPETITION_NAME: &str = "CompName";
    const GENDER_SWITCH: &str = "GenderSwitch";
    const CLUB_LINK: &str = "ClubLink";
    const CLUB_HEADER: &str = "ClubSelected";
    const CLUB_HEADER_NAME: &str = "IconAndName";
    const NEXT_ANCESTOR: &str = "ClubNext";

    /// The gender row labels (ADR 0013). "Homens"/"Mulheres" and "Men"/"Women" are keys into
    /// `label_ids.rs` with no captured id yet, so they match in Portuguese and English. FM27's
    /// team choice screen draws the possessive form ("Men's" / "Women's"); no id can be captured
    /// for those yet either, because `tools/lang/literals.py` stops at this file's first
    /// `#[cfg(test)]` and never reaches this module.
    const MEN_LABELS: [&str; 3] = ["Homens", "Men", "Men's"];
    const WOMEN_LABELS: [&str; 3] = ["Mulheres", "Women", "Women's"];

    /// Which gender a gender row's (or the header's `GenderSwitch`) label names, through the
    /// game's string table. The gender level itself is told by structure ([`gender_level`]).
    pub(super) fn gender_of(label: &str) -> Option<&'static str> {
        if crate::game::labels::is_label(label, &MEN_LABELS) {
            Some(MENS)
        } else if crate::game::labels::is_label(label, &WOMEN_LABELS) {
            Some(WOMENS)
        } else {
            None
        }
    }

    pub(super) fn parse_gender(arguments: &Value) -> Result<Option<&'static str>, ToolError> {
        match text_arg(arguments, "gender") {
            None => Ok(None),
            Some(g) => match g.trim().to_lowercase().as_str() {
                "men" | "mens" | "men's" | "male" => Ok(Some(MENS)),
                "women" | "womens" | "women's" | "female" => Ok(Some(WOMENS)),
                _ => Err(ToolError::invalid(
                    format!("gender {g:?} is not men or women"),
                    "Pass gender as men or women.",
                )),
            },
        }
    }

    /// `(gender, nation, competition)` as the league dropdown's header shows them.
    type ShownLeague = (Option<String>, Option<String>, Option<String>);

    /// The league the dropdown shows now. The gender is the first text under `GenderSwitch`,
    /// whatever it reads.
    fn dropdown_league() -> Result<ShownLeague, ToolError> {
        let texts: Vec<Element> = shown(json!({ "type": "SIText", "limit": 200 }))?
            .into_iter()
            .filter(|t| t.under(LEAGUE_DROPDOWN))
            .collect();
        let named = |name: &str| {
            texts
                .iter()
                .find(|t| t.name.as_deref() == Some(name))
                .and_then(plain)
        };
        let gender = texts
            .iter()
            .filter(|t| t.under(GENDER_SWITCH))
            .find_map(plain);
        Ok((gender, named(NATION_NAME), named(COMPETITION_NAME)))
    }

    fn league_dropdown() -> Result<Element, ToolError> {
        shown(json!({ "type": "SIDropdown", "limit": 40 }))?
            .into_iter()
            .find(|dd| dd.under(LEAGUE_DROPDOWN) && dd.under(CLUB_SETTER))
            .ok_or_else(|| {
                not_confirmed("league", "the team choice screen shows no league dropdown")
            })
    }

    /// Show the club tab ("Clube" / "Club") when another tab (nation, club and nation) is showing.
    fn show_club_tab() -> Result<(), ToolError> {
        if league_dropdown().is_ok() {
            return Ok(());
        }
        let tab = shown(json!({ "name": CLUB_TAB, "type": "SIButton" }))?
            .into_iter()
            .next()
            .ok_or_else(|| not_confirmed("club_tab", "the team choice screen has no club tab"))?;
        press(&tab)?;
        pause();
        wait_for("club_tab", "the club tab showing", || {
            Ok(league_dropdown().ok().map(|_| ()))
        })
    }

    /// Whether a nation's list is its gender level: every row opens a nested list of its own
    /// (`ChildDropdown`), where a competition row is a leaf.
    fn gender_level(rows: &[Element]) -> Result<bool, ToolError> {
        if rows.is_empty() {
            return Ok(false);
        }
        for row in rows {
            if find(json!({ "name": CHILD_DROPDOWN, "under": row.path, "limit": 2 }))?.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The gender row to open: the one `want` names, or the sole row when the nation plays one
    /// gender only and the caller named none.
    pub(super) fn gender_row(
        labels: &[String],
        want: Option<&'static str>,
        default: &'static str,
    ) -> Result<usize, ToolError> {
        if want.is_none() && labels.len() == 1 {
            return Ok(0);
        }
        let want = want.unwrap_or(default);
        if let Some(index) = labels.iter().position(|l| gender_of(l) == Some(want)) {
            return Ok(index);
        }
        // In a language whose gender labels have no id yet, neither row reads as a gender: the
        // game lists men's before women's, as its league tabs (`MansOption`, `WomansOption`).
        if labels.len() == 2 && labels.iter().all(|l| gender_of(l).is_none()) {
            return Ok(usize::from(want == WOMENS));
        }
        Err(invalid_choice("gender", want, labels))
    }

    fn same_text(a: &str, b: &str) -> bool {
        a.trim().eq_ignore_ascii_case(b.trim())
    }

    /// Choose `nation`, `gender` and `league` through the dropdown's nested lists (nation →
    /// gender → competition). A part left out keeps what the dropdown shows, except the gender
    /// when the nation changes: it is then men's, or the only one the nation plays.
    fn choose_league(
        nation: Option<&str>,
        gender: Option<&'static str>,
        league: Option<&str>,
        rng: &mut Rng,
    ) -> Result<(String, String, String), ToolError> {
        let step = "league";
        let (shown_gender, shown_nation, shown_league) = dropdown_league()?;
        let shown_gender_key = shown_gender.as_deref().and_then(gender_of);
        let same = |want: Option<&str>, now: &Option<String>| {
            want.is_none_or(|w| now.as_deref().is_some_and(|n| same_text(n, w)))
        };
        let same_nation = same(nation, &shown_nation);
        if same_nation
            && gender.is_none_or(|g| shown_gender_key == Some(g))
            && same(league, &shown_league)
            && let (Some(g), Some(n), Some(l)) = (&shown_gender, &shown_nation, &shown_league)
        {
            return Ok((n.clone(), g.clone(), l.clone()));
        }
        let want_nation = nation.map(str::to_owned).or_else(|| shown_nation.clone());
        // Another nation's gender says nothing about this one: start again from men's.
        let default_gender = if same_nation {
            shown_gender_key.unwrap_or(MENS)
        } else {
            MENS
        };
        let dropdown = league_dropdown()?;
        let level0 = open_list(step, || press(&dropdown))?;
        let (nation_row, nation_label) =
            choose_row("nation", &level0, want_nation.as_deref(), rng)?;
        let mut list = open_child(step, &nation_row)?;
        let (rows, row_labels) = list_rows(&list)?;
        let mut gender_label = String::new();
        if gender_level(&rows)? {
            let index = gender_row(&row_labels, gender, default_gender)?;
            gender_label = row_labels[index].clone();
            list = open_child(step, &rows[index])?;
        } else if let Some(want) = gender {
            // A nation without a gender level plays one gender: the header says which.
            if !same_nation || shown_gender_key != Some(want) {
                return Err(invalid_choice(
                    "gender",
                    want,
                    &shown_gender.clone().into_iter().collect::<Vec<_>>(),
                ));
            }
        }
        let want_league = match league {
            Some(l) => Some(l.to_owned()),
            // The nation or gender changed: keep the competition only if the new list has it.
            None => shown_league
                .clone()
                .filter(|l| list_rows(&list).is_ok_and(|(_, ls)| position(&ls, l).is_some())),
        };
        let (league_row, league_label) = match want_league.as_deref() {
            Some(want) => choose_row(step, &list, Some(want), rng)?,
            None => {
                let (rows, labels) = list_rows(&list)?;
                let first = rows
                    .first()
                    .cloned()
                    .ok_or_else(|| not_confirmed(step, "the nation lists no competitions"))?;
                (first, labels[0].clone())
            }
        };
        press(&league_row)?;
        pause();
        let shown_gender = wait_for(step, "the dropdown showing the league", || {
            let (g, n, l) = dropdown_league()?;
            let ok = n.as_deref().is_some_and(|n| same_text(n, &nation_label))
                && l.as_deref().is_some_and(|l| same_text(l, &league_label))
                && (gender_label.is_empty()
                    || g.as_deref().is_some_and(|g| same_text(g, &gender_label)));
            Ok(ok.then_some(g))
        })?;
        pause();
        if gender_label.is_empty() {
            gender_label = shown_gender.unwrap_or_default();
        }
        Ok((nation_label, gender_label, league_label))
    }

    /// The club rows on screen: each club's name beside its row's radio toggle.
    fn club_rows() -> Result<Vec<(String, Element)>, ToolError> {
        let names: Vec<Element> = shown(json!({ "name": "primary-text", "limit": 120 }))?
            .into_iter()
            .filter(|t| t.under(CLUB_LINK) && t.under(CLUB_SETTER))
            .collect();
        let toggles: Vec<Element> = shown(json!({ "type": "Toggle", "limit": 120 }))?
            .into_iter()
            .filter(|t| t.under(CLUB_SETTER))
            .collect();
        let shared = |a: &str, b: &str| {
            a.split('/')
                .zip(b.split('/'))
                .take_while(|(x, y)| x == y)
                .count()
        };
        Ok(names
            .iter()
            .filter_map(|name| {
                let label = plain(name)?;
                let toggle = toggles
                    .iter()
                    .max_by_key(|t| shared(&t.path, &name.path))?
                    .clone();
                Some((label, toggle))
            })
            .collect())
    }

    /// Every club of the league, scrolling the streamed table from its top so each row is
    /// reached; stops at `want` when it shows.
    fn find_club(want: Option<&str>, rng: &mut Rng) -> Result<(String, Element), ToolError> {
        let listing = || {
            wait_for("club", "the league's clubs listing", || {
                let rows = club_rows()?;
                Ok((!rows.is_empty()).then_some(rows))
            })
        };
        let mut first = listing()?;
        // The table keeps the offset of the last league shown: start from its top.
        let scroll = scroll_of(&first[0].1)?;
        let mut max = 0.0_f64;
        if let Some(scroll) = scroll.as_deref() {
            let top = bridge::ui_set_value(scroll, json!(0.0))?;
            max = top["max"].as_f64().unwrap_or(0.0).max(0.0);
            pause();
            first = listing()?;
        }
        let Some(want) = want else {
            let index = rng.below(first.len());
            return Ok(first[index].clone());
        };
        let labels_of = |rows: &[(String, Element)]| -> Vec<String> {
            rows.iter().map(|(l, _)| l.clone()).collect()
        };
        let mut seen = labels_of(&first);
        if let Some(index) = position(&seen, want) {
            return Ok(first[index].clone());
        }
        if let Some(scroll) = scroll.as_deref() {
            let mut offset = 0.0_f64;
            while offset < max {
                offset = (offset + SCROLL_STEP / 2.0).min(max);
                bridge::ui_set_value(scroll, json!(offset))?;
                pause();
                let rows = club_rows()?;
                if let Some(index) = position(&labels_of(&rows), want) {
                    return Ok(rows[index].clone());
                }
                for label in labels_of(&rows) {
                    if !seen.contains(&label) {
                        seen.push(label);
                    }
                }
            }
            bridge::ui_set_value(scroll, json!(0.0))?;
        }
        Err(invalid_choice("club", want, &seen))
    }

    /// The club the details pane shows.
    fn selected_club() -> Result<Option<String>, ToolError> {
        Ok(
            shown(json!({ "name": "text", "type": "SIText", "limit": 60 }))?
                .into_iter()
                .find(|t| t.under(CLUB_HEADER) && t.under(CLUB_HEADER_NAME))
                .and_then(|t| plain(&t)),
        )
    }

    pub(super) fn run(arguments: &Value) -> ToolResult {
        let (mut rng, seed) = match arguments["seed"].as_u64() {
            Some(seed) => (Rng::new(seed), seed),
            None => Rng::from_clock(),
        };
        if text_arg(arguments, "continent").is_some()
            || arguments["random_nation"].as_bool() == Some(true)
            || arguments["random_league"].as_bool() == Some(true)
        {
            return Err(ToolError::invalid(
                "continent, random_nation and random_league are for the quick start's team choice screen",
                "On the Advanced Setup team choice screen pass nation, gender and league as its league dropdown lists them (only the playable nations).",
            ));
        }
        let gender = parse_gender(arguments)?;
        show_club_tab()?;
        let (nation, gender_label, league) = choose_league(
            text_arg(arguments, "nation"),
            gender,
            text_arg(arguments, "league"),
            &mut rng,
        )?;
        let (club, toggle) = find_club(text_arg(arguments, "club"), &mut rng)?;
        if toggle.value.as_deref() != Some("true") {
            press(&toggle)?;
            pause();
        }
        wait_for("club", "the chosen club showing", || {
            Ok(selected_club()?
                .filter(|shown| shown.trim().eq_ignore_ascii_case(club.trim()))
                .map(|_| ()))
        })?;
        let next = shown(json!({ "type": "SIButton", "limit": 60 }))?
            .into_iter()
            .find(|b| b.enabled && b.under(NEXT_ANCESTOR))
            .ok_or_else(|| {
                not_confirmed(
                    "club",
                    "the team choice screen's next button is not enabled",
                )
            })?;
        press(&next)?;
        wait_for_panel("profile", PROFILES)?;

        let labels = shown(json!({ "name": PROFILE_FIRST_NAME }))?;
        let profile = selected_profile(&labels)?;
        let start_game = start_game_button(true)?;
        press(&start_game)?;
        wait_for_panel_tries("world", WORLD_CREATION, DATABASE_TRIES)?;

        Ok(json!({
            "nation": { "continent": null, "nation": nation },
            "gender": gender_label,
            "league": league,
            "club": club,
            "game_setup": null,
            "profile": profile,
            "seed": seed,
            "screen": WORLD_CREATION,
            "next_step": "The game is creating the world: call game_new_career_begin with wait_seconds, or poll it, until it presses the start career button.",
        }))
    }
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
    let widget = shown(json!({ "name": DATE_WIDGET }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the date of birth is not on screen"))?;
    select_calendar_date(step, &widget, date)?;
    Ok(format!("{:04}-{:02}-{:02}", date.0, date.1, date.2))
}

pub(super) fn select_calendar_date(
    step: &str,
    widget: &Element,
    date: (u32, u32, u32),
) -> Result<(), ToolError> {
    let (year, month, day) = date;
    press(widget)?;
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
    let (row, _) = choose_row(step, &list, Some(&year.to_string()), &mut Rng::new(0))?;
    press(&row)?;
    pause();
    let list = open_list(step, || press(month_dropdown))?;
    let (rows, names) = list_rows(&list)?;
    let candidates = [MONTH_LABELS[month as usize - 1]];
    let row = names
        .iter()
        .position(|name| crate::game::labels::is_label(name, &candidates))
        .and_then(|index| rows.get(index))
        .or_else(|| (rows.len() == 12).then(|| &rows[month as usize - 1]))
        .ok_or_else(|| {
            ToolError::invalid(
                format!("month {month} is unavailable"),
                format!("Available months: {}.", names.join(", ")),
            )
        })?;
    press(row)?;
    pause();
    let cells = shown(json!({ "type": DAY_CELL }))?;
    let texts: Vec<String> = labels(&cells)?
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect();
    let index = day_cell(&texts, day)
        .ok_or_else(|| not_confirmed(step, format!("the calendar shows no day {day}")))?;
    if !cells[index].enabled {
        return Err(ToolError::invalid(
            format!("{year:04}-{month:02}-{day:02} is unavailable"),
            "Choose a date the calendar marks as available.",
        ));
    }
    press(&cells[index])?;
    pause();
    let confirm = shown(json!({ "name": DATE_CONFIRM }))?
        .into_iter()
        .next()
        .ok_or_else(|| not_confirmed(step, "the calendar has no confirm button"))?;
    press(&confirm)?;
    pause();
    wait_for(step, "the date selector showing the requested date", || {
        Ok(shown(json!({ "name": DATE_TEXT }))?
            .iter()
            .any(|text| {
                text.path.starts_with(&format!("{}/", widget.path))
                    && text
                        .text
                        .as_deref()
                        .is_some_and(|text| shows_date(text, date))
            })
            .then_some(()))
    })?;
    Ok(())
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
    let buttons: Vec<Element> = shown(json!({ "name": BEGIN_CAREER_BUTTON }))?
        .into_iter()
        .filter(|button| button.enabled)
        .collect();
    Ok(buttons
        .iter()
        .find(|button| button.under(WORLD_CREATION))
        .or_else(|| buttons.first())
        .cloned())
}

/// The `game_new_career_begin` tool: once the world is created, press "Iniciar Carreira" and wait
/// for the career to open.
pub fn begin(arguments: &Value) -> ToolResult {
    let state = bridge::game_state()?;
    let panels: Vec<&str> = state["open_panels"]
        .as_array()
        .map(|panels| panels.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let loading_open = panels.contains(&WORLD_CREATION);
    if state["phase"] == "in_game" && !loading_open && !creating_career(&panels) {
        return Ok(json!({
            "phase": "in_game",
            "pressed": false,
            "open_panels": state["open_panels"],
            "next_step": "The career is open already. Call game_save to write its save file.",
        }));
    }
    require_panel(
        WORLD_CREATION,
        if panels.contains(&ADVANCED_CHOOSE_TEAM) {
            "The database is loaded and waits for a club: call game_new_career_club first; it starts creating the world."
        } else {
            "Call game_new_career_club first; it starts creating the world."
        },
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
        let still_loading = state["open_panels"]
            .as_array()
            .is_some_and(|panels| panels.iter().any(|p| p.as_str() == Some(WORLD_CREATION)));
        Ok((state["phase"] == "in_game" && !still_loading).then_some(state))
    })?;
    Ok(json!({
        "phase": "in_game",
        "pressed": true,
        "open_panels": state["open_panels"],
        "next_step": "Call game_save to write the new career's save file, then save_list to see it.",
    }))
}

/// Whether `panels` are a new career still being set up. After Advanced Setup loads its database
/// the game reports `phase: in_game` (flow state `AddingHumanManager`) while the team choice and
/// profiles screens are still open, before any career exists.
pub fn creating_career(panels: &[&str]) -> bool {
    panels.iter().any(|p| {
        *p == ADVANCED_CHOOSE_TEAM || *p == TEAM_CHOICE || *p == PROFILES || *p == GAME_SETUP
    })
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

    #[test]
    fn parse_advanced_args_validates_types_and_conflicts() {
        use advanced_setup::parse_advanced_args;
        let parsed = parse_advanced_args(&json!({
            "profile": "Alex",
            "database_version": "Football Manager 27.1",
            "game_mode": "Real World",
            "nations": ["Portugal", "England"],
            "deselect_nations": ["France"],
            "database_size": "Large",
            "start_date": "Portugal (July 2026)",
            "options": ["Disable First Window Transfer Activity"],
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(parsed.profile.as_deref(), Some("Alex"));
        assert_eq!(
            parsed.database_version.as_deref(),
            Some("Football Manager 27.1")
        );
        assert_eq!(parsed.game_mode.as_deref(), Some("Real World"));
        assert_eq!(parsed.nations, vec!["Portugal", "England"]);
        assert_eq!(parsed.deselect_nations, vec!["France"]);
        assert_eq!(parsed.database_size.as_deref(), Some("Large"));
        assert_eq!(parsed.start_date.as_deref(), Some("Portugal (July 2026)"));
        assert_eq!(
            parsed.options,
            vec!["Disable First Window Transfer Activity"]
        );
        assert!(parsed.confirm);

        // Blank optional strings normalize to None; default confirm is false.
        let empty = parse_advanced_args(&json!({
            "database_version": "   ",
            "game_mode": "",
        }))
        .unwrap();
        assert!(!empty.confirm);
        assert_eq!(empty.database_version, None);
        assert_eq!(empty.game_mode, None);

        // Conflicting nation in both nations and deselect_nations is rejected.
        let conflict = parse_advanced_args(&json!({
            "nations": ["Portugal"],
            "deselect_nations": ["portugal"],
        }))
        .unwrap_err();
        assert_eq!(conflict.code, Code::InvalidArgument);

        // Invalid types are rejected before touching the bridge.
        assert_eq!(
            parse_advanced_args(&json!({"database_version": 27}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            parse_advanced_args(&json!({"game_mode": true}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            parse_advanced_args(&json!({"nations": "Portugal"}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            parse_advanced_args(&json!({"confirm": "yes"}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            parse_advanced_args(&json!({"options": [""]}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
    }

    #[test]
    fn classify_setup_dropdown_distinguishes_all_four_roles() {
        use advanced_setup::{
            canonical_database_size_aliases, canonical_game_mode_aliases, classify_setup_dropdown,
        };

        let make_dd = |name: Option<&str>, ancestors: &[&str]| {
            Element::parse(&json!({
                "path": "0/adv/dd",
                "name": name,
                "type": "SIDropdown",
                "shown": true,
                "enabled": true,
                "ancestors": ancestors,
            }))
        };

        // 1. Generic/unhinted dropdowns separated purely by label.
        let generic = make_dd(Some("Dropdown"), &["DatabaseSetupScreen"]);
        assert_eq!(
            classify_setup_dropdown(&generic, "Football Manager 27.1", None),
            Some("database_version")
        );
        assert_eq!(
            classify_setup_dropdown(&generic, "Pequena", None),
            Some("database_size")
        );
        assert_eq!(
            classify_setup_dropdown(&generic, "Mundo Real", None),
            Some("game_mode")
        );
        assert_eq!(
            classify_setup_dropdown(&generic, "Julho 2026", None),
            Some("start_date")
        );

        // 2. Generic "Database" element with version-like label vs size label vs unknown fallback.
        let generic_db = make_dd(Some("DatabaseDropdown"), &["DatabaseSection"]);
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Football Manager 27.1", None),
            Some("database_version")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Padrão", None),
            Some("database_version")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Oficial", None),
            Some("database_version")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Official Default", None),
            Some("database_version")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Pequena", None),
            Some("database_size")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "Large", None),
            Some("database_size")
        );
        assert_eq!(
            classify_setup_dropdown(&generic_db, "12 000 jogadores", None),
            Some("database_size")
        );

        // 3. Explicit structural and binding hints win even on ambiguous labels like "Original".
        let db_ver_dd = make_dd(Some("DatabaseVersionDropdown"), &["TopBar"]);
        assert_eq!(
            classify_setup_dropdown(&db_ver_dd, "Original", None),
            Some("database_version")
        );
        let editor_dd = make_dd(Some("EditorDataSelect"), &["TopBar"]);
        assert_eq!(
            classify_setup_dropdown(&editor_dd, "Portugal Tier 5", None),
            Some("database_version")
        );
        let db_type_binding = json!({
            "path": "0/adv/dd",
            "events": [{ "event_name": "EventSetDatabaseType" }]
        });
        assert_eq!(
            classify_setup_dropdown(&make_dd(None, &[]), "Custom", Some(&db_type_binding)),
            Some("database_version")
        );

        let db_size_dd = make_dd(Some("DbSizeDropdown"), &["DatabaseSection"]);
        assert_eq!(
            classify_setup_dropdown(&db_size_dd, "27.1 custom", None),
            Some("database_size")
        );

        let mode_dd = make_dd(Some("GameModeDropdown"), &["SetupSection"]);
        assert_eq!(
            classify_setup_dropdown(&mode_dd, "Qualquer Modo", None),
            Some("game_mode")
        );
        assert_eq!(
            classify_setup_dropdown(&make_dd(None, &[]), "Original", None),
            Some("game_mode")
        );
        assert_eq!(
            classify_setup_dropdown(&make_dd(None, &[]), "O Teu Mundo", None),
            Some("game_mode")
        );
        assert_eq!(
            classify_setup_dropdown(&make_dd(None, &[]), "O Seu Mundo", None),
            Some("game_mode")
        );

        let date_dd = make_dd(Some("StartDateDropdown"), &["DatabaseSection"]);
        assert_eq!(
            classify_setup_dropdown(&date_dd, "Pré-época", None),
            Some("start_date")
        );

        // 4. Bilingual canonical aliases.
        assert_eq!(
            canonical_database_size_aliases("small"),
            &["small", "pequena"]
        );
        assert_eq!(
            canonical_database_size_aliases("Pequena"),
            &["small", "pequena"]
        );
        assert_eq!(
            canonical_database_size_aliases("MÉDIA"),
            &["medium", "média", "media"]
        );
        assert_eq!(
            canonical_database_size_aliases("large"),
            &["large", "grande"]
        );
        assert_eq!(
            canonical_database_size_aliases("personalizada"),
            &["custom", "personalizada"]
        );
        assert!(canonical_database_size_aliases("unknown").is_empty());

        assert_eq!(
            canonical_game_mode_aliases("Real World"),
            &["real world", "mundo real"]
        );
        assert_eq!(
            canonical_game_mode_aliases("Mundo Real"),
            &["real world", "mundo real"]
        );
        assert_eq!(
            canonical_game_mode_aliases("Your World"),
            &[
                "your world",
                "o teu mundo",
                "o seu mundo",
                "universo paralelo"
            ]
        );
        assert_eq!(
            canonical_game_mode_aliases("Universo Paralelo"),
            &[
                "your world",
                "o teu mundo",
                "o seu mundo",
                "universo paralelo"
            ]
        );
        assert_eq!(
            canonical_game_mode_aliases("O Seu Mundo"),
            &[
                "your world",
                "o teu mundo",
                "o seu mundo",
                "universo paralelo"
            ]
        );
        assert_eq!(canonical_game_mode_aliases("Original"), &["original"]);
    }

    #[test]
    fn select_advanced_tile_prefers_bound_event_and_never_picks_quick_start() {
        use advanced_setup::{advanced_setup_panel_name, select_advanced_tile};
        let qs_btn = Element::parse(&json!({
            "path": "0/journey/qs/btn",
            "name": "QuickBtn",
            "shown": true,
            "enabled": true,
            "ancestors": [QUICK_START_TILE]
        }));
        let adv_btn = Element::parse(&json!({
            "path": "0/journey/adv/btn",
            "name": "AdvBtn",
            "shown": true,
            "enabled": true,
            "ancestors": ["AdvancedSetupTilePanel"]
        }));
        let qs_content = Element::parse(&json!({
            "path": "0/journey/qs/main",
            "name": TILE_CONTENT,
            "shown": true,
            "enabled": true,
            "ancestors": [QUICK_START_TILE]
        }));
        let adv_content = Element::parse(&json!({
            "path": "0/journey/adv/main",
            "name": TILE_CONTENT,
            "shown": true,
            "enabled": true,
            "ancestors": ["AdvancedSetupTilePanel"]
        }));

        // 1. Bound EventFmxLoadDatabaseAdvancedStart wins.
        let bindings_adv = vec![
            json!({
                "path": "0/journey/qs/btn",
                "events": [{"type": "NewGameLoadDatabaseEvent", "bound": {"IsQuickStart": true}}]
            }),
            json!({
                "path": "0/journey/adv/btn",
                "events": [{"type": "GenericActionEventContext", "event_name": "EventFmxLoadDatabaseAdvancedStart"}]
            }),
        ];
        let (picked, submit) = select_advanced_tile(
            &[qs_btn.clone(), adv_btn.clone()],
            &[qs_content.clone(), adv_content.clone()],
            &bindings_adv,
        )
        .unwrap();
        assert_eq!(picked.path, "0/journey/adv/btn");
        assert!(!submit);

        // 2. Bound NewGameLoadDatabaseEvent with IsQuickStart == false wins on tile content too.
        let bindings_flag = vec![
            json!({
                "path": "0/journey/qs/main",
                "events": [{"type": "NewGameLoadDatabaseEvent", "bound": {"IsQuickStart": true}}]
            }),
            json!({
                "path": "0/journey/adv/main",
                "events": [{"type": "NewGameLoadDatabaseEvent", "bound": {"IsQuickStart": false}}]
            }),
        ];
        let (picked2, submit2) = select_advanced_tile(
            &[],
            &[qs_content.clone(), adv_content.clone()],
            &bindings_flag,
        )
        .unwrap();
        assert_eq!(picked2.path, "0/journey/adv/main");
        assert!(submit2);

        // 3. Structural fallback with no bindings still skips QuickStartTilePanel.
        let (picked3, submit3) =
            select_advanced_tile(&[qs_btn], &[qs_content.clone(), adv_content], &[]).unwrap();
        assert_eq!(picked3.path, "0/journey/adv/main");
        assert!(submit3);

        // 4. Only QuickStartTilePanel present returns None.
        assert!(select_advanced_tile(&[], &[qs_content], &[]).is_none());

        // Panel helper detects GameCreation* advanced panels and skips the four fixed ones.
        assert_eq!(
            advanced_setup_panel_name(&[
                PROFILES.to_owned(),
                "GameCreationAdvancedSetupScreen".to_owned(),
            ]),
            Some("GameCreationAdvancedSetupScreen".to_owned())
        );
        assert_eq!(
            advanced_setup_panel_name(&[
                PROFILES.to_owned(),
                START_JOURNEY.to_owned(),
                TEAM_CHOICE.to_owned(),
                WORLD_CREATION.to_owned(),
            ]),
            None
        );
    }

    #[test]
    fn new_career_advanced_dry_run_and_confirmed_flow_over_scripted_bridge() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU8, Ordering},
        };

        // Screen stage: 0 = StartJourney, 1 = AdvancedSetup, 2 = WorldCreation
        let stage = Arc::new(AtomicU8::new(0));
        let england_selected = Arc::new(AtomicBool::new(false));
        let fake_players = Arc::new(AtomicBool::new(false));
        let db_dropdown_open = Arc::new(AtomicBool::new(false));
        let db_size = Arc::new(Mutex::new("Medium".to_owned()));
        let pressed = Arc::new(Mutex::new(Vec::<String>::new()));

        let stage_srv = stage.clone();
        let england_srv = england_selected.clone();
        let fake_srv = fake_players.clone();
        let dd_open_srv = db_dropdown_open.clone();
        let db_size_srv = db_size.clone();
        let pressed_srv = pressed.clone();

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let st = stage_srv.load(Ordering::SeqCst);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let panels = match st {
                        0 => json!([START_JOURNEY]),
                        1 => json!(["GameCreationAdvancedSetupScreen"]),
                        _ => json!([WORLD_CREATION]),
                    };
                    json!({ "phase": "main_menu", "open_panels": panels })
                }
                "ui_find" => {
                    let name = req["name"].as_str();
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if st == 0 {
                        if kind == Some("SIButton") {
                            json!([
                                {
                                    "path": "0/journey/qs/btn", "name": "QuickStartButton",
                                    "type": "SIButton", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [QUICK_START_TILE], "classes": []
                                },
                                {
                                    "path": "0/journey/adv/btn", "name": "AdvancedSetupButton",
                                    "type": "SIButton", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["AdvancedSetupTilePanel"], "classes": []
                                }
                            ])
                        } else if name == Some(TILE_CONTENT) {
                            json!([
                                {
                                    "path": "0/journey/qs/main", "name": TILE_CONTENT,
                                    "type": "VisualElement", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [QUICK_START_TILE], "classes": []
                                },
                                {
                                    "path": "0/journey/adv/main", "name": TILE_CONTENT,
                                    "type": "VisualElement", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": ["AdvancedSetupTilePanel"], "classes": []
                                }
                            ])
                        } else {
                            json!([])
                        }
                    } else if st == 1 {
                        if kind == Some("SIButton") {
                            json!([{
                                "path": "0/adv/start", "name": GAME_START_BUTTON,
                                "type": "SIButton", "shown": true, "enabled": true,
                                "children": 1, "ancestors": ["Footer"], "classes": []
                            }])
                        } else if kind == Some("Toggle") {
                            let eng = if england_srv.load(Ordering::SeqCst) {
                                "true"
                            } else {
                                "false"
                            };
                            let fake = if fake_srv.load(Ordering::SeqCst) {
                                "true"
                            } else {
                                "false"
                            };
                            json!([
                                {
                                    "path": "0/adv/nations/pt", "name": "NationTogglePT",
                                    "type": "Toggle", "value": "true", "shown": true,
                                    "enabled": true, "children": 1,
                                    "ancestors": ["NationsList"], "classes": []
                                },
                                {
                                    "path": "0/adv/nations/en", "name": "NationToggleEN",
                                    "type": "Toggle", "value": eng, "shown": true,
                                    "enabled": true, "children": 1,
                                    "ancestors": ["NationsList"], "classes": []
                                },
                                {
                                    "path": "0/adv/opts/fake", "name": "FakePlayersOpt",
                                    "type": "Toggle", "value": fake, "shown": true,
                                    "enabled": true, "children": 1,
                                    "ancestors": ["AdvancedOptions"], "classes": []
                                }
                            ])
                        } else if kind == Some("SIDropdown") {
                            json!([
                                {
                                    "path": "0/adv/db_dd", "name": "DatabaseSizeDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["DatabaseSection"], "classes": []
                                },
                                {
                                    "path": "0/adv/date_dd", "name": "StartDateDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["DateSection"], "classes": []
                                }
                            ])
                        } else if kind == Some("DropdownRow") {
                            if dd_open_srv.load(Ordering::SeqCst) {
                                json!([
                                    {
                                        "path": "0/dd/scroll/list/0", "name": null,
                                        "type": "DropdownRow", "shown": true, "enabled": true,
                                        "children": 1, "ancestors": [], "classes": []
                                    },
                                    {
                                        "path": "0/dd/scroll/list/1", "name": null,
                                        "type": "DropdownRow", "shown": true, "enabled": true,
                                        "children": 1, "ancestors": [], "classes": []
                                    },
                                    {
                                        "path": "0/dd/scroll/list/2", "name": null,
                                        "type": "DropdownRow", "shown": true, "enabled": true,
                                        "children": 1, "ancestors": [], "classes": []
                                    }
                                ])
                            } else {
                                json!([])
                            }
                        } else if kind == Some("SIText") {
                            let cur_db = db_size_srv.lock().unwrap().clone();
                            let all_texts = vec![
                                json!({
                                    "path": "0/adv/nations/pt/t", "type": "SIText",
                                    "text": "Portugal", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/adv/nations/en/t", "type": "SIText",
                                    "text": "England", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/adv/opts/fake/t", "type": "SIText",
                                    "text": "Use Fake Players", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/adv/db_dd/t", "type": "SIText",
                                    "text": cur_db, "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/adv/date_dd/t", "type": "SIText",
                                    "text": "Portugal (July 2026)", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/dd/scroll/list/0/t", "type": "SIText",
                                    "text": "Small", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/dd/scroll/list/1/t", "type": "SIText",
                                    "text": "Medium", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                                json!({
                                    "path": "0/dd/scroll/list/2/t", "type": "SIText",
                                    "text": "Large", "shown": true, "enabled": true,
                                    "children": 0, "ancestors": [], "classes": []
                                }),
                            ];
                            let filtered: Vec<Value> = match under {
                                Some(prefix) => {
                                    let p = format!("{prefix}/");
                                    all_texts
                                        .into_iter()
                                        .filter(|el| {
                                            el["path"]
                                                .as_str()
                                                .is_some_and(|path| path.starts_with(&p))
                                        })
                                        .collect()
                                }
                                None => all_texts,
                            };
                            Value::Array(filtered)
                        } else {
                            json!([])
                        }
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_bindings" => {
                    if st == 0 {
                        json!({
                            "items": [
                                {
                                    "path": "0/journey/qs/btn",
                                    "events": [{ "type": "NewGameLoadDatabaseEvent", "bound": { "IsQuickStart": true } }]
                                },
                                {
                                    "path": "0/journey/adv/btn",
                                    "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxLoadDatabaseAdvancedStart" }]
                                }
                            ]
                        })
                    } else {
                        json!({
                            "items": [
                                {
                                    "path": "0/adv/start",
                                    "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxCreateGame" }]
                                }
                            ]
                        })
                    }
                }
                "ui_press" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    pressed_srv.lock().unwrap().push(p.clone());
                    match p.as_str() {
                        "0/journey/adv/btn" => stage_srv.store(1, Ordering::SeqCst),
                        "0/adv/nations/en" => england_srv.store(true, Ordering::SeqCst),
                        "0/adv/opts/fake" => fake_srv.store(true, Ordering::SeqCst),
                        "0/adv/db_dd" => dd_open_srv.store(true, Ordering::SeqCst),
                        "0/dd/scroll/list/2" => {
                            *db_size_srv.lock().unwrap() = "Large".to_owned();
                            dd_open_srv.store(false, Ordering::SeqCst);
                        }
                        "0/adv/start" => stage_srv.store(2, Ordering::SeqCst),
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Dry-run: navigates from StartJourney -> Advanced Setup, reads state, does NOT press start.
        let dry = new_career_advanced(&json!({
            "nations": ["England"],
            "database_size": "Large",
            "options": ["Use Fake Players"],
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(dry["panel"], json!("GameCreationAdvancedSetupScreen"));
        assert_eq!(dry["selected_nations"], json!(["Portugal"]));
        assert_eq!(dry["database_size"], json!("Medium"));
        assert_eq!(dry["start_date"], json!("Portugal (July 2026)"));
        assert_eq!(dry["options"][0]["label"], json!("Use Fake Players"));
        assert_eq!(dry["options"][0]["checked"], json!(false));
        assert_eq!(dry["can_start"], json!(true));
        assert_eq!(dry["confirmed"], json!(false));
        assert_eq!(stage.load(Ordering::SeqCst), 1);
        assert_eq!(*pressed.lock().unwrap(), vec!["0/journey/adv/btn"]);

        // 2. Confirmed run: reuses Advanced Setup panel, toggles nation & option, sets db size, presses start.
        let run = new_career_advanced(&json!({
            "nations": ["England"],
            "database_size": "Large",
            "options": ["Use Fake Players"],
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(run["confirmed"], json!(true));
        assert_eq!(run["screen"], json!(WORLD_CREATION));
        assert_eq!(run["start_event"], json!("EventFmxCreateGame"));
        assert_eq!(run["added_nations"], json!(["England"]));
        assert_eq!(run["database_size"], json!("Large"));
        assert_eq!(run["toggled_options"], json!(["Use Fake Players"]));
        assert!(
            run["next_step"]
                .as_str()
                .unwrap()
                .contains("game_new_career_begin")
        );
        assert_eq!(stage.load(Ordering::SeqCst), 2);
        assert!(england_selected.load(Ordering::SeqCst));
        assert!(fake_players.load(Ordering::SeqCst));
    }

    #[test]
    fn new_career_advanced_portuguese_client_selects_small_as_pequena_with_db_version_and_game_mode()
     {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU8, Ordering},
        };

        // Screen stage: 1 = AdvancedSetup, 2 = WorldCreation
        let stage = Arc::new(AtomicU8::new(1));
        // Which dropdown is open: 0 = none, 1 = db_version, 2 = game_mode, 3 = db_size
        let open_dd = Arc::new(AtomicU8::new(0));
        let db_version = Arc::new(Mutex::new("Football Manager 27.0".to_owned()));
        let game_mode = Arc::new(Mutex::new("Original".to_owned()));
        let db_size = Arc::new(Mutex::new("Média".to_owned()));
        let england_selected = Arc::new(AtomicBool::new(false));
        let pressed = Arc::new(Mutex::new(Vec::<String>::new()));

        let stage_srv = stage.clone();
        let open_dd_srv = open_dd.clone();
        let db_ver_srv = db_version.clone();
        let mode_srv = game_mode.clone();
        let db_size_srv = db_size.clone();
        let eng_srv = england_selected.clone();
        let pressed_srv = pressed.clone();

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let st = stage_srv.load(Ordering::SeqCst);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let panels = if st == 1 {
                        json!(["GameCreationAdvancedSetupScreen"])
                    } else {
                        json!([WORLD_CREATION])
                    };
                    json!({ "phase": "main_menu", "open_panels": panels })
                }
                "ui_find" => {
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if st == 1 {
                        if kind == Some("SIButton") {
                            json!([{
                                "path": "0/adv/start", "name": GAME_START_BUTTON,
                                "type": "SIButton", "shown": true, "enabled": true,
                                "children": 1, "ancestors": ["Footer"], "classes": []
                            }])
                        } else if kind == Some("Toggle") {
                            let eng = if eng_srv.load(Ordering::SeqCst) {
                                "true"
                            } else {
                                "false"
                            };
                            json!([
                                {
                                    "path": "0/adv/nations/pt", "name": "NationTogglePT",
                                    "type": "Toggle", "value": "true", "shown": true,
                                    "enabled": true, "children": 1,
                                    "ancestors": ["NationsList"], "classes": []
                                },
                                {
                                    "path": "0/adv/nations/en", "name": "NationToggleEN",
                                    "type": "Toggle", "value": eng, "shown": true,
                                    "enabled": true, "children": 1,
                                    "ancestors": ["NationsList"], "classes": []
                                }
                            ])
                        } else if kind == Some("SIDropdown") {
                            json!([
                                {
                                    "path": "0/adv/ver_dd", "name": "DatabaseDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["DatabaseSection"], "classes": []
                                },
                                {
                                    "path": "0/adv/mode_dd", "name": "GameModeDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["GameModeSection"], "classes": []
                                },
                                {
                                    "path": "0/adv/size_dd", "name": "DatabaseSizeDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["DatabaseSection"], "classes": []
                                },
                                {
                                    "path": "0/adv/date_dd", "name": "StartDateDropdown",
                                    "type": "SIDropdown", "shown": true, "enabled": true,
                                    "children": 1, "ancestors": ["DateSection"], "classes": []
                                }
                            ])
                        } else if kind == Some("DropdownRow") {
                            match open_dd_srv.load(Ordering::SeqCst) {
                                1 => json!([
                                    { "path": "0/dd/ver/list/0", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/ver/list/1", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] }
                                ]),
                                2 => json!([
                                    { "path": "0/dd/mode/list/0", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/mode/list/1", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/mode/list/2", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] }
                                ]),
                                3 => json!([
                                    { "path": "0/dd/size/list/0", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/size/list/1", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/size/list/2", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] },
                                    { "path": "0/dd/size/list/3", "type": "DropdownRow", "shown": true, "enabled": true, "children": 1, "ancestors": [], "classes": [] }
                                ]),
                                _ => json!([]),
                            }
                        } else if kind == Some("SIText") {
                            let cur_ver = db_ver_srv.lock().unwrap().clone();
                            let cur_mode = mode_srv.lock().unwrap().clone();
                            let cur_size = db_size_srv.lock().unwrap().clone();
                            let all_texts = vec![
                                json!({ "path": "0/adv/nations/pt/t", "type": "SIText", "text": "Portugal", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/nations/en/t", "type": "SIText", "text": "Inglaterra", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/ver_dd/t", "type": "SIText", "text": cur_ver, "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/mode_dd/t", "type": "SIText", "text": cur_mode, "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/size_dd/t", "type": "SIText", "text": cur_size, "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/date_dd/t", "type": "SIText", "text": "Portugal (Julho 2026)", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/ver/list/0/t", "type": "SIText", "text": "Football Manager 27.0", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/ver/list/1/t", "type": "SIText", "text": "Football Manager 27.1", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/mode/list/0/t", "type": "SIText", "text": "Original", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/mode/list/1/t", "type": "SIText", "text": "Mundo Real", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/mode/list/2/t", "type": "SIText", "text": "O Teu Mundo", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/size/list/0/t", "type": "SIText", "text": "Pequena", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/size/list/1/t", "type": "SIText", "text": "Média", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/size/list/2/t", "type": "SIText", "text": "Grande", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/dd/size/list/3/t", "type": "SIText", "text": "Personalizada", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                            ];
                            let filtered: Vec<Value> = match under {
                                Some(prefix) => {
                                    let p = format!("{prefix}/");
                                    all_texts
                                        .into_iter()
                                        .filter(|el| {
                                            el["path"]
                                                .as_str()
                                                .is_some_and(|path| path.starts_with(&p))
                                        })
                                        .collect()
                                }
                                None => all_texts,
                            };
                            Value::Array(filtered)
                        } else {
                            json!([])
                        }
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_bindings" => json!({
                    "items": [{
                        "path": "0/adv/start",
                        "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxCreateGame" }]
                    }]
                }),
                "ui_press" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    pressed_srv.lock().unwrap().push(p.clone());
                    match p.as_str() {
                        "0/adv/ver_dd" => open_dd_srv.store(1, Ordering::SeqCst),
                        "0/dd/ver/list/1" => {
                            *db_ver_srv.lock().unwrap() = "Football Manager 27.1".to_owned();
                            open_dd_srv.store(0, Ordering::SeqCst);
                        }
                        "0/adv/mode_dd" => open_dd_srv.store(2, Ordering::SeqCst),
                        "0/dd/mode/list/1" => {
                            *mode_srv.lock().unwrap() = "Mundo Real".to_owned();
                            open_dd_srv.store(0, Ordering::SeqCst);
                        }
                        "0/adv/size_dd" => open_dd_srv.store(3, Ordering::SeqCst),
                        "0/dd/size/list/0" => {
                            *db_size_srv.lock().unwrap() = "Pequena".to_owned();
                            open_dd_srv.store(0, Ordering::SeqCst);
                        }
                        "0/adv/nations/en" => eng_srv.store(true, Ordering::SeqCst),
                        "0/adv/start" => stage_srv.store(2, Ordering::SeqCst),
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        // 1. Dry-run reports all 4 dropdown roles and their current Portuguese values.
        let dry = new_career_advanced(&json!({
            "database_version": "Football Manager 27.1",
            "game_mode": "Real World",
            "database_size": "small",
            "nations": ["Inglaterra"],
            "confirm": false,
        }))
        .unwrap();
        assert_eq!(dry["confirmed"], json!(false));
        assert_eq!(dry["database_version"], json!("Football Manager 27.0"));
        assert_eq!(dry["game_mode"], json!("Original"));
        assert_eq!(dry["database_size"], json!("Média"));
        assert_eq!(dry["start_date"], json!("Portugal (Julho 2026)"));
        assert_eq!(dry["dropdowns"][0]["role"], json!("database_version"));
        assert_eq!(dry["dropdowns"][0]["value"], json!("Football Manager 27.0"));
        assert_eq!(dry["dropdowns"][1]["role"], json!("game_mode"));
        assert_eq!(dry["dropdowns"][1]["value"], json!("Original"));
        assert_eq!(dry["dropdowns"][2]["role"], json!("database_size"));
        assert_eq!(dry["dropdowns"][2]["value"], json!("Média"));
        assert_eq!(dry["dropdowns"][3]["role"], json!("start_date"));
        assert_eq!(dry["dropdowns"][3]["value"], json!("Portugal (Julho 2026)"));
        assert!(pressed.lock().unwrap().is_empty());

        // 2. Confirmed run applies game_mode -> database_version -> database_size ("small" -> "Pequena")
        //    -> nations -> start.
        let run = new_career_advanced(&json!({
            "database_version": "Football Manager 27.1",
            "game_mode": "Real World",
            "database_size": "small",
            "nations": ["Inglaterra"],
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(run["confirmed"], json!(true));
        assert_eq!(run["screen"], json!(WORLD_CREATION));
        assert_eq!(run["game_mode"], json!("Mundo Real"));
        assert_eq!(run["database_version"], json!("Football Manager 27.1"));
        assert_eq!(run["database_size"], json!("Pequena"));
        assert_eq!(run["start_date"], json!("Portugal (Julho 2026)"));
        assert_eq!(run["added_nations"], json!(["Inglaterra"]));
        assert_eq!(
            *pressed.lock().unwrap(),
            vec![
                "0/adv/mode_dd",
                "0/dd/mode/list/1",
                "0/adv/ver_dd",
                "0/dd/ver/list/1",
                "0/adv/size_dd",
                "0/dd/size/list/0",
                "0/adv/nations/en",
                "0/adv/start",
            ]
        );
        assert_eq!(*game_mode.lock().unwrap(), "Mundo Real");
        assert_eq!(*db_version.lock().unwrap(), "Football Manager 27.1");
        assert_eq!(*db_size.lock().unwrap(), "Pequena");
        assert!(england_selected.load(Ordering::SeqCst));
    }

    #[test]
    fn new_career_advanced_selects_game_mode_radio_button_bilingually() {
        use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
        use std::sync::{
            Arc, Mutex,
            atomic::{AtomicU8, Ordering},
        };

        let stage = Arc::new(AtomicU8::new(1));
        // 0 = Original, 1 = Mundo Real, 2 = O Teu Mundo
        let selected_mode = Arc::new(AtomicU8::new(0));
        let pressed = Arc::new(Mutex::new(Vec::<String>::new()));

        let stage_srv = stage.clone();
        let mode_srv = selected_mode.clone();
        let pressed_srv = pressed.clone();

        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            let st = stage_srv.load(Ordering::SeqCst);
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let panels = if st == 1 {
                        json!(["GameCreationAdvancedSetupScreen"])
                    } else {
                        json!([WORLD_CREATION])
                    };
                    json!({ "phase": "main_menu", "open_panels": panels })
                }
                "ui_find" => {
                    let kind = req["type"].as_str();
                    let under = req["under"].as_str();
                    let matches = if st == 1 {
                        if kind == Some("SIButton") {
                            json!([{
                                "path": "0/adv/start", "name": GAME_START_BUTTON,
                                "type": "SIButton", "shown": true, "enabled": true,
                                "children": 1, "ancestors": ["Footer"], "classes": []
                            }])
                        } else if kind == Some("SIRadioButton") {
                            let cur = mode_srv.load(Ordering::SeqCst);
                            json!([
                                {
                                    "path": "0/adv/modes/0", "name": "ModeOrig",
                                    "type": "SIRadioButton", "value": if cur == 0 { "true" } else { "false" },
                                    "shown": true, "enabled": true, "children": 1,
                                    "ancestors": ["GameModeSelector"], "classes": []
                                },
                                {
                                    "path": "0/adv/modes/1", "name": "ModeReal",
                                    "type": "SIRadioButton", "value": if cur == 1 { "true" } else { "false" },
                                    "shown": true, "enabled": true, "children": 1,
                                    "ancestors": ["GameModeSelector"], "classes": []
                                },
                                {
                                    "path": "0/adv/modes/2", "name": "ModeYour",
                                    "type": "SIRadioButton", "value": if cur == 2 { "true" } else { "false" },
                                    "shown": true, "enabled": true, "children": 1,
                                    "ancestors": ["GameModeSelector"], "classes": []
                                }
                            ])
                        } else if kind == Some("SIText") {
                            let all_texts = vec![
                                json!({ "path": "0/adv/modes/0/t", "type": "SIText", "text": "Original", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/modes/1/t", "type": "SIText", "text": "Mundo Real", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                                json!({ "path": "0/adv/modes/2/t", "type": "SIText", "text": "O Teu Mundo", "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [] }),
                            ];
                            let filtered: Vec<Value> = match under {
                                Some(prefix) => {
                                    let p = format!("{prefix}/");
                                    all_texts
                                        .into_iter()
                                        .filter(|el| {
                                            el["path"]
                                                .as_str()
                                                .is_some_and(|path| path.starts_with(&p))
                                        })
                                        .collect()
                                }
                                None => all_texts,
                            };
                            Value::Array(filtered)
                        } else {
                            json!([])
                        }
                    } else {
                        json!([])
                    };
                    json!({ "matches": matches })
                }
                "ui_bindings" => json!({
                    "items": [{
                        "path": "0/adv/start",
                        "events": [{ "type": "GenericActionEventContext", "event_name": "EventFmxCreateGame" }]
                    }]
                }),
                "ui_press" => {
                    let p = req["path"].as_str().unwrap().to_owned();
                    pressed_srv.lock().unwrap().push(p.clone());
                    match p.as_str() {
                        "0/adv/modes/2" => mode_srv.store(2, Ordering::SeqCst),
                        "0/adv/start" => stage_srv.store(2, Ordering::SeqCst),
                        other => panic!("unexpected press {other}"),
                    }
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id, "ok": true, "result": result }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());

        let dry = new_career_advanced(&json!({ "game_mode": "Your World" })).unwrap();
        assert_eq!(dry["game_mode"], json!("Original"));
        assert_eq!(dry["options"], json!([]));

        let run = new_career_advanced(&json!({
            "game_mode": "Your World",
            "confirm": true,
        }))
        .unwrap();
        assert_eq!(run["game_mode"], json!("O Teu Mundo"));
        assert_eq!(run["screen"], json!(WORLD_CREATION));
        assert_eq!(
            *pressed.lock().unwrap(),
            vec!["0/adv/modes/2", "0/adv/start"]
        );
        assert_eq!(selected_mode.load(Ordering::SeqCst), 2);
    }

    /// One element for the scripted screens below, with the fields `fake::element` leaves at
    /// their defaults.
    fn scripted(
        path: &str,
        name: Option<&str>,
        kind: &str,
        text: Option<&str>,
        ancestors: &[&str],
        extra: Value,
    ) -> Value {
        let mut el = crate::game::ui::fake::element(path, name, kind, text, ancestors);
        if let (Some(el), Value::Object(extra)) = (el.as_object_mut(), extra) {
            el.extend(extra);
        }
        el
    }

    /// A nation row of one league tab: `(nation, league, remove button enabled)`.
    type TabRow = (String, String, bool);

    /// FM 27's Advanced Setup nations table with its men's and women's league tabs, as measured
    /// live: each tab keeps its own table; a nation playing only the other tab's leagues lists with
    /// "Nenhuma" and a disabled remove button; removing on one tab drops only that tab's leagues
    /// while the other tab keeps some, and the whole nation otherwise.
    struct LeagueTabs {
        active: usize,
        tabs: [Vec<TabRow>; 2],
        /// The first row the streamed table shows, set by its scroll view (one row per 240).
        first: usize,
        /// How many rows show at once (`usize::MAX` for the whole table).
        page: usize,
        /// A nation whose other tab refuses removal once one tab removed its leagues, as for the
        /// last playable nation.
        lock_after_remove: Option<String>,
        pressed: Vec<String>,
    }

    impl LeagueTabs {
        fn new(tabs: [Vec<TabRow>; 2]) -> Self {
            LeagueTabs {
                active: 0,
                tabs,
                first: 0,
                page: usize::MAX,
                lock_after_remove: None,
                pressed: Vec::new(),
            }
        }

        fn scroll(&mut self, value: f64) {
            let len = self.tabs[self.active].len();
            let last = len.saturating_sub(self.page.min(len));
            self.first = ((value / 240.0) as usize).min(last);
        }

        fn elements(&self) -> Vec<Value> {
            let mut out = vec![scripted(
                "0/tbl",
                None,
                "SIScrollView",
                None,
                &["NationsTableGameCreation"],
                json!({}),
            )];
            for (index, (path, anchor)) in
                [("0/tabs/m", "MansOption"), ("0/tabs/w", "WomansOption")]
                    .into_iter()
                    .enumerate()
            {
                let classes = if index == self.active {
                    json!([ACTIVE_TAB_CLASS])
                } else {
                    json!([])
                };
                out.push(scripted(
                    path,
                    None,
                    "SIButton",
                    None,
                    &[anchor],
                    json!({ "classes": classes }),
                ));
            }
            for (i, (nation, league, enabled)) in self.tabs[self.active]
                .iter()
                .enumerate()
                .skip(self.first)
                .take(self.page)
            {
                let row = format!("0/tbl/r{i}");
                out.push(scripted(
                    &format!("{row}/a/b/c/d/e/f/g/h"),
                    Some("primary-text"),
                    "SIText",
                    Some(nation),
                    &["NationLink", "AddRemoveNationsCell"],
                    json!({}),
                ));
                out.push(scripted(
                    &format!("{row}/rm"),
                    Some("buttons-controls-pc-default"),
                    "SIButton",
                    None,
                    &["AddRemoveOptionsCell"],
                    json!({ "enabled": enabled }),
                ));
                out.push(scripted(
                    &format!("{row}/dd"),
                    None,
                    "SIDropdown",
                    None,
                    &["AddRemoveLeagueRuleGroupCell"],
                    json!({}),
                ));
                out.push(scripted(
                    &format!("{row}/dd/t"),
                    None,
                    "SIText",
                    Some(league),
                    &[],
                    json!({}),
                ));
            }
            out
        }

        fn press(&mut self, path: &str) {
            self.pressed.push(path.to_owned());
            match path {
                "0/tabs/m" => self.active = 0,
                "0/tabs/w" => self.active = 1,
                _ => {
                    let index: usize = path
                        .strip_prefix("0/tbl/r")
                        .and_then(|rest| rest.strip_suffix("/rm"))
                        .and_then(|i| i.parse().ok())
                        .unwrap_or_else(|| panic!("unexpected press {path}"));
                    let (nation, _, enabled) = self.tabs[self.active][index].clone();
                    assert!(enabled, "pressed the disabled remove button of {nation}");
                    let other = 1 - self.active;
                    if self.tabs[other]
                        .iter()
                        .any(|(n, _, on)| *n == nation && *on)
                    {
                        self.tabs[self.active][index] = (nation.clone(), "Nenhuma".into(), false);
                        if self.lock_after_remove.as_deref() == Some(nation.as_str()) {
                            for row in self.tabs[other].iter_mut().filter(|r| r.0 == nation) {
                                row.2 = false;
                            }
                        }
                    } else {
                        for tab in &mut self.tabs {
                            tab.retain(|(n, _, _)| *n != nation);
                        }
                    }
                }
            }
        }
    }

    fn row(nation: &str, league: &str, on: bool) -> TabRow {
        (nation.to_owned(), league.to_owned(), on)
    }

    /// A bridge serving `screen`'s nations table: finds, presses and the table's scroll view.
    fn league_tabs_server(
        screen: &std::sync::Arc<std::sync::Mutex<LeagueTabs>>,
    ) -> crate::game::bridge::tests::ScriptedServer {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        let srv = screen.clone();
        ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut screen = srv.lock().unwrap();
            let result = match req["op"].as_str().unwrap() {
                "ui_find" => crate::game::ui::fake::find(&screen.elements(), &req),
                "ui_press" => {
                    screen.press(req["path"].as_str().unwrap());
                    json!({ "pressed": true })
                }
                "ui_set_value" => {
                    assert_eq!(req["path"], json!("0/tbl"));
                    screen.scroll(req["value"].as_f64().unwrap());
                    json!({ "value": req["value"], "max": 2400.0 })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        })
    }

    #[test]
    fn advanced_setup_reads_and_removes_leagues_on_both_tabs() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        // The world of the playthrough: England in both, the USA only in women's leagues.
        let screen = Arc::new(Mutex::new(LeagueTabs::new([
            vec![
                row("Inglaterra", "Sky Bet League Two e superiores", true),
                row("E.U.A.", "Nenhuma", false),
            ],
            vec![
                row(
                    "Inglaterra",
                    "Barclays Women's Super League 2 e superiores",
                    true,
                ),
                row("E.U.A.", "Apenas a National Women's Soccer League", true),
            ],
        ])));
        let server = league_tabs_server(&screen);
        let _env = BridgeEnv::set(server.addr());

        let rows = advanced_setup::read_league_rows().unwrap();
        assert_eq!(
            advanced_setup::league_rows_json(&rows),
            json!({
                "men": [
                    { "nation": "Inglaterra", "league": "Sky Bet League Two e superiores", "active": true },
                    { "nation": "E.U.A.", "league": "Nenhuma", "active": false },
                ],
                "women": [
                    { "nation": "Inglaterra", "league": "Barclays Women's Super League 2 e superiores", "active": true },
                    { "nation": "E.U.A.", "league": "Apenas a National Women's Soccer League", "active": true },
                ],
            })
        );
        assert_eq!(
            advanced_setup::active_nations(&rows),
            vec!["Inglaterra", "E.U.A."]
        );
        assert_eq!(
            screen.lock().unwrap().active,
            0,
            "the men's tab shows again"
        );

        let available: Vec<String> = vec!["Inglaterra".into(), "E.U.A.".into()];
        // The USA plays no men's leagues: removing only those is refused, naming the tab.
        let error =
            advanced_setup::remove_nation_leagues("E.U.A.", &[MENS], &available).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert_eq!(error.details.as_deref().unwrap()["tabs"], json!(["men"]));

        // England keeps its men's leagues and drops its women's.
        let (label, genders) =
            advanced_setup::remove_nation_leagues("Inglaterra", &[WOMENS], &available).unwrap();
        assert_eq!((label.as_str(), genders), ("Inglaterra", vec![WOMENS]));
        {
            let screen = screen.lock().unwrap();
            assert_eq!(screen.active, 0, "the men's tab shows again");
            assert_eq!(
                screen.tabs[0][0],
                row("Inglaterra", "Sky Bet League Two e superiores", true)
            );
            assert_eq!(screen.tabs[1][0], row("Inglaterra", "Nenhuma", false));
        }

        // Deselecting the USA as a nation skips the disabled men's row and removes it on the
        // women's tab, which drops it from both tables.
        let (label, genders) =
            advanced_setup::remove_nation_leagues("E.U.A.", &[MENS, WOMENS], &available).unwrap();
        assert_eq!((label.as_str(), genders), ("E.U.A.", vec![WOMENS]));
        {
            let screen = screen.lock().unwrap();
            assert!(screen.tabs.iter().flatten().all(|(n, _, _)| n != "E.U.A."));
        }

        let error = advanced_setup::remove_nation_leagues("Brasil", &[MENS, WOMENS], &available)
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert_eq!(
            error.details.as_deref().unwrap()["step"],
            json!("deselect_nations")
        );
    }

    /// Finding 6 of PR #169: the table keeps the offset of an earlier scan. Every scan starts
    /// from the top, and each row's league is read on the page that shows it.
    #[test]
    fn league_rows_are_read_from_the_tables_top_with_each_pages_leagues() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        let men: Vec<TabRow> = ["Inglaterra", "Escócia", "País de Gales", "Irlanda do Norte"]
            .iter()
            .enumerate()
            .map(|(i, n)| row(n, &format!("Liga {i}"), true))
            .collect();
        let women: Vec<TabRow> = men
            .iter()
            .map(|(n, l, _)| row(n, &format!("{l} Feminina"), true))
            .collect();
        let mut tabs = LeagueTabs::new([men, women]);
        tabs.page = 2;
        tabs.first = 2; // left scrolled down by an earlier scan
        let screen = Arc::new(Mutex::new(tabs));
        let server = league_tabs_server(&screen);
        let _env = BridgeEnv::set(server.addr());

        let rows = advanced_setup::read_league_rows().unwrap();
        let men: Vec<(String, Option<String>)> = rows
            .iter()
            .filter(|r| r.gender == MENS)
            .map(|r| (r.nation.clone(), r.league.clone()))
            .collect();
        assert_eq!(
            men,
            vec![
                ("Inglaterra".to_owned(), Some("Liga 0".to_owned())),
                ("Escócia".to_owned(), Some("Liga 1".to_owned())),
                ("País de Gales".to_owned(), Some("Liga 2".to_owned())),
                ("Irlanda do Norte".to_owned(), Some("Liga 3".to_owned())),
            ],
            "every row, from the top, with the league of its own page"
        );
        assert_eq!(rows.iter().filter(|r| r.gender == WOMENS).count(), 4);
        assert!(rows.iter().all(|r| r.league.is_some()));
        assert_eq!(screen.lock().unwrap().first, 0, "the scan ends at the top");
    }

    /// Finding 5 of PR #169: a tab that refuses after another removed leaves the nation playable,
    /// which is an error naming that tab, not a deselected nation.
    #[test]
    fn a_tab_refusing_after_a_removal_is_reported_not_swallowed() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        let mut tabs = LeagueTabs::new([
            vec![row("Inglaterra", "Premier League", true)],
            vec![row("Inglaterra", "Women's Super League", true)],
        ]);
        tabs.lock_after_remove = Some("Inglaterra".to_owned());
        let screen = Arc::new(Mutex::new(tabs));
        let server = league_tabs_server(&screen);
        let _env = BridgeEnv::set(server.addr());

        let available = vec!["Inglaterra".to_owned()];
        let error =
            advanced_setup::remove_nation_leagues("Inglaterra", &[MENS, WOMENS], &available)
                .unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        let details = error.details.as_deref().unwrap();
        assert_eq!(details["nation"], json!("Inglaterra"));
        assert_eq!(details["removed"], json!(["men"]));
        assert_eq!(details["tabs"], json!(["women"]));
        assert!(error.message.contains("women"), "{}", error.message);
        let screen = screen.lock().unwrap();
        assert_eq!(screen.active, 0, "the men's tab shows again");
        assert_eq!(
            screen.tabs[1][0],
            row("Inglaterra", "Women's Super League", false)
        );
    }

    /// Finding 1 of PR #169: on the nations table a wanted nation that some tab plays is already
    /// selected (E.U.A., women's only, with a disabled men's button); one no tab lists goes to the
    /// add-nations modal. The table's buttons are never pressed to add.
    #[test]
    fn a_nation_active_on_either_tab_is_not_added_again() {
        let league = |gender, nation: &str, active| advanced_setup::LeagueRow {
            gender,
            nation: nation.to_owned(),
            league: None,
            active,
        };
        let rows = vec![
            league(MENS, "Inglaterra", true),
            league(MENS, "E.U.A.", false),
            league(WOMENS, "Inglaterra", true),
            league(WOMENS, "E.U.A.", true),
        ];
        let want =
            |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
        assert!(advanced_setup::nations_to_add(&rows, &want(&["E.U.A.", "inglaterra"])).is_empty());
        assert_eq!(
            advanced_setup::nations_to_add(&rows, &want(&["E.U.A.", "Brasil", "Portugal"])),
            want(&["Brasil", "Portugal"])
        );
        // Listed on the men's tab only with a disabled button and nowhere active: add it.
        let inactive = vec![league(MENS, "Escócia", false)];
        assert_eq!(
            advanced_setup::nations_to_add(&inactive, &want(&["Escócia"])),
            want(&["Escócia"])
        );
    }

    #[test]
    fn a_league_dropdown_gender_reads_in_any_language() {
        assert_eq!(advanced_club::gender_of("Homens"), Some(MENS));
        assert_eq!(advanced_club::gender_of(" Women "), Some(WOMENS));
        assert_eq!(advanced_club::gender_of("Mulheres"), Some(WOMENS));
        assert_eq!(advanced_club::gender_of("Premier League"), None);
    }

    #[test]
    fn a_career_in_creation_is_told_from_its_screens() {
        assert!(creating_career(&[
            "GameWorldBackground",
            ADVANCED_CHOOSE_TEAM
        ]));
        assert!(creating_career(&[PROFILES]));
        assert!(!creating_career(&["PortalScreen", "Watermark"]));
    }

    /// A league of the Advanced Setup team choice screen's dropdown: `(nation, gender rows)`,
    /// each gender row `(label, competitions)`. A nation with one `None` gender has no gender
    /// level: its competitions list straight under it.
    type LeagueTree = Vec<(&'static str, Vec<(Option<&'static str>, Vec<&'static str>)>)>;

    /// FM 27's `GameCreationAdvancedSetupChooseTeamScreen`, as measured live on 2026-12-09.
    struct ChooseTeam {
        /// 0 = team choice, 1 = profiles, 2 = world creation.
        stage: u8,
        club_tab: bool,
        tree: LeagueTree,
        /// The header: `(gender, nation, competition)`.
        header: (String, String, String),
        /// The open list: `None` closed, else the indices drilled so far (nation, gender).
        open: Option<Vec<usize>>,
        /// The club table's scroll offset, which the game keeps between leagues.
        offset: f64,
        selected: Option<usize>,
        /// The game leaves the header's gender as it was (a gender row that did not take).
        stale_gender: bool,
        pressed: Vec<String>,
    }

    const CLUB_MAX: f64 = 600.0;

    impl ChooseTeam {
        fn clubs(&self) -> Vec<String> {
            match self.header.2.as_str() {
                "Premier League" => ["Aston Villa", "Bournemouth", "Arsenal", "Chelsea"]
                    .map(str::to_owned)
                    .to_vec(),
                comp => vec![format!("{comp} A"), format!("{comp} B")],
            }
        }

        /// The rows of the open list: `(label, opens a nested list)`.
        fn list(&self) -> Option<Vec<(String, bool)>> {
            let open = self.open.as_ref()?;
            let rows = match open.as_slice() {
                [] => self
                    .tree
                    .iter()
                    .map(|(n, _)| (n.to_string(), true))
                    .collect(),
                [n] => {
                    let genders = &self.tree[*n].1;
                    match genders.as_slice() {
                        [(None, comps)] => comps.iter().map(|c| (c.to_string(), false)).collect(),
                        _ => genders
                            .iter()
                            .map(|(g, _)| (g.unwrap().to_owned(), true))
                            .collect(),
                    }
                }
                [n, g] => self.tree[*n].1[*g]
                    .1
                    .iter()
                    .map(|c| (c.to_string(), false))
                    .collect(),
                _ => unreachable!(),
            };
            Some(rows)
        }

        fn elements(&self) -> Vec<Value> {
            let setter = "AdvancedSelectionClubSetter";
            let dropdown = "SelectedleagueDropdown";
            match self.stage {
                0 => {}
                1 => {
                    return vec![
                        scripted(
                            "0/prof/p0",
                            None,
                            "SIRadioButton",
                            None,
                            &[],
                            json!({ "value": "true" }),
                        ),
                        scripted(
                            "0/prof/p0/fn",
                            Some(PROFILE_FIRST_NAME),
                            "SIText",
                            Some("Aurelio"),
                            &[],
                            json!({}),
                        ),
                        // After Advanced Setup the start game button takes the start career
                        // button's place.
                        scripted(
                            "0/prof/start",
                            Some(NEXT_BUTTON),
                            "SIButton",
                            None,
                            &[START_CAREER_ANCESTOR, START_GAME_ANCESTOR],
                            json!({}),
                        ),
                    ];
                }
                _ => return Vec::new(),
            }
            let mut els = vec![scripted(
                "0/tabs/club",
                Some("ClubTabButton"),
                "SIButton",
                None,
                &[],
                json!({}),
            )];
            if !self.club_tab {
                return els;
            }
            let (gender, nation, comp) = &self.header;
            els.extend([
                scripted(
                    "0/club/dd",
                    None,
                    "SIDropdown",
                    None,
                    &[dropdown, setter],
                    json!({}),
                ),
                scripted(
                    "0/club/dd/g",
                    None,
                    "SIText",
                    Some(gender),
                    &["GenderSwitch", dropdown, setter],
                    json!({}),
                ),
                scripted(
                    "0/club/dd/n",
                    Some("NationName"),
                    "SIText",
                    Some(nation),
                    &[dropdown, setter],
                    json!({}),
                ),
                scripted(
                    "0/club/dd/c",
                    Some("CompName"),
                    "SIText",
                    Some(comp),
                    &[dropdown, setter],
                    json!({}),
                ),
                scripted(
                    "0/club/sv",
                    None,
                    "SIScrollView",
                    None,
                    &[setter],
                    json!({}),
                ),
                scripted(
                    "0/club/next",
                    None,
                    "SIButton",
                    None,
                    &["ClubNext"],
                    json!({ "enabled": self.selected.is_some() }),
                ),
            ]);
            for (i, (label, nested)) in self.list().unwrap_or_default().iter().enumerate() {
                let row = format!("0/popup/list/r{i}");
                els.push(scripted(&row, None, "DropdownRow", None, &[], json!({})));
                els.push(scripted(
                    &format!("{row}/t"),
                    None,
                    "SIText",
                    Some(label),
                    &[],
                    json!({}),
                ));
                if *nested {
                    els.push(scripted(
                        &format!("{row}/child"),
                        Some(CHILD_DROPDOWN),
                        "SIButton",
                        None,
                        &[],
                        json!({}),
                    ));
                }
            }
            // Two rows show at a time; the second half of the table from half its range on.
            let clubs = self.clubs();
            let first = if self.offset >= CLUB_MAX / 2.0 { 2 } else { 0 };
            for (i, club) in clubs.iter().enumerate().skip(first).take(2) {
                let row = format!("0/club/sv/rows/r{i}");
                els.push(scripted(
                    &format!("{row}/link/t"),
                    Some("primary-text"),
                    "SIText",
                    Some(club),
                    &["ClubLink", setter],
                    json!({}),
                ));
                let on = if self.selected == Some(i) {
                    "true"
                } else {
                    "false"
                };
                els.push(scripted(
                    &format!("{row}/radio"),
                    None,
                    "Toggle",
                    None,
                    &[setter],
                    json!({ "value": on }),
                ));
            }
            if let Some(i) = self.selected {
                els.push(scripted(
                    "0/club/head/t",
                    Some("text"),
                    "SIText",
                    Some(&clubs[i]),
                    &["IconAndName", "ClubSelected"],
                    json!({}),
                ));
            }
            els
        }

        fn press(&mut self, path: &str) {
            self.pressed.push(path.to_owned());
            match path {
                "0/tabs/club" => self.club_tab = true,
                "0/club/dd" => self.open = Some(Vec::new()),
                "0/club/next" => self.stage = 1,
                "0/prof/start" => self.stage = 2,
                _ => {
                    if let Some(rest) = path.strip_prefix("0/popup/list/r") {
                        let (index, child) = match rest.strip_suffix("/child") {
                            Some(i) => (i.parse::<usize>().unwrap(), true),
                            None => (rest.parse().unwrap(), false),
                        };
                        let open = self.open.as_mut().expect("a row of a closed list");
                        if child {
                            open.push(index);
                            return;
                        }
                        let open = self.open.take().unwrap();
                        let (nation, genders) = &self.tree[open[0]];
                        let (gender, comps) = &genders[*open.get(1).unwrap_or(&0)];
                        if !self.stale_gender {
                            self.header.0 = gender.unwrap_or("Homens").to_owned();
                        }
                        self.header.1 = nation.to_string();
                        self.header.2 = comps[index].to_owned();
                        self.selected = None;
                        return;
                    }
                    let i = path
                        .strip_prefix("0/club/sv/rows/r")
                        .and_then(|r| r.strip_suffix("/radio"))
                        .and_then(|i| i.parse().ok())
                        .unwrap_or_else(|| panic!("unexpected press {path}"));
                    self.selected = Some(i);
                }
            }
        }
    }

    fn choose_team_server(
        screen: &std::sync::Arc<std::sync::Mutex<ChooseTeam>>,
    ) -> crate::game::bridge::tests::ScriptedServer {
        use crate::game::bridge::tests::{ScriptedServer, id_of};
        let srv = screen.clone();
        ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut s = srv.lock().unwrap();
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    let panel = [ADVANCED_CHOOSE_TEAM, PROFILES, WORLD_CREATION][s.stage as usize];
                    json!({ "phase": "in_game", "flow_state": "AddingHumanManager", "open_panels": ["GameWorldBackground", panel] })
                }
                "ui_find" => crate::game::ui::fake::find(&s.elements(), &req),
                "ui_set_value" => match req["path"].as_str().unwrap() {
                    "0/popup" => json!({ "value": 0.0, "max": 0.0 }),
                    "0/club/sv" => {
                        let value = req["value"].as_f64().unwrap();
                        assert!(
                            (0.0..=CLUB_MAX).contains(&value),
                            "scrolled the club table to {value}, past its range"
                        );
                        s.offset = value;
                        json!({ "value": value, "max": CLUB_MAX })
                    }
                    other => panic!("unexpected scroll {other}"),
                },
                "ui_press" => {
                    s.press(req["path"].as_str().unwrap());
                    json!({ "pressed": true })
                }
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        })
    }

    #[test]
    fn new_career_club_on_the_advanced_choose_team_screen_over_scripted_bridge() {
        use crate::game::bridge::tests::BridgeEnv;
        use std::sync::{Arc, Mutex};

        let tree: LeagueTree = vec![
            (
                "Inglaterra",
                vec![
                    (Some("Homens"), vec!["Premier League", "Championship"]),
                    (Some("Mulheres"), vec!["Women's Super League"]),
                ],
            ),
            // Women's leagues only: one gender row.
            ("E.U.A.", vec![(Some("Mulheres"), vec!["NWSL"])]),
            // A language whose gender labels have no id yet.
            (
                "France",
                vec![
                    (Some("Hommes"), vec!["Ligue 1"]),
                    (Some("Femmes"), vec!["D1 Arkema"]),
                ],
            ),
            // No gender level: the competitions list straight under the nation.
            ("Gibraltar", vec![(None, vec!["National League"])]),
        ];
        // The nation tab shows; the dropdown remembers a women's league; the club table is still
        // scrolled down from an earlier league.
        let screen = Arc::new(Mutex::new(ChooseTeam {
            stage: 0,
            club_tab: false,
            tree,
            header: (
                "Mulheres".into(),
                "Inglaterra".into(),
                "Women's Super League".into(),
            ),
            open: None,
            offset: CLUB_MAX,
            selected: None,
            stale_gender: false,
            pressed: Vec::new(),
        }));
        let server = choose_team_server(&screen);
        let _env = BridgeEnv::set(server.addr());
        let restart = |s: &Arc<Mutex<ChooseTeam>>| {
            let mut s = s.lock().unwrap();
            s.stage = 0;
            s.selected = None;
            // A refused choice leaves the list open; the caller closes it before a retry.
            s.open = None;
            s.pressed.clear();
        };

        // The game says in_game here, but no career exists yet: begin points at the club tool.
        let error = begin(&json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed);
        assert!(error.next_step.contains("game_new_career_club"));

        // The quick start's arguments are refused before anything is pressed.
        for args in [
            json!({ "continent": "Europa" }),
            json!({ "random_nation": true }),
            json!({ "random_league": true }),
        ] {
            let error = choose_club(&args).unwrap_err();
            assert_eq!(error.code, Code::InvalidArgument, "{args}");
            assert!(error.message.contains("quick start"), "{}", error.message);
        }
        let error = choose_club(&json!({ "gender": "mixed" })).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(screen.lock().unwrap().pressed.is_empty());

        // Men's Premier League by name: the club tab opens, the dropdown drills Inglaterra →
        // Homens → Premier League, and the club table is read from its top.
        let out = choose_club(&json!({
            "nation": "Inglaterra",
            "gender": "men",
            "league": "Premier League",
            "club": "Arsenal",
        }))
        .unwrap();
        assert_eq!(out["club"], json!("Arsenal"));
        assert_eq!(out["nation"]["nation"], json!("Inglaterra"));
        assert_eq!(out["gender"], json!("Homens"));
        assert_eq!(out["league"], json!("Premier League"));
        assert_eq!(out["game_setup"], Value::Null);
        assert_eq!(out["profile"], json!("Aurelio"));
        assert_eq!(out["screen"], json!(WORLD_CREATION));
        assert_eq!(
            screen.lock().unwrap().pressed,
            vec![
                "0/tabs/club",
                "0/club/dd",
                "0/popup/list/r0/child",
                "0/popup/list/r0/child",
                "0/popup/list/r0",
                "0/club/sv/rows/r2/radio",
                "0/club/next",
                "0/prof/start",
            ]
        );

        // A club the league does not list names every club of the table.
        restart(&screen);
        let error = choose_club(&json!({ "club": "Zzz United" })).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert_eq!(
            error.details.as_deref().unwrap()["options"],
            json!(["Aston Villa", "Bournemouth", "Arsenal", "Chelsea"])
        );

        // The table was left scrolled down: the first club is found from the top again.
        restart(&screen);
        screen.lock().unwrap().offset = CLUB_MAX;
        let out = choose_club(&json!({ "club": "Aston Villa" })).unwrap();
        assert_eq!(out["club"], json!("Aston Villa"));

        // Finding 2: shown women's football says nothing about a new nation; France falls back
        // to men's, found by its rows' order since "Hommes" has no label id yet (finding 4).
        restart(&screen);
        screen.lock().unwrap().header = (
            "Mulheres".into(),
            "Inglaterra".into(),
            "Women's Super League".into(),
        );
        let out = choose_club(&json!({ "nation": "France", "club": "Ligue 1 B" })).unwrap();
        assert_eq!(out["gender"], json!("Hommes"));
        assert_eq!(out["league"], json!("Ligue 1"));
        restart(&screen);
        let out = choose_club(&json!({ "nation": "France", "gender": "women" })).unwrap();
        assert_eq!(out["gender"], json!("Femmes"));
        assert_eq!(out["league"], json!("D1 Arkema"));

        // A nation playing one gender only: its sole row, with no gender asked.
        restart(&screen);
        let out = choose_club(&json!({ "nation": "E.U.A." })).unwrap();
        assert_eq!(out["gender"], json!("Mulheres"));
        assert_eq!(out["league"], json!("NWSL"));
        // ...but asking the gender it does not play names the one it does.
        restart(&screen);
        let error = choose_club(&json!({ "nation": "E.U.A.", "gender": "men" })).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert_eq!(
            error.details.as_deref().unwrap()["options"],
            json!(["Mulheres"])
        );

        // Without a gender level the competitions list under the nation; the gender is the
        // header's once the league shows.
        restart(&screen);
        let out = choose_club(&json!({ "nation": "Gibraltar" })).unwrap();
        assert_eq!(out["gender"], json!("Homens"));
        assert_eq!(out["league"], json!("National League"));

        // The same, with the possessive header FM27 draws for a women's league: asking for
        // women's is accepted because the header now reads as women's.
        restart(&screen);
        screen.lock().unwrap().header = (
            "Women's".into(),
            "Gibraltar".into(),
            "National League".into(),
        );
        let out = choose_club(&json!({ "gender": "women" })).unwrap();
        assert_eq!(out["gender"], json!("Women's"));
        assert_eq!(out["league"], json!("National League"));

        // Finding 2: the dropdown must show the gender picked, not only the nation and league.
        restart(&screen);
        {
            let mut s = screen.lock().unwrap();
            s.header = (
                "Homens".into(),
                "Inglaterra".into(),
                "Premier League".into(),
            );
            s.stale_gender = true;
        }
        let error = choose_club(&json!({ "gender": "women" })).unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert_eq!(error.details.as_deref().unwrap()["step"], json!("league"));
    }

    #[test]
    fn a_gender_argument_reads_as_men_or_women() {
        let parse = |g: &str| advanced_club::parse_gender(&json!({ "gender": g }));
        assert_eq!(parse("men").unwrap(), Some(MENS));
        assert_eq!(parse(" Women's ").unwrap(), Some(WOMENS));
        assert_eq!(parse("female").unwrap(), Some(WOMENS));
        assert_eq!(advanced_club::parse_gender(&json!({})).unwrap(), None);
        assert_eq!(parse("mixed").unwrap_err().code, Code::InvalidArgument);
    }

    #[test]
    fn a_gender_row_is_picked_by_label_or_by_its_place() {
        let rows = |ls: &[&str]| -> Vec<String> { ls.iter().map(|l| (*l).to_owned()).collect() };
        let pt = rows(&["Homens", "Mulheres"]);
        assert_eq!(
            advanced_club::gender_row(&pt, Some(WOMENS), MENS).unwrap(),
            1
        );
        assert_eq!(advanced_club::gender_row(&pt, None, MENS).unwrap(), 0);
        assert_eq!(advanced_club::gender_row(&pt, None, WOMENS).unwrap(), 1);
        // English, in either order the game might list them.
        let en = rows(&["Women", "Men"]);
        assert_eq!(advanced_club::gender_row(&en, Some(MENS), MENS).unwrap(), 1);
        // FM27's team choice screen draws the possessive form, alone for a one-gender nation.
        let possessive = rows(&["Women's"]);
        assert_eq!(
            advanced_club::gender_row(&possessive, Some(WOMENS), MENS).unwrap(),
            0
        );
        // Women's first: the men-first positional fallback would pick the wrong row here, so
        // these pin the possessive labels themselves.
        let reversed = rows(&["Women's", "Men's"]);
        assert_eq!(
            advanced_club::gender_row(&reversed, Some(WOMENS), MENS).unwrap(),
            0
        );
        assert_eq!(
            advanced_club::gender_row(&reversed, Some(MENS), MENS).unwrap(),
            1
        );
        // No label id yet: men's first, as the league tabs.
        let nl = rows(&["Mannen", "Vrouwen"]);
        assert_eq!(
            advanced_club::gender_row(&nl, Some(WOMENS), MENS).unwrap(),
            1
        );
        // One row: taken when no gender is asked, refused when the other is.
        let one = rows(&["Mulheres"]);
        assert_eq!(advanced_club::gender_row(&one, None, MENS).unwrap(), 0);
        let error = advanced_club::gender_row(&one, Some(MENS), MENS).unwrap_err();
        assert_eq!(
            error.details.as_deref().unwrap()["options"],
            json!(["Mulheres"])
        );
    }
}
