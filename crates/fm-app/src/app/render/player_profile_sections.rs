//! Read-only, structured player details from the archived snapshot JSON.
//! There is no second read of the .fm file, and the table remains mounted under the drawer.
use super::super::*;
use crate::app::player_profile_data::{
    ATTRIBUTE_GROUPS, AttributeGroup, HIDDEN_ATTRIBUTES, ProfileSection, attribute_label,
    clause_display_label, clause_is_monetary, clean_traits, condition_percent,
    estimate_market_value, position_familiarity, reputation_summary, sharpness_percent,
};
use serde_json::{Map, Value};

impl FmScoutr {
    /// Fixed compact tab strip at the top of the player profile drawer.
    pub(crate) fn render_profile_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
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
                                if let Some(uid) = this.player_profile.as_ref().map(|p| p.row.uid) {
                                    this.start_player_progression(uid, cx);
                                }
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
        navigation.into_any_element()
    }

    /// Body for the currently active profile tab, rendered inside the drawer's main scroll view.
    pub(crate) fn render_profile_tab_body(
        &self,
        json: &str,
        parsed: Option<&Value>,
        width: f32,
        save_year: Option<i32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.player_profile_all_fields {
            return self.render_profile_raw(json, cx);
        }
        match parsed {
            Some(value @ Value::Object(object)) => match self.player_profile_section {
                ProfileSection::Attributes => self.render_profile_attributes(object, width, cx),
                ProfileSection::Info => self.render_profile_info(value, object, save_year, cx),
                ProfileSection::Traits => self.render_profile_traits(value, cx),
                ProfileSection::Contract => {
                    self.render_profile_contract(value, object, save_year, cx)
                }
                ProfileSection::History => self.render_profile_history(cx),
            },
            _ => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child("The archived player record could not be decoded.")
                .into_any_element(),
        }
    }

    /// Chronological progression across imported career snapshots (game date, age, CA/PA, value, wage).
    fn render_player_progression(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(uid) = self.player_profile.as_ref().map(|p| p.row.uid) else {
            return div().into_any_element();
        };
        let career = self.selected_entry().map(|e| e.name.as_str());
        let load = self
            .player_progression
            .as_ref()
            .filter(|prog| prog.uid == uid && career == Some(prog.career.as_str()))
            .map(|prog| &prog.load);

        let mut card = v_flex()
            .debug_selector(|| String::from("player-progression-section"))
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Activity)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Career progression"),
                            ),
                    )
                    .when(
                        load.is_none() || matches!(load, Some(ProgressionLoad::Failed(_))),
                        |row| {
                            row.child(
                                div()
                                    .debug_selector(|| String::from("player-progression-load"))
                                    .child(
                                        Button::new("load-player-progression")
                                            .small()
                                            .outline()
                                            .label("Load progression")
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.start_player_progression(uid, cx);
                                                },
                                            )),
                                    ),
                            )
                        },
                    ),
            );

        match load {
            None => {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Compare CA, PA, value, and wage across imported snapshots of this career."),
                );
            }
            Some(ProgressionLoad::Loading) => {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Loading progression across career snapshots…"),
                );
            }
            Some(ProgressionLoad::Failed(error)) => {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(format!("Could not load progression: {error}")),
                );
            }
            Some(ProgressionLoad::Ready(points)) if points.is_empty() => {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No career snapshots found for this player."),
                );
            }
            Some(ProgressionLoad::Ready(points)) => {
                let first_ca = points.first().and_then(|p| p.current_ability);
                let widths = [74., 28., 62., 30., 84., 86.];
                let min_table_w: f32 = widths.iter().sum::<f32>() + 30.;
                let header_labels = ["Date", "Age", "CA", "PA", "Value", "Wage"];
                let mut header = h_flex()
                    .gap_1p5()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border);
                for (idx, (label, width)) in header_labels.into_iter().zip(widths).enumerate() {
                    let mut cell = div()
                        .w(px(width))
                        .flex_shrink_0()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label);
                    if idx >= 1 {
                        cell = cell.text_right();
                    }
                    header = header.child(cell);
                }
                let mut table = v_flex().min_w(px(min_table_w)).child(header);
                for (row_idx, point) in points.iter().enumerate() {
                    let date_text = point
                        .game_date
                        .as_deref()
                        .map(|d| self.display_preferences.game_date_text(d))
                        .unwrap_or_else(|| point.imported_at.clone());
                    let age_text = point
                        .age
                        .map_or_else(|| String::from("—"), |a| a.to_string());
                    let (ca_text, ca_color) = match (point.current_ability, first_ca) {
                        (Some(ca), Some(base)) if row_idx > 0 => {
                            let delta = ca - base;
                            if delta > 0 {
                                (
                                    format!("{ca} (+{delta})"),
                                    Some(readable(cx.theme().success, cx)),
                                )
                            } else if delta < 0 {
                                (
                                    format!("{ca} ({delta})"),
                                    Some(readable(cx.theme().danger, cx)),
                                )
                            } else {
                                (ca.to_string(), None)
                            }
                        }
                        (Some(ca), _) => (ca.to_string(), None),
                        (None, _) => (String::from("—"), None),
                    };
                    let pa_text = point
                        .potential_ability
                        .map_or_else(|| String::from("—"), |p| p.to_string());
                    let value_text = point.transfer_value.map_or_else(
                        || String::from("—"),
                        |v| compact_money(v, &self.display_preferences),
                    );
                    let wage_text = point
                        .wage
                        .map_or_else(|| String::from("—"), |w| self.display_preferences.wage(w));

                    let cells = [date_text, age_text, ca_text, pa_text, value_text, wage_text];
                    let mut line = h_flex()
                        .gap_1p5()
                        .py_1()
                        .border_b_1()
                        .border_color(cx.theme().border);
                    for (idx, (text, width)) in cells.into_iter().zip(widths).enumerate() {
                        let mut cell = div()
                            .w(px(width))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .child(text);
                        if idx >= 1 {
                            cell = cell.text_right();
                        }
                        if idx == 2
                            && let Some(color) = ca_color
                        {
                            cell = cell
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(color);
                        }
                        line = line.child(cell);
                    }
                    table = table.child(line);
                }
                card = card.child(
                    div()
                        .id("player-progression-table-scroll")
                        .w_full()
                        .overflow_x_scroll()
                        .child(table),
                );
                if points.len() == 1 {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "Import more saves from this career to track progression over time.",
                            ),
                    );
                }
            }
        }

        card.into_any_element()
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
        // At narrow widths every value gets the full line. Otherwise two clean columns
        // fit the drawer with progress bars and rating pills without clipping labels.
        let columns = if width < 400. { 1 } else { 2 };
        let mut body = v_flex().gap_3().child(section_intro(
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

    /// Season history and career progression (only rendered in the History tab).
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
            .child(self.render_player_progression(cx))
            .child(intro)
            .child(body)
            .into_any_element()
    }

    fn render_profile_traits(&self, value: &Value, cx: &mut Context<Self>) -> AnyElement {
        let (named, unmapped_count) = clean_traits(value);
        if named.is_empty() && unmapped_count == 0 {
            return v_flex()
                .gap_3()
                .child(section_intro(
                    "Player traits",
                    "Preferred moves the player has learned",
                    cx,
                ))
                .child(empty_section("This player has learned no traits.", cx))
                .into_any_element();
        }
        let subtitle = match (named.len(), unmapped_count) {
            (0, n) => format!(
                "{n} unmapped engine {}",
                if n == 1 { "trait" } else { "traits" }
            ),
            (1, _) => String::from("1 learned trait"),
            (n, _) => format!("{n} learned traits"),
        };
        let mut body = v_flex()
            .gap_3()
            .child(section_intro("Player traits", &subtitle, cx));

        let has_named = !named.is_empty();
        if has_named {
            let mut pills = h_flex().gap_2().flex_wrap();
            for trait_name in named {
                pills = pills.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().group_box)
                        .child(
                            Icon::new(Glyph::Sparkles)
                                .with_size(gpui_component::Size::Small)
                                .text_color(readable(cx.theme().primary, cx)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(trait_name),
                        ),
                );
            }
            body = body.child(pills);
        }

        if unmapped_count > 0 {
            let note = match (has_named, unmapped_count) {
                (true, 1) => String::from("1 additional unmapped engine trait"),
                (true, n) => format!("{n} additional unmapped engine traits"),
                (false, 1) => String::from("1 unmapped engine trait"),
                (false, n) => format!("{n} unmapped engine traits"),
            };
            body = body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(note),
            );
        }

        body.into_any_element()
    }

    fn render_profile_raw(&self, json: &str, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap_0()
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
        value: &Value,
        object: &Map<String, Value>,
        save_year: Option<i32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = v_flex().gap_3().child(section_intro(
            "Player information",
            "Identity, playing profile, fitness, reputation and hidden ratings",
            cx,
        ));

        // Position familiarity visual badge strip
        let familiarity = position_familiarity(value);
        if !familiarity.is_empty() {
            let mut badges = h_flex().gap_1p5().flex_wrap();
            for (pos, rating) in familiarity {
                let (fg, bg) = if rating >= 18 {
                    (
                        readable(cx.theme().success, cx),
                        cx.theme().success.opacity(0.16),
                    )
                } else if rating >= 15 {
                    (
                        readable(cx.theme().primary, cx),
                        cx.theme().primary.opacity(0.14),
                    )
                } else {
                    (cx.theme().muted_foreground, cx.theme().secondary)
                };
                badges = badges.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(bg)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(pos),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(fg.opacity(0.85))
                                .child(rating.to_string()),
                        ),
                );
            }
            body = body.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Position familiarity"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Natural 18+ · Accomp. 15–17"),
                            ),
                    )
                    .child(badges),
            );
        }

        // Condition & Match Sharpness card
        let cond = condition_percent(value);
        let sharp = sharpness_percent(value);
        if cond.is_some() || sharp.is_some() {
            let mut fitness = v_flex()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Condition & match sharpness"),
                );
            if let Some(pct) = cond {
                fitness = fitness.child(percent_bar(Glyph::HeartPulse, "Condition", pct, cx));
            }
            if let Some(pct) = sharp {
                fitness = fitness.child(percent_bar(Glyph::Activity, "Match sharpness", pct, cx));
            }
            body = body.child(fitness);
        }

        // Personal details card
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
        let nation_label = match object.get("nation_id") {
            Some(Value::String(_)) => "Nationality",
            _ => "Nation ID",
        };
        push_value(&mut personal, object, "nation_id", nation_label);
        let second_nations_label = if array_has_strings(object.get("second_nation_ids")) {
            "Second nationalities"
        } else {
            "Second nation IDs"
        };
        push_value(
            &mut personal,
            object,
            "second_nation_ids",
            second_nations_label,
        );
        let home_grown_nations_label = if array_has_strings(object.get("home_grown_nation_ids")) {
            "Home-grown nations"
        } else {
            "Home-grown nation IDs"
        };
        push_value(
            &mut personal,
            object,
            "home_grown_nation_ids",
            home_grown_nations_label,
        );
        if position_familiarity(value).is_empty() {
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
        }
        if let Some(left) = object.get("left_foot").and_then(Value::as_u64) {
            personal.push((
                "Left foot".into(),
                format!("{left}/20 · {}", foot_strength_label(left)),
            ));
        }
        if let Some(right) = object.get("right_foot").and_then(Value::as_u64) {
            personal.push((
                "Right foot".into(),
                format!("{right}/20 · {}", foot_strength_label(right)),
            ));
        }
        if !personal.is_empty() {
            body = body.child(info_card("Personal details", None, personal, cx));
        }

        // Reputation card
        let reps = reputation_summary(value);
        if !reps.is_empty() {
            let mut rep_card = v_flex()
                .gap_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            Icon::new(Glyph::Trophy)
                                .with_size(gpui_component::Size::Small)
                                .text_color(readable(cx.theme().warning, cx)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Reputation"),
                        ),
                );
            for (label, rep) in reps {
                let fraction = (rep.clamp(0, 10_000) as f32) / 10_000.0;
                let bar_color = if rep >= 7_500 {
                    readable(cx.theme().warning, cx)
                } else if rep >= 5_000 {
                    readable(cx.theme().success, cx)
                } else {
                    readable(cx.theme().primary, cx)
                };
                rep_card = rep_card.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w(px(64.))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.))
                                .rounded_full()
                                .bg(cx.theme().muted)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(relative(fraction))
                                        .bg(bar_color),
                                ),
                        )
                        .child(
                            div()
                                .w(px(48.))
                                .flex_shrink_0()
                                .text_right()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(crate::preferences::group_thousands(rep)),
                        ),
                );
            }
            body = body.child(rep_card);
        }

        // Club & transfers card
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
            "Home-grown clubs",
        );
        if let Some(val) = object.get("transfer_value").and_then(Value::as_u64) {
            club.push((
                "Transfer value".into(),
                self.display_preferences.money(val as i64),
            ));
        } else {
            club.push(("Transfer value".into(), String::from("Not listed")));
        }
        if let Some((low, high)) = self.estimated_value_for_open_player(object, save_year) {
            club.push((
                "Est. value".into(),
                format!(
                    "{} – {}",
                    self.display_preferences.money(low),
                    self.display_preferences.money(high)
                ),
            ));
        }
        if !club.is_empty() {
            body = body.child(info_card(
                "Club & valuation",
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
        _value: &Value,
        object: &Map<String, Value>,
        save_year: Option<i32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = v_flex().gap_3().child(section_intro(
            "Contract",
            "Valuation, terms, loans, clauses and registration history",
            cx,
        ));

        // Valuation summary card (real value or Not listed + estimated market value)
        let mut valuation = Vec::new();
        if let Some(val) = object.get("transfer_value").and_then(Value::as_u64) {
            valuation.push((
                "Transfer value".into(),
                self.display_preferences.money(val as i64),
            ));
        } else {
            valuation.push(("Transfer value".into(), String::from("Not listed")));
        }
        if let Some((low, high)) = self.estimated_value_for_open_player(object, save_year) {
            valuation.push((
                "Est. value".into(),
                format!(
                    "{} – {}",
                    self.display_preferences.money(low),
                    self.display_preferences.money(high)
                ),
            ));
        }
        body = body.child(info_card("Valuation", None, valuation, cx));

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
                let kind_raw = fields.get("kind").and_then(Value::as_str).unwrap_or("");
                let kind_code = fields.get("kind_code").and_then(Value::as_u64);
                let name = clause_display_label(kind_raw, kind_code);
                let formatted = format_clause_value(kind_raw, fields, &self.display_preferences);
                card = card.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .py_1p5()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(div().text_xs().flex_1().min_w(px(0.)).child(name))
                        .when_some(formatted, |line, value| {
                            line.child(
                                div()
                                    .flex_shrink_0()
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

    fn estimated_value_for_open_player(
        &self,
        object: &Map<String, Value>,
        save_year: Option<i32>,
    ) -> Option<(i64, i64)> {
        let row = self.player_profile.as_ref().map(|p| &p.row);
        let age = row
            .and_then(|r| r.age)
            .or_else(|| object.get("age").and_then(Value::as_i64));
        let ca = row.map(|r| r.current_ability).or_else(|| {
            object
                .get("ability")
                .and_then(|a| a.get("current"))
                .and_then(Value::as_i64)
        });
        let pa = row.and_then(|r| r.potential_ability).or_else(|| {
            object
                .get("ability")
                .and_then(|a| a.get("potential"))
                .and_then(Value::as_i64)
        });
        let wage = row.and_then(|r| r.wage).or_else(|| {
            object
                .get("contract")
                .and_then(|c| c.get("wage"))
                .and_then(Value::as_i64)
        });
        let contract_end = row.and_then(|r| r.contract_end.as_deref()).or_else(|| {
            object
                .get("contract")
                .and_then(|c| c.get("end"))
                .and_then(Value::as_str)
        });
        estimate_market_value(age, ca, pa, wage, contract_end, save_year)
    }
}

fn compact_magnitude(scaled: f64) -> String {
    if scaled >= 1_000_000_000.0 {
        let b = scaled / 1_000_000_000.0;
        let text = format!("{b:.1}");
        format!("{}B", text.strip_suffix(".0").unwrap_or(&text))
    } else if scaled >= 1_000_000.0 {
        let m = scaled / 1_000_000.0;
        let text = format!("{m:.1}");
        format!("{}M", text.strip_suffix(".0").unwrap_or(&text))
    } else if scaled >= 1_000.0 {
        let k = (scaled / 1_000.0).round() as i64;
        format!("{k}K")
    } else {
        crate::preferences::group_thousands(scaled as i64)
    }
}

/// Compact currency formatting for dense KPI chips and progression tables.
pub(crate) fn compact_money(raw: i64, prefs: &crate::preferences::Preferences) -> String {
    if raw < 0 {
        return String::from("unavailable");
    }
    let code = prefs.currency_code.trim();
    let has_currency = !code.is_empty() && prefs.money_scale.is_finite() && prefs.money_scale > 0.0;
    let scaled = if has_currency {
        (raw as f64 * prefs.money_scale).round()
    } else {
        raw as f64
    };
    if !scaled.is_finite() || scaled < 0.0 {
        return prefs.money(raw);
    }
    let magnitude = compact_magnitude(scaled);
    if !has_currency {
        format!("{magnitude} raw")
    } else if code.chars().count() == 1 {
        format!("{code}{magnitude}")
    } else {
        format!("{magnitude} {code}")
    }
}

/// Compact estimated market value range (e.g. `€15.5M–€22.5M`, `12K–17K raw`, `12K–17K EUR`).
pub(crate) fn compact_money_range(
    low: i64,
    high: i64,
    prefs: &crate::preferences::Preferences,
) -> String {
    if low < 0 || high < 0 {
        return format!(
            "{}–{}",
            compact_money(low, prefs),
            compact_money(high, prefs)
        );
    }
    let code = prefs.currency_code.trim();
    let has_currency = !code.is_empty() && prefs.money_scale.is_finite() && prefs.money_scale > 0.0;
    let scale = if has_currency { prefs.money_scale } else { 1.0 };
    let low_scaled = (low as f64 * scale).round();
    let high_scaled = (high as f64 * scale).round();
    if !low_scaled.is_finite() || !high_scaled.is_finite() || low_scaled < 0.0 || high_scaled < 0.0
    {
        return format!("{}–{}", prefs.money(low), prefs.money(high));
    }
    let low_mag = compact_magnitude(low_scaled);
    let high_mag = compact_magnitude(high_scaled);
    if !has_currency {
        format!("{low_mag}–{high_mag} raw")
    } else if code.chars().count() == 1 {
        format!("{code}{low_mag}–{code}{high_mag}")
    } else {
        format!("{low_mag}–{high_mag} {code}")
    }
}

/// Visual horizontal percentage bar used for Condition and Match Sharpness.
pub(crate) fn percent_bar(icon: Glyph, label: &str, percent: u8, cx: &App) -> AnyElement {
    let clamped = percent.min(100);
    let fill_color = if clamped >= 80 {
        readable(cx.theme().success, cx)
    } else if clamped >= 60 {
        readable(cx.theme().warning, cx)
    } else {
        readable(cx.theme().danger, cx)
    };
    v_flex()
        .flex_1()
        .min_w(px(120.))
        .gap_1()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_1()
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            Icon::new(icon)
                                .with_size(gpui_component::Size::Small)
                                .text_color(fill_color),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(label.to_owned()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(fill_color)
                        .child(format!("{clamped}%")),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(5.))
                .rounded_full()
                .bg(cx.theme().muted)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative((f32::from(clamped)) / 100.0))
                        .bg(fill_color),
                ),
        )
        .into_any_element()
}

pub(crate) fn foot_strength_label(rating: u64) -> &'static str {
    match rating {
        18..=u64::MAX => "Very Strong",
        15..=17 => "Strong",
        12..=14 => "Fairly Strong",
        9..=11 => "Reasonable",
        5..=8 => "Weak",
        _ => "Very Weak",
    }
}

fn array_has_strings(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.is_string()))
}

fn format_clause_value(
    kind: &str,
    fields: &Map<String, Value>,
    prefs: &crate::preferences::Preferences,
) -> Option<String> {
    let raw_value = fields.get("value").and_then(Value::as_i64);
    let param = fields.get("parameter").and_then(|v| match v {
        Value::Number(n) => n.as_i64().filter(|&n| n != 0).map(|n| n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        _ => None,
    });
    let normalized = kind.trim().to_ascii_lowercase();
    let main = raw_value.map(|v| {
        if clause_is_monetary(kind) {
            prefs.money(v)
        } else if normalized.contains("percentage")
            || normalized.contains("percent")
            || normalized.contains("sell_on")
            || normalized.contains("profit")
            || normalized.contains("salary_drop")
            || normalized.contains("wage_drop")
            || normalized.contains("wage_rise")
            || normalized.contains("salary_rise")
        {
            format!("{v}%")
        } else if normalized.contains("extension") || normalized.contains("years") {
            if v == 1 {
                String::from("1 yr")
            } else {
                format!("{v} yrs")
            }
        } else {
            crate::preferences::group_thousands(v)
        }
    });
    match (main, param) {
        (Some(m), Some(p)) => Some(format!("{m} ({p})")),
        (Some(m), None) => Some(m),
        (None, Some(p)) => Some(p),
        (None, None) => None,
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
                        .w(px(128.))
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

/// The history as a responsive scrollable table: numbers right-aligned under their headings,
/// and a value the row does not carry shown as a dash rather than a zero.
fn season_table(lines: &[crate::app::player_profile_data::SeasonLine], cx: &App) -> AnyElement {
    let number = |value: Option<i64>| value.map_or_else(|| String::from("—"), |v| v.to_string());
    let widths = [46., 0., 74., 34., 28., 28., 40.];
    let min_table_w = 386.;
    let row = |cells: [String; 7], heading: bool| {
        let mut line = h_flex()
            .gap_1p5()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border);
        for (index, (cell, width)) in cells.into_iter().zip(widths).enumerate() {
            let mut cell = div().text_xs().truncate().child(cell);
            cell = if width == 0. {
                cell.flex_1().min_w(px(90.))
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
    let mut table = v_flex().min_w(px(min_table_w)).child(row(
        ["Season", "Club", "Comp", "Apps", "Gls", "Ast", "Rating"].map(String::from),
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
    div()
        .id("player-season-table-scroll")
        .w_full()
        .overflow_x_scroll()
        .child(table)
        .into_any_element()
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

/// FM-style attribute group card: each attribute shows a slim progress bar + color-coded rating pill.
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
            let clamped = (*value).min(20);
            let fraction = (clamped as f32) / 20.0;
            let (text_color, pill_bg, bar_color) = attribute_tier_colors(clamped, graded, cx);
            row = row.child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1p5()
                    .items_center()
                    .justify_between()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .min_w(px(0.))
                            .truncate()
                            .text_color(if graded && clamped >= 15 {
                                cx.theme().foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(label.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .w(px(if columns == 1 { 64. } else { 38. }))
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(cx.theme().muted)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .w(relative(fraction))
                                            .bg(bar_color),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(26.))
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(pill_bg)
                                    .text_center()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(text_color)
                                    .child(value.to_string()),
                            ),
                    ),
            );
        }
        // Keep the last row aligned when an odd count is rendered in two columns.
        if columns == 2 && pair.len() == 1 {
            row = row.child(div().flex_1().min_w(px(0.)));
        }
        card = card.child(row);
    }
    card.into_any_element()
}

fn attribute_tier_colors(
    value: u64,
    graded: bool,
    cx: &App,
) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    if !graded {
        return (
            cx.theme().foreground,
            cx.theme().secondary,
            cx.theme().primary.opacity(0.6),
        );
    }
    match value {
        18..=20 => {
            let accent = readable(cx.theme().warning, cx);
            (accent, cx.theme().warning.opacity(0.20), accent)
        }
        15..=17 => {
            let accent = readable(cx.theme().success, cx);
            (accent, cx.theme().success.opacity(0.16), accent)
        }
        11..=14 => {
            let accent = readable(cx.theme().primary, cx);
            (accent, cx.theme().primary.opacity(0.14), accent)
        }
        6..=10 => (
            cx.theme().foreground,
            cx.theme().secondary,
            cx.theme().muted_foreground.opacity(0.65),
        ),
        _ => (
            cx.theme().muted_foreground,
            cx.theme().muted,
            cx.theme().muted_foreground.opacity(0.35),
        ),
    }
}

/// A grading colour with enough contrast for small bold digits: lighter on a dark theme, darker
/// on a light one, keeping its hue.
pub(crate) fn readable(color: gpui::Hsla, cx: &App) -> gpui::Hsla {
    let mut color = color;
    if cx.theme().is_dark() {
        color.l = color.l.max(0.68);
    } else {
        color.l = color.l.min(0.36);
    }
    color.a = 1.;
    color
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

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

    #[test]
    fn foot_strength_tiers_and_clause_formatting_match_fm_conventions() {
        assert_eq!(foot_strength_label(20), "Very Strong");
        assert_eq!(foot_strength_label(18), "Very Strong");
        assert_eq!(foot_strength_label(15), "Strong");
        assert_eq!(foot_strength_label(12), "Fairly Strong");
        assert_eq!(foot_strength_label(9), "Reasonable");
        assert_eq!(foot_strength_label(5), "Weak");
        assert_eq!(foot_strength_label(2), "Very Weak");

        let prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(compact_money(15_500_000, &prefs), "€15.5M");
        assert_eq!(compact_money(20_000_000, &prefs), "€20M");
        assert_eq!(compact_money(450_000, &prefs), "€450K");
        assert_eq!(
            compact_money_range(10_000_000, 14_500_000, &prefs),
            "€10M–€14.5M"
        );
        assert_eq!(
            compact_money_range(12_000, 17_000, &Preferences::default()),
            "12K–17K raw"
        );
        let code_prefs = Preferences {
            currency_code: String::from("EUR"),
            ..Preferences::default()
        };
        assert_eq!(
            compact_money_range(12_000, 17_000, &code_prefs),
            "12K–17K EUR"
        );

        let monetary: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"minimum_fee_release","value":50000000}"#).unwrap();
        assert_eq!(
            format_clause_value("minimum_fee_release", &monetary, &prefs).as_deref(),
            Some("€50,000,000")
        );
        let pct: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"top_division_relegation_salary_drop","value":25}"#)
                .unwrap();
        assert_eq!(
            format_clause_value("top_division_relegation_salary_drop", &pct, &prefs).as_deref(),
            Some("25%")
        );
        let ext: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"optional_extension_by_club","value":2}"#).unwrap();
        assert_eq!(
            format_clause_value("optional_extension_by_club", &ext, &prefs).as_deref(),
            Some("2 yrs")
        );
    }
}
