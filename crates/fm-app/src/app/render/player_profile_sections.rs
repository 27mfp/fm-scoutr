//! Read-only, structured player details from the archived snapshot JSON.
//! There is no second read of the .fm file, and the table remains mounted under the drawer.
use super::super::*;
use crate::app::player_profile_data::{
    ATTRIBUTE_GROUPS, AttributeGroup, HIDDEN_ATTRIBUTES, ProfileSection, attribute_label,
};
use serde_json::{Map, Value};

impl FmScoutr {
    pub(crate) fn render_profile_sections(
        &self,
        json: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.player_profile_section;
        let raw = self.player_profile_all_fields;
        let mut navigation = h_flex()
            .gap_1()
            .items_center()
            .flex_wrap()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for (index, section) in ProfileSection::ALL.into_iter().enumerate() {
            let button = Button::new(("player-profile-section", index))
                .small()
                .compact()
                .label(section.label());
            let button = if !raw && selected == section {
                button.primary()
            } else {
                button.ghost()
            };
            navigation = navigation.child(
                div()
                    .debug_selector(move || format!("profile-tab-{index}"))
                    .child(
                        button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.player_profile_section = section;
                            this.player_profile_all_fields = false;
                            if section == ProfileSection::History {
                                this.load_player_history(cx);
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        navigation = navigation.child(
            div()
                .debug_selector(|| String::from("player-profile-fields-toggle"))
                .child({
                    // One more tab, styled and named like the others: it is selected rather
                    // than toggled, and a section tab leaves it.
                    let button = Button::new("player-profile-fields")
                        .small()
                        .compact()
                        .label("All fields");
                    let button = if raw {
                        button.primary()
                    } else {
                        button.ghost()
                    };
                    button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.player_profile_all_fields = true;
                        cx.notify();
                    }))
                }),
        );

        let content: AnyElement = if raw {
            self.render_profile_raw(json, cx)
        } else {
            match serde_json::from_str::<Value>(json) {
                Ok(Value::Object(ref object)) => match selected {
                    ProfileSection::Attributes => self.render_profile_attributes(object, width, cx),
                    ProfileSection::Info => self.render_profile_info(object, cx),
                    ProfileSection::Traits => self.render_profile_traits(object, cx),
                    ProfileSection::Contract => self.render_profile_contract(object, cx),
                    ProfileSection::History => self.render_profile_history(cx),
                },
                _ => div()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("The archived player record could not be decoded.")
                    .into_any_element(),
            }
        };
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(navigation)
            .child(
                div()
                    .id(selected.scroller_id(raw))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(content),
            )
            .into_any_element()
    }

    fn render_profile_attributes(
        &self,
        object: &Map<String, Value>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(attributes) = object.get("attributes").and_then(Value::as_object) else {
            return empty_section("No attributes are available in this snapshot.", cx);
        };
        // At narrow widths every value gets the full line. Otherwise two readable columns
        // fit the drawer without making long names overlap numeric ratings.
        let columns = if width < 370. { 1 } else { 2 };
        let mut body = v_flex().gap_3().pb_3().child(section_intro(
            "Player attributes",
            "Football Manager ratings · 1–20",
            cx,
        ));
        for group in &ATTRIBUTE_GROUPS {
            let values = group_attributes(group, attributes);
            if values.is_empty() {
                continue;
            }
            body = body.child(attribute_card(group.label, values, columns, true, cx));
        }
        body.into_any_element()
    }

    /// The seasons the catalog archived for this player, one line per club and competition.
    fn render_profile_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let intro = section_intro(
            "Season history",
            "Past seasons from the snapshot's player-season-history table",
            cx,
        );
        let uid = self.player_profile.as_ref().map(|profile| profile.row.uid);
        let load = self
            .player_history
            .as_ref()
            .filter(|history| Some(history.uid) == uid)
            .map(|history| &history.load);
        let body: AnyElement = match load {
            None | Some(HistoryLoad::Loading) => empty_section("Reading the season history…", cx),
            Some(HistoryLoad::NotImported) => empty_section(
                "This snapshot was imported without the player-season-history table, so there \
                 is no season history to show. Import the save again with that table to read it.",
                cx,
            ),
            Some(HistoryLoad::Failed(error)) => div()
                .p_4()
                .rounded_md()
                .bg(cx.theme().group_box)
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the season history: {error}"))
                .into_any_element(),
            Some(HistoryLoad::Ready(lines)) if lines.is_empty() => {
                empty_section("The snapshot holds no past seasons for this player.", cx)
            }
            Some(HistoryLoad::Ready(lines)) => season_table(lines, cx),
        };
        v_flex()
            .debug_selector(|| String::from("player-history"))
            .gap_3()
            .pb_3()
            .child(intro)
            .child(body)
            .into_any_element()
    }

    fn render_profile_traits(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let traits = object
            .get("traits")
            .and_then(Value::as_array)
            .map(|traits| {
                traits
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|trait_name| !trait_name.trim().is_empty())
                    .map(crate::labels::label)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if traits.is_empty() {
            return v_flex()
                .gap_3()
                .pb_3()
                .child(section_intro(
                    "Player traits",
                    "Preferred moves the player has learned",
                    cx,
                ))
                .child(empty_section("This player has learned no traits.", cx))
                .into_any_element();
        }
        let count = match traits.len() {
            1 => String::from("1 learned trait"),
            count => format!("{count} learned traits"),
        };
        let body = v_flex()
            .gap_3()
            .pb_3()
            .child(section_intro("Player traits", &count, cx));
        let mut card = v_flex().gap_2();
        for trait_name in traits {
            card = card.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().group_box)
                    .child(div().size(px(5.)).rounded_full().bg(cx.theme().primary))
                    .child(div().text_sm().child(trait_name)),
            );
        }
        body.child(card).into_any_element()
    }

    fn render_profile_raw(&self, json: &str, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap_0()
            .pb_3()
            .child(section_intro(
                "Full record",
                "Every archived field, in the record's order · read-only · — is a field the \
                 record holds empty",
                cx,
            ))
            .child(all_fields_table(json, cx))
            .into_any_element()
    }

    fn render_profile_info(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = v_flex().gap_3().pb_3().child(section_intro(
            "Player information",
            "Identity, playing profile and other saved details",
            cx,
        ));
        let mut personal = Vec::new();
        push_value(&mut personal, object, "full_name", "Full name");
        push_date(
            &mut personal,
            object,
            "birth_date",
            "Date of birth",
            &self.display_preferences,
        );
        if let Some(height) = object.get("height_cm").and_then(Value::as_u64) {
            personal.push(("Height".into(), format!("{height} cm")));
        }
        push_value(&mut personal, object, "nation_id", "Nation ID");
        push_value(
            &mut personal,
            object,
            "second_nation_ids",
            "Other nation IDs",
        );
        push_value(
            &mut personal,
            object,
            "natural_positions",
            "Natural positions",
        );
        push_value(
            &mut personal,
            object,
            "accomplished_positions",
            "Accomplished positions",
        );
        if let Some(left) = object.get("left_foot").and_then(Value::as_u64) {
            personal.push(("Left foot".into(), format!("{left}/20")));
        }
        if let Some(right) = object.get("right_foot").and_then(Value::as_u64) {
            personal.push(("Right foot".into(), format!("{right}/20")));
        }
        if !personal.is_empty() {
            body = body.child(info_card("Personal details", None, personal, cx));
        }

        let mut club = Vec::new();
        push_value(&mut club, object, "club_name", "Club");
        push_date(
            &mut club,
            object,
            "club_join_date",
            "Joined",
            &self.display_preferences,
        );
        push_value(&mut club, object, "team_club_name", "Registered team");
        push_value(
            &mut club,
            object,
            "home_grown_club_names",
            "Homegrown clubs",
        );
        if let Some(value) = object.get("transfer_value").and_then(Value::as_u64) {
            club.push((
                "Transfer value".into(),
                self.display_preferences.money(value as i64),
            ));
        } else {
            push_value(&mut club, object, "transfer_value_state", "Transfer status");
        }
        if !club.is_empty() {
            body = body.child(info_card(
                "Club & transfers",
                Some("Amounts use your display currency; the save keeps its raw values."),
                club,
                cx,
            ));
        }

        let mut hidden = Vec::new();
        if let Some(attributes) = object.get("attributes").and_then(Value::as_object) {
            for key in HIDDEN_ATTRIBUTES {
                if let Some(rating) = attributes.get(key).and_then(Value::as_u64) {
                    hidden.push((attribute_label(key), rating));
                }
            }
        }
        if !hidden.is_empty() {
            body = body
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("HIDDEN RATINGS · NOT NORMALLY SHOWN IN THE GAME"),
                )
                .child(attribute_card("Hidden attributes", hidden, 1, false, cx));
        }
        if let Some(personality) = object.get("personality").and_then(Value::as_object) {
            let mut ratings: Vec<_> = personality
                .iter()
                .filter_map(|(key, value)| {
                    value.as_u64().map(|number| (attribute_label(key), number))
                })
                .collect();
            ratings.sort_by(|a, b| a.0.cmp(&b.0));
            if !ratings.is_empty() {
                body = body.child(attribute_card("Personality ratings", ratings, 1, false, cx));
            }
        }
        body.into_any_element()
    }

    fn render_profile_contract(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = v_flex().gap_3().pb_3().child(section_intro(
            "Contract",
            "Terms, loans, clauses and registration history",
            cx,
        ));
        let Some(contract) = object.get("contract").and_then(Value::as_object) else {
            return body
                .child(empty_section(
                    "There is no contract information in this snapshot.",
                    cx,
                ))
                .into_any_element();
        };
        // An unsigned player still carries a contract-shaped object with null fields.
        let exists = ["club_name", "wage", "start", "end", "squad_status"]
            .into_iter()
            .any(|key| contract.get(key).is_some_and(|value| !value.is_null()));
        if !exists {
            return body
                .child(empty_section(
                    "No active contract is recorded for this player.",
                    cx,
                ))
                .into_any_element();
        }
        let mut terms = Vec::new();
        push_value(&mut terms, contract, "club_name", "Contracted club");
        push_value(&mut terms, contract, "kind", "Contract type");
        push_value(&mut terms, contract, "squad_status", "Squad status");
        if let Some(wage) = contract.get("wage").and_then(Value::as_u64) {
            terms.push(("Wage".into(), self.display_preferences.wage(wage as i64)));
        }
        push_date(
            &mut terms,
            contract,
            "start",
            "Start date",
            &self.display_preferences,
        );
        push_date(
            &mut terms,
            contract,
            "end",
            "End date",
            &self.display_preferences,
        );
        body = body.child(info_card(
            "Current deal",
            Some("Wage uses your display currency and period; the save keeps its raw values."),
            terms,
            cx,
        ));

        let on_loan = contract
            .get("on_loan")
            .and_then(Value::as_bool)
            .or_else(|| object.get("on_loan").and_then(Value::as_bool));
        if on_loan == Some(true) {
            let mut loan = Vec::new();
            loan.push(("Status".into(), "On loan".into()));
            push_value(&mut loan, contract, "loan_parent_club_name", "Parent club");
            push_date(
                &mut loan,
                contract,
                "loan_start",
                "Loan starts",
                &self.display_preferences,
            );
            push_date(
                &mut loan,
                contract,
                "loan_end",
                "Loan ends",
                &self.display_preferences,
            );
            body = body.child(info_card("Loan agreement", None, loan, cx));
        }

        if let Some(clauses) = contract.get("clauses").and_then(Value::as_array)
            && !clauses.is_empty()
        {
            let mut card = v_flex()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("Clauses · {}", clauses.len())),
                );
            for clause in clauses {
                let Some(fields) = clause.as_object() else {
                    continue;
                };
                let name = fields
                    .get("kind")
                    .and_then(Value::as_str)
                    .map(crate::labels::label)
                    .unwrap_or_else(|| "Contract clause".into());
                let value = fields
                    .get("value")
                    .and_then(Value::as_u64)
                    .map(|value| self.display_preferences.money(value as i64));
                card = card.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .py_2()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(div().text_xs().flex_1().min_w(px(0.)).child(name))
                        .when_some(value, |line, value| {
                            line.child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(value),
                            )
                        }),
                );
            }
            body = body.child(card);
        }
        if let Some(chain) = contract.get("chain").and_then(Value::as_array)
            && !chain.is_empty()
        {
            let mut history = v_flex().gap_2().child(section_intro(
                "Registration history",
                &format!("{} recorded entries", chain.len()),
                cx,
            ));
            for (index, registration) in chain.iter().take(8).enumerate() {
                let Some(fields) = registration.as_object() else {
                    continue;
                };
                let mut values = Vec::new();
                push_value(&mut values, fields, "club_name", "Club");
                push_date(
                    &mut values,
                    fields,
                    "start",
                    "From",
                    &self.display_preferences,
                );
                push_date(
                    &mut values,
                    fields,
                    "end",
                    "Until",
                    &self.display_preferences,
                );
                if let Some(wage) = fields.get("wage").and_then(Value::as_u64) {
                    values.push(("Wage".into(), self.display_preferences.wage(wage as i64)));
                }
                history = history.child(info_card(
                    &format!("Registration {}", index + 1),
                    None,
                    values,
                    cx,
                ));
            }
            if chain.len() > 8 {
                history = history.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} more entries in All fields", chain.len() - 8)),
                );
            }
            body = body.child(history);
        }
        body.into_any_element()
    }
}

/// Every key of an archived record as a two-column table: humanized keys, values right-aligned,
/// nested objects as indented headings and an empty field as a dim "—". The drawer's All fields
/// tab and the Squad tab's open player both draw a record this way.
pub(crate) fn all_fields_table(json: &str, cx: &App) -> AnyElement {
    use crate::app::player_profile_data::{FieldValue, profile_fields};

    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(json) else {
        return empty_section("The archived record could not be decoded.", cx);
    };
    let mut content = v_flex().gap_0();
    for field in profile_fields(&object) {
        let indent = px(12. * field.depth as f32);
        let line = h_flex()
            .pl(indent)
            .py_1()
            .gap_2()
            .items_start()
            .border_b_1()
            .border_color(cx.theme().border);
        let line = match field.value {
            FieldValue::Heading => line.pt_2().child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(field.label),
            ),
            FieldValue::Text(value) => line
                .child(
                    div()
                        .w(px(150.))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(field.label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_right()
                        .text_xs()
                        .child(value),
                ),
            FieldValue::Missing => line
                .text_color(cx.theme().muted_foreground.opacity(0.6))
                .child(
                    div()
                        .w(px(150.))
                        .flex_shrink_0()
                        .text_xs()
                        .child(field.label),
                )
                .child(div().flex_1().text_right().text_xs().child("—")),
        };
        content = content.child(line);
    }
    content.into_any_element()
}

fn push_value(
    items: &mut Vec<(String, String)>,
    object: &Map<String, Value>,
    key: &str,
    label: &str,
) {
    if let Some(value) = object.get(key).and_then(readable_value) {
        // A few FM contract layouts have no resolved name for the numeric kind/status.
        // Keep their original code in All fields, rather than showing "Unknown" as a
        // prominent part of an otherwise readable contract card.
        if ["kind", "squad_status"].contains(&key) && value.eq_ignore_ascii_case("unknown") {
            return;
        }
        let displayed = if ["kind", "squad_status", "transfer_value_state"].contains(&key) {
            crate::labels::label(&value)
        } else {
            value
        };
        items.push((label.into(), displayed));
    }
}

fn push_date(
    items: &mut Vec<(String, String)>,
    object: &Map<String, Value>,
    key: &str,
    label: &str,
    preferences: &crate::preferences::Preferences,
) {
    if let Some(date) = object.get(key).and_then(Value::as_str) {
        items.push((label.into(), preferences.game_date_text(date)));
    }
}

fn readable_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        // Names, club names and positions are display values, not machine field keys.
        // Do not title-case proper names such as "van Dijk" or "de la Cruz".
        Value::String(value) if !value.trim().is_empty() => Some(value.clone()),
        Value::String(_) => None,
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(value) => Some(if *value { "Yes" } else { "No" }.into()),
        Value::Array(values) => {
            let parts: Vec<_> = values.iter().filter_map(readable_value).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
}

#[cfg(test)]
fn format_integer(number: u64) -> String {
    let text = number.to_string();
    let mut result = String::with_capacity(text.len() + text.len() / 3);
    for (index, digit) in text.bytes().enumerate() {
        if index > 0 && (text.len() - index).is_multiple_of(3) {
            result.push(' ');
        }
        result.push(char::from(digit));
    }
    result
}

fn info_card(
    title: &str,
    subtitle: Option<&str>,
    values: Vec<(String, String)>,
    cx: &App,
) -> AnyElement {
    let mut card = v_flex()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        );
    if let Some(subtitle) = subtitle {
        card = card.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(subtitle.to_owned()),
        );
    }
    if values.is_empty() {
        card = card.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Not available"),
        );
    }
    for (label, value) in values {
        card = card.child(
            h_flex()
                .items_start()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .w(px(120.))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_right()
                        .text_sm()
                        .child(value),
                ),
        );
    }
    card.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn familiar_attributes_have_their_football_manager_categories() {
        let from = |label: &str| {
            ATTRIBUTE_GROUPS
                .iter()
                .find(|group| group.keys.contains(&label))
                .map(|group| group.label)
        };
        assert_eq!(from("long_shots"), Some("Technical"));
        assert_eq!(from("composure"), Some("Mental"));
        assert_eq!(from("natural_fitness"), Some("Physical"));
        assert_eq!(from("one_on_ones"), Some("Goalkeeping"));
        assert_eq!(from("penalty_taking"), Some("Set Pieces"));
        assert_eq!(from("injury_proneness"), None);
    }

    #[test]
    fn info_labels_preserve_proper_names_and_empty_fields_stay_hidden() {
        let values: Map<String, Value> = serde_json::from_str(
            r#"{"club_name":"FC de la Cruz","squad_status":"important_player","nation_id":null,"second_nation_ids":[1,44]}"#,
        )
        .unwrap();
        let mut rows = Vec::new();
        push_value(&mut rows, &values, "club_name", "Club");
        push_value(&mut rows, &values, "squad_status", "Status");
        push_value(&mut rows, &values, "nation_id", "Nation");
        push_value(&mut rows, &values, "second_nation_ids", "Other nations");
        assert_eq!(
            rows,
            [
                ("Club".into(), "FC de la Cruz".into()),
                ("Status".into(), "Important Player".into()),
                ("Other nations".into(), "1, 44".into()),
            ]
        );
        assert_eq!(format_integer(12_000_000), "12 000 000");
        assert_eq!(format_integer(0), "0");
    }
}

fn group_attributes(group: &AttributeGroup, attributes: &Map<String, Value>) -> Vec<(String, u64)> {
    group
        .keys
        .iter()
        .filter_map(|&key| {
            attributes
                .get(key)
                .and_then(Value::as_u64)
                .map(|rating| (attribute_label(key), rating))
        })
        .collect()
}

fn section_intro(title: &str, description: &str, cx: &App) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(description.to_owned()),
        )
        .into_any_element()
}

/// The history as a small table: numbers right-aligned under their headings, and a value the
/// row does not carry shown as a dash rather than a zero.
fn season_table(lines: &[crate::app::player_profile_data::SeasonLine], cx: &App) -> AnyElement {
    let number = |value: Option<i64>| value.map_or_else(|| String::from("—"), |v| v.to_string());
    let row = |cells: [String; 7], heading: bool| {
        let widths = [52., 0., 92., 40., 36., 36., 40.];
        let mut line = h_flex()
            .gap_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border);
        for (index, (cell, width)) in cells.into_iter().zip(widths).enumerate() {
            let mut cell = div().text_xs().truncate().child(cell);
            cell = if width == 0. {
                cell.flex_1().min_w(px(0.))
            } else {
                cell.w(px(width)).flex_shrink_0()
            };
            if index >= 3 {
                cell = cell.text_right();
            }
            if heading {
                cell = cell.text_color(cx.theme().muted_foreground);
            }
            line = line.child(cell);
        }
        line
    };
    let mut table = v_flex().child(row(
        [
            "Season",
            "Club",
            "Competition",
            "Apps",
            "Gls",
            "Ast",
            "Rating",
        ]
        .map(String::from),
        true,
    ));
    for line in lines {
        table = table.child(row(
            [
                number(line.season),
                line.club.clone().unwrap_or_else(|| String::from("—")),
                line.kind.to_owned(),
                number(line.appearances),
                number(line.goals),
                number(line.assists),
                line.rating
                    .map_or_else(|| String::from("—"), |rating| format!("{rating:.2}")),
            ],
            false,
        ));
    }
    table.into_any_element()
}

fn empty_section(message: &str, cx: &App) -> AnyElement {
    div()
        .p_4()
        .rounded_md()
        .bg(cx.theme().group_box)
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(message.to_owned())
        .into_any_element()
}

fn attribute_card(
    title: &str,
    ratings: Vec<(String, u64)>,
    columns: usize,
    graded: bool,
    cx: &App,
) -> AnyElement {
    let mut card = v_flex()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} ratings", ratings.len())),
                ),
        );
    for pair in ratings.chunks(columns) {
        let mut row = h_flex().gap_3();
        for (label, value) in pair {
            let color = if graded && *value >= 16 {
                readable(cx.theme().success, cx)
            } else if graded && *value >= 13 {
                readable(cx.theme().primary, cx)
            } else {
                cx.theme().foreground
            };
            row = row.child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1()
                    .items_center()
                    .justify_between()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .min_w(px(0.))
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(value.to_string()),
                    ),
            );
        }
        card = card.child(row);
    }
    card.into_any_element()
}

/// A grading colour with enough contrast for small bold digits: lighter on a dark theme, darker
/// on a light one, keeping its hue.
fn readable(color: gpui::Hsla, cx: &App) -> gpui::Hsla {
    let mut color = color;
    if cx.theme().is_dark() {
        color.l = color.l.max(0.68);
    } else {
        color.l = color.l.min(0.36);
    }
    color.a = 1.;
    color
}
