//! The selected player's lightweight, dismissible profile drawer. The table stays mounted
//! underneath, so closing the drawer preserves horizontal/vertical scroll and manual widths.
use super::super::*;
use super::player_profile_sections::{compact_money, compact_money_range, percent_bar, readable};
use crate::app::player_profile_data::{
    condition_percent, estimate_market_value, potential_range_label, sharpness_percent,
};
use serde_json::Value;

impl FmScoutr {
    pub(crate) fn render_player_profile(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(profile) = self.player_profile.clone() else {
            return div().into_any_element();
        };
        let player = &profile.row;
        // Use the actual main-pane width, not the table's 320 px minimum, so a drawer still
        // fits very narrow windows without pushing content behind the sidebar.
        let main_width = f32::from(window.viewport_size().width)
            - sidebar_width(window, self.sidebar_collapsed)
            - 36.;
        // When the strip of table left beside the drawer would be too narrow to read, the drawer
        // takes the whole pane rather than cutting the filter bar mid-word.
        let target_width = 500.;
        let full_width = main_width - target_width < 240.;
        let profile_width = if full_width {
            main_width.max(210.)
        } else {
            target_width
        };

        let save_year = self
            .selected_entry()
            .and_then(|entry| entry.info.as_ref())
            .and_then(|info| info.game_date)
            .map(|date| i32::from(date.year))
            .or_else(|| {
                self.selected_snapshot()
                    .and_then(|snap| snap.game_date.as_deref())
                    .and_then(|d| d.get(0..4)?.parse::<i32>().ok())
            });

        let editing = self
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid == profile.row.uid as u32);
        let ready_json = match &profile.detail {
            PlayerProfileLoad::Ready(json) => Some(json.clone()),
            _ => None,
        };
        let parsed_json: Option<Value> = ready_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<Value>(json).ok());

        // --- Compact Top Bar Actions ---
        let star_uid = profile.row.uid;
        let starred = self.is_shortlisted(star_uid);
        let star_action = div()
            .debug_selector(|| String::from("player-shortlist-toggle"))
            .child({
                let button = Button::new("toggle-player-shortlist")
                    .small()
                    .compact()
                    .icon(Glyph::Star)
                    .label(if starred { "Saved" } else { "Shortlist" })
                    .tooltip(if starred {
                        "Remove this player from the career's shortlist"
                    } else {
                        "Star this player in the career's shortlist; the save is not changed"
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_shortlist(star_uid, cx);
                    }));
                if starred {
                    button.primary()
                } else {
                    button.outline()
                }
            });

        let compare_row = profile.row.clone();
        let compare_uid = compare_row.uid;
        let candidate = self.compare_candidate.clone();
        let compare_action = ready_json.clone().map(|json| {
            let is_comparing = candidate
                .as_ref()
                .is_some_and(|candidate| candidate.uid == compare_row.uid);
            let (_long_label, tooltip) = crate::player_compare::compare_button_text(
                candidate
                    .as_ref()
                    .map(|candidate| (candidate.uid, candidate.name.as_str())),
                compare_row.uid,
            );
            div()
                .debug_selector(|| String::from("player-compare-select"))
                .child({
                    let button = Button::new("select-player-for-compare")
                        .small()
                        .compact()
                        .icon(Glyph::Compare)
                        .label(if is_comparing { "Comparing" } else { "Compare" })
                        .tooltip(tooltip)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.select_for_comparison(compare_row.clone(), json.clone(), cx);
                        }));
                    if is_comparing {
                        button.primary()
                    } else {
                        button.outline()
                    }
                })
                .into_any_element()
        });
        let compare_note: Option<AnyElement> = match (&candidate, &self.compare_error) {
            (_, Some(error)) => Some(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
            ),
            (Some(candidate), None)
                if !candidate.name.is_empty() && candidate.uid != compare_uid =>
            {
                Some(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{} is selected for comparison; open another player to compare.",
                            candidate.name
                        ))
                        .into_any_element(),
                )
            }
            _ => None,
        };

        let edit_ready = ready_json.is_some();
        let edit_uid = profile.row.uid as u32;
        // A refusal known before the click disables the button and is said beside it, rather
        // than a click that seems to do nothing.
        let edit_refusal = (!editing).then(|| self.player_edit_refusal()).flatten();
        let edit_action: Option<AnyElement> = (edit_ready || editing).then(|| {
            div()
                .debug_selector(|| String::from("player-edit-toggle"))
                .child(
                    Button::new("toggle-player-edit")
                        .small()
                        .compact()
                        .outline()
                        .icon(Glyph::FileText)
                        .label(if editing { "Stop editing" } else { "Edit" })
                        .disabled(edit_refusal.is_some())
                        .tooltip(edit_refusal.unwrap_or(
                            "Stage fixed-width changes and write them to a verified copy",
                        ))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if this
                                .player_edit
                                .as_ref()
                                .is_some_and(|edit| edit.uid == edit_uid)
                            {
                                this.player_edit = None;
                                this.edit_error = None;
                            } else {
                                this.start_player_edit(cx);
                            }
                            cx.notify();
                        })),
                )
                .into_any_element()
        });
        let edit_note: Option<AnyElement> = match (&self.edit_error, &self.player_edit) {
            (None, _) if edit_ready && edit_refusal.is_some() => Some(
                div()
                    .debug_selector(|| String::from("player-edit-refusal"))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(edit_refusal.unwrap_or_default())
                    .into_any_element(),
            ),
            (Some(error), _) => Some(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
            ),
            (None, Some(edit)) if edit.uid == profile.row.uid as u32 => Some(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(match &edit.status {
                        EditStatus::Applied { .. } => String::from(
                            "Applied to a new save copy. The editor keeps the journal for undo.",
                        ),
                        EditStatus::Undone { .. } => {
                            String::from("The edit was undone into a new save copy.")
                        }
                        _ => format!(
                            "{} change(s) staged. Editing writes a new save copy; the source is never touched.",
                            edit.changed_count()
                        ),
                    })
                    .into_any_element(),
            ),
            _ => None,
        };

        let top_bar = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(150.))
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .debug_selector(|| String::from("player-profile-close"))
                            .flex_shrink_0()
                            .child(
                                Button::new("close-player-profile")
                                    .ghost()
                                    .small()
                                    .compact()
                                    .icon(Glyph::ArrowLeft)
                                    .label("Back")
                                    .tooltip("Return to the players table")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.player_profile = None;
                                        this.player_edit = None;
                                        this.edit_error = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(player.name.clone()),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .flex_shrink_0()
                    .child(star_action)
                    .children(compare_action)
                    .children(edit_action),
            );

        // Fixed tabs strip when profile JSON is ready and not editing.
        let fixed_tabs = (!editing && edit_ready).then(|| self.render_profile_tabs(cx));

        // --- Scrollable Main Content ---
        let body: AnyElement = if editing {
            self.render_player_edit(cx)
        } else {
            let hero = self.render_player_hero_card(&profile, parsed_json.as_ref(), save_year, cx);
            let tab_content: AnyElement = match &profile.detail {
                PlayerProfileLoad::Loading => v_flex()
                    .p_3()
                    .gap_2()
                    .child(div().text_sm().child("Loading this player's full profile…"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Reading one archived record; the save file is not reopened."),
                    )
                    .into_any_element(),
                PlayerProfileLoad::Failed(error) => v_flex()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child("Profile unavailable"),
                    )
                    .child(div().text_xs().child(error.clone()))
                    .into_any_element(),
                PlayerProfileLoad::Ready(json) => self.render_profile_tab_body(
                    json,
                    parsed_json.as_ref(),
                    profile_width,
                    save_year,
                    cx,
                ),
            };
            let scroller_id = self
                .player_profile_section
                .scroller_id(self.player_profile_all_fields);
            div()
                .id(scroller_id)
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .pr_1()
                .child(
                    v_flex()
                        .gap_3()
                        .pb_3()
                        .child(hero)
                        .child(div().h(px(1.)).w_full().bg(cx.theme().border))
                        .child(tab_content),
                )
                .into_any_element()
        };

        let panel = v_flex()
            .debug_selector(|| String::from("player-profile-popup"))
            .occlude()
            .w(px(profile_width))
            .when(full_width, |panel| panel.flex_1())
            .h_full()
            .gap_2()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(top_bar)
            .children(compare_note)
            .children(edit_note)
            .children(fixed_tabs)
            .child(body)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("From the selected imported snapshot"),
            );

        div()
            .debug_selector(|| String::from("player-profile-backdrop"))
            .absolute()
            .inset_0()
            .flex()
            .justify_end()
            // A backdrop sibling must not be an ancestor of the panel's buttons; otherwise
            // mouse-down propagation is blocked and real clicks fail (unlike headless clicks).
            .child(
                div()
                    .occlude()
                    .flex_1()
                    .h_full()
                    // Dim what the drawer covers, so the strip of table beside it reads as
                    // set aside rather than as part of the drawer.
                    .bg(gpui::black().opacity(if cx.theme().is_dark() { 0.5 } else { 0.28 }))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.player_profile = None;
                            this.player_edit = None;
                            this.edit_error = None;
                            cx.notify();
                        }),
                    ),
            )
            .child(panel)
            .into_any_element()
    }

    fn render_player_hero_card(
        &self,
        profile: &OpenPlayerProfile,
        parsed_json: Option<&Value>,
        save_year: Option<i32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let player = &profile.row;
        let portrait = crate::graphics::picture(
            player.unique_id.and_then(|uid| self.graphics.face(uid)),
            &player.name,
            76.,
            cx.theme().muted,
            cx.theme().muted_foreground,
        );

        let nation_text = parsed_json
            .and_then(|v| v.get("nation_id"))
            .and_then(|n| match n {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                Value::Number(num) => num.as_i64().map(|id| crate::nations::label(Some(id)).text),
                _ => None,
            })
            .or_else(|| {
                player
                    .nation_id
                    .map(|id| crate::nations::label(Some(id)).text)
            });

        let mut info = v_flex().flex_1().min_w(px(0.)).gap_1().child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_base()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .child(player.name.clone()),
                )
                .when(!player.positions.is_empty(), |row| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().primary.opacity(0.14))
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(readable(cx.theme().primary, cx))
                            .child(player.positions.join(", ")),
                    )
                }),
        );

        if let Some(club) = &player.club {
            let filter_club = club.clone();
            info = info.child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(crate::graphics::crest(
                        player.club_uid.and_then(|uid| self.graphics.club(uid)),
                        club,
                        20.,
                        cx.theme().muted,
                        cx.theme().muted_foreground,
                    ))
                    // The club name is a link to the Players table filtered to that club.
                    .child(
                        div()
                            .id("player-profile-club")
                            .debug_selector(|| String::from("player-profile-club"))
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .truncate()
                            .text_color(cx.theme().link)
                            .cursor_pointer()
                            .hover(|link| link.underline())
                            .tooltip(|window, cx| {
                                gpui_component::tooltip::Tooltip::new(
                                    "Show this club's players in the table",
                                )
                                .build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.filter_by_club(&filter_club, window, cx);
                            }))
                            .child(club.clone()),
                    ),
            );
        } else {
            info = info.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Free agent"),
            );
        }

        let mut meta = h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .text_xs()
            .text_color(cx.theme().muted_foreground);
        if let Some(nation) = nation_text {
            meta = meta.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Icon::new(Glyph::Globe)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(nation),
            );
        }
        if let Some(age) = player.age {
            meta = meta.child(format!("Age {age}"));
        }
        meta = meta.child(format!("ID · {}", player.uid));
        info = info.child(meta);

        // --- KPI Strip (CA, PA / potential range, Real Value, Est. Value, Wage) ---
        let pa_display = player
            .potential_ability
            .map(|pa| pa.to_string())
            .or_else(|| parsed_json.and_then(potential_range_label))
            .unwrap_or_else(|| String::from("—"));

        let real_value_raw = player.transfer_value.or_else(|| {
            parsed_json
                .and_then(|v| v.get("transfer_value"))
                .and_then(Value::as_i64)
        });
        let real_value_display = real_value_raw
            .map(|v| compact_money(v, &self.display_preferences))
            .unwrap_or_else(|| String::from("Not listed"));
        let real_value_tooltip = real_value_raw.map(|v| self.display_preferences.money(v));

        let est_range = estimate_market_value(
            player.age,
            Some(player.current_ability),
            player.potential_ability,
            player.wage,
            player.contract_end.as_deref(),
            save_year,
        );
        let est_display = est_range
            .map(|(lo, hi)| compact_money_range(lo, hi, &self.display_preferences))
            .unwrap_or_else(|| String::from("—"));
        let est_tooltip = est_range.map(|(lo, hi)| {
            format!(
                "Estimated market value: {} – {}",
                self.display_preferences.money(lo),
                self.display_preferences.money(hi)
            )
        });

        let wage_display = player
            .wage
            .map(|w| self.display_preferences.wage(w))
            .unwrap_or_else(|| String::from("—"));

        let ca_color = if player.current_ability >= 160 {
            Some(readable(cx.theme().warning, cx))
        } else if player.current_ability >= 135 {
            Some(readable(cx.theme().success, cx))
        } else if player.current_ability >= 110 {
            Some(readable(cx.theme().primary, cx))
        } else {
            None
        };
        let pa_color = player.potential_ability.and_then(|pa| {
            if pa >= 170 {
                Some(readable(cx.theme().warning, cx))
            } else if pa >= 145 {
                Some(readable(cx.theme().success, cx))
            } else {
                None
            }
        });

        let kpi_items: [(&str, String, Option<gpui::Hsla>, Option<String>); 5] = [
            ("CA", player.current_ability.to_string(), ca_color, None),
            ("PA", pa_display, pa_color, None),
            ("Value", real_value_display, None, real_value_tooltip),
            ("Est. Value", est_display, None, est_tooltip),
            ("Wage", wage_display, None, None),
        ];
        let mut stats = h_flex().gap_1p5().flex_wrap();
        for (idx, (label, value, color, tooltip)) in kpi_items.into_iter().enumerate() {
            let tile_min_w = if idx == 3 { 92. } else { 66. };
            let mut tile = v_flex()
                .id(("player-hero-kpi", idx))
                .min_w(px(tile_min_w))
                .flex_1()
                .gap_0p5()
                .px_2()
                .py_1p5()
                .rounded_md()
                .bg(cx.theme().group_box)
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(label),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .when_some(color, |d, c| d.text_color(c))
                        .child(value),
                );
            if let Some(tip) = tooltip {
                tile = tile.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                });
            }
            stats = stats.child(tile);
        }

        // --- Condition & Sharpness mini-bars ---
        let cond = parsed_json.and_then(condition_percent);
        let sharp = parsed_json.and_then(sharpness_percent);
        let fitness_strip = (cond.is_some() || sharp.is_some()).then(|| {
            let mut row = h_flex().gap_3().flex_wrap();
            if let Some(pct) = cond {
                row = row.child(percent_bar(Glyph::HeartPulse, "Condition", pct, cx));
            }
            if let Some(pct) = sharp {
                row = row.child(percent_bar(Glyph::Activity, "Sharpness", pct, cx));
            }
            row.into_any_element()
        });

        // --- Top 3 Best Roles ---
        let best_roles = match &profile.detail {
            PlayerProfileLoad::Ready(json) => {
                let top: Vec<_> = tactical_ai::evaluate_player_roles(json)
                    .into_iter()
                    .filter(|r| r.score > 0.0)
                    .take(3)
                    .collect();
                if top.is_empty() {
                    None
                } else {
                    let mut row = h_flex()
                        .debug_selector(|| String::from("player-best-roles"))
                        .gap_1p5()
                        .items_center()
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Best Roles:"),
                        );
                    for role in top {
                        let score_color = if role.score >= 75.0 {
                            readable(cx.theme().success, cx)
                        } else if role.score >= 60.0 {
                            readable(cx.theme().primary, cx)
                        } else {
                            cx.theme().muted_foreground
                        };
                        row = row.child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(cx.theme().secondary)
                                .text_xs()
                                .child(format!("{} ({})", role.role_name, role.best_position))
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(score_color)
                                        .child(format!("{:.0}/100", role.score)),
                                ),
                        );
                    }
                    Some(row.into_any_element())
                }
            }
            _ => None,
        };

        // --- Live Game Quick Actions ---
        let live_player_name = profile.row.name.clone();
        let mut live_row = h_flex()
            .debug_selector(|| String::from("player-live-actions"))
            .gap_1()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Live:"),
            );
        for (idx, (label, action)) in [
            ("Report", "game_player_read"),
            ("Offer", "game_transfer_offer"),
            ("Shortlist", "game_shortlist_manage"),
            ("Status", "game_transfer_status"),
            ("Talk", "game_player_talk"),
            ("Actions", "game_player_action"),
        ]
        .into_iter()
        .enumerate()
        {
            let pname = live_player_name.clone();
            live_row = live_row.child(
                Button::new(("player-live-action", idx))
                    .small()
                    .compact()
                    .ghost()
                    .label(label)
                    .tooltip(format!("Open {label} for {pname} in Manage"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_player_live_action(action, &pname, window, cx);
                    })),
            );
        }

        // --- Manager Note ---
        let note_uid = profile.row.uid;
        let saved_note = self
            .selected_entry()
            .and_then(|entry| self.notes.get(&entry.name, NoteKind::Player, note_uid))
            .map(str::to_owned);
        let editing_note = self.note_target == Some((NoteKind::Player, note_uid));
        let mut note_card = v_flex()
            .debug_selector(|| String::from("player-note-section"))
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box);
        if editing_note {
            note_card = note_card
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child("Manager Note"),
                )
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(gpui_component::input::Input::new(&self.note_input)),
                        )
                        .child(
                            div()
                                .debug_selector(|| String::from("player-note-save"))
                                .child(
                                    Button::new("save-player-note")
                                        .small()
                                        .primary()
                                        .label("Save note")
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.save_entity_note(
                                                    NoteKind::Player,
                                                    note_uid,
                                                    cx,
                                                );
                                            },
                                        )),
                                ),
                        )
                        .child(
                            Button::new("done-player-note")
                                .small()
                                .ghost()
                                .label("Done")
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.note_target = None;
                                    cx.notify();
                                })),
                        ),
                );
        } else {
            note_card = note_card.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Manager Note:"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_xs()
                                    .truncate()
                                    .when(saved_note.is_none(), |d| {
                                        d.text_color(cx.theme().muted_foreground)
                                    })
                                    .child(
                                        saved_note
                                            .clone()
                                            .unwrap_or_else(|| String::from("No note yet")),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("player-note-edit"))
                            .child(
                                Button::new("edit-player-note")
                                    .small()
                                    .compact()
                                    .outline()
                                    .label(if saved_note.is_some() {
                                        "Edit note"
                                    } else {
                                        "Add note"
                                    })
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.sync_note_input_for(
                                                NoteKind::Player,
                                                note_uid,
                                                window,
                                                cx,
                                            );
                                            cx.notify();
                                        },
                                    )),
                            ),
                    ),
            );
        }
        if let Some(error) = &self.notes_error {
            note_card = note_card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }

        v_flex()
            .gap_2()
            .child(h_flex().gap_3().items_center().child(portrait).child(info))
            .child(stats)
            .children(fitness_strip)
            .children(best_roles)
            .child(live_row)
            .child(note_card)
            .into_any_element()
    }
}
