//! Renders the Squad view: its actions and the squad rows.

use super::super::*;

impl FmScoutr {
    /// The Squad tab: the club the manager runs, its players, and the whole profile of the one
    /// clicked. The list is the club's, not the first team's — the club field holds every team
    /// it runs — so each row carries its team slot.
    pub(crate) fn render_squad(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let club = self.squad.club().map(str::to_owned);
        let summary = String::from(self.squad.summary());
        let reading = self.squad.is_reading();
        let error = self.squad.error().map(str::to_owned);
        // A club picked in Clubs: say so, and offer the way back to the manager's own.
        let chosen = self
            .selected_entry()
            .and_then(|entry| self.squad.chosen_for(&entry.path))
            .cloned();
        let picked = chosen.is_some();
        let club_uid: Option<i64> = chosen
            .as_ref()
            .map(|c| i64::from(c.club_uid))
            .or_else(|| self.managed_club.as_ref().map(|(uid, _)| i64::from(*uid)));
        let club_name = club.clone().unwrap_or_else(|| String::from("Squad"));
        let mut heading = h_flex().gap_3().items_center();
        if club.is_some() || club_uid.is_some() {
            heading = heading.child(crate::graphics::crest(
                club_uid.and_then(|id| self.graphics.club(id)),
                &club_name,
                40.,
                cx.theme().muted,
                cx.theme().muted_foreground,
            ));
        }
        let mut title_block = v_flex().flex_1().min_w(px(0.)).gap_0p5().child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    Icon::new(Glyph::Squad)
                        .with_size(gpui_component::Size::Small)
                        .text_color(cx.theme().primary),
                )
                .child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .child(club_name),
                ),
        );
        if !summary.is_empty() {
            title_block = title_block.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(summary),
            );
        }
        heading = heading.child(title_block);
        if picked {
            heading = heading.child(
                div()
                    .debug_selector(|| String::from("squad-own-club"))
                    .child(
                        Button::new("squad-own-club")
                            .small()
                            .outline()
                            .icon(Glyph::ArrowLeft)
                            .label("Back to my club")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_own_squad(cx);
                            })),
                    ),
            );
        }
        let body: AnyElement = match (error, reading, club) {
            (Some(error), _, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Squad read stopped: {error}"))
                .into_any_element(),
            (None, true, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading the club and its players out of the save…")
                .into_any_element(),
            (None, false, None) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(squad_view::NO_CLUB)
                .into_any_element(),
            (None, false, Some(_)) => self.render_squad_rows(window, cx),
        };
        v_flex()
            .debug_selector(|| String::from("squad-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(heading)
            .when(!self.squad.rows().is_empty(), |pane| {
                pane.child(self.render_squad_overview(cx))
                    .child(self.render_best_xi_card(cx))
            })
            // Squad actions write the manager's own players; a club picked from Clubs is shown
            // to be read, not edited in bulk.
            .when(!picked || self.bulk_running, |pane| {
                pane.child(self.render_squad_actions(cx))
            })
            .when(!picked, |pane| {
                let mut live_bar = h_flex()
                    .debug_selector(|| String::from("squad-live-actions"))
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Live management:"),
                    );
                for (idx, (label, action, run_now)) in [
                    ("Team Sheet", "game_team_sheet", true),
                    ("Register Squad", "game_squad_register", false),
                    ("Squad Numbers", "game_squad_numbers_set", false),
                    ("Captains", "game_captains_manage", true),
                    ("Squad Planner", "game_squad_planner_read", true),
                    ("Dynamics", "game_squad_dynamics_read", true),
                ]
                .into_iter()
                .enumerate()
                {
                    live_bar = live_bar.child(
                        Button::new(("squad-live-shortcut", idx))
                            .small()
                            .compact()
                            .ghost()
                            .label(label)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.show_settings = false;
                                this.set_view(View::Manage, cx);
                                this.select_manage_action(action, None, true, window, cx);
                                if run_now {
                                    this.run_manage_action(
                                        action,
                                        serde_json::json!({}),
                                        false,
                                        cx,
                                    );
                                }
                            })),
                    );
                }
                pane.child(live_bar)
            })
            .child(body)
            .into_any_element()
    }

    /// Compact summary strip over the loaded squad: positional depth, averages, expiring
    /// contracts, loans and suspensions.
    pub(crate) fn render_squad_overview(&self, cx: &Context<Self>) -> AnyElement {
        let save_date = self
            .selected_entry()
            .and_then(|e| e.info.as_ref())
            .and_then(|info| info.game_date)
            .map(|date| date.to_string());
        let ov = squad_view::analyze(self.squad.rows(), save_date.as_deref());
        let avg_age = ov
            .avg_age
            .map_or_else(|| String::from("—"), |v| format!("{v:.1}"));
        let avg_ca = ov
            .avg_ca
            .map_or_else(|| String::from("—"), |v| format!("{v:.0}"));
        let avg_pa = ov
            .avg_pa
            .map_or_else(|| String::from("—"), |v| format!("{v:.0}"));
        let chip = |icon: Option<Glyph>, label: &str, value: String, accent: Option<gpui::Hsla>| {
            let mut tile = h_flex()
                .gap_1p5()
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .items_center()
                .text_xs();
            if let Some(glyph) = icon {
                tile = tile.child(
                    Icon::new(glyph)
                        .with_size(gpui_component::Size::Small)
                        .text_color(accent.unwrap_or(cx.theme().muted_foreground)),
                );
            }
            tile.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(accent.unwrap_or(cx.theme().foreground))
                    .child(value),
            )
        };
        let mut lines_summary = format!(
            "GK {} · DEF {} · MID {} · FWD {}",
            ov.gk, ov.def, ov.mid, ov.fwd
        );
        if ov.unknown_position > 0 {
            lines_summary.push_str(&format!(" · Unknown {}", ov.unknown_position));
        }
        let picked = self
            .selected_entry()
            .and_then(|entry| self.squad.chosen_for(&entry.path))
            .is_some();
        h_flex()
            .debug_selector(|| String::from("squad-overview-card"))
            .gap_2()
            .flex_wrap()
            .child(chip(
                Some(Glyph::Squad),
                "Squad",
                format!(
                    "{} first team · {} other slots",
                    ov.first_team, ov.youth_and_reserves
                ),
                None,
            ))
            .child(chip(
                Some(Glyph::Players),
                if ov.first_team > 0 {
                    "First-team lines"
                } else {
                    "All-player lines"
                },
                lines_summary,
                None,
            ))
            .child(chip(Some(Glyph::CalendarClock), "Avg age", avg_age, None))
            .child(chip(
                Some(Glyph::Activity),
                "Avg CA/PA",
                format!("{avg_ca} / {avg_pa}"),
                None,
            ))
            .when(ov.expiring_soon > 0, |row| {
                row.child(chip(
                    Some(Glyph::Clock),
                    "Expiring ≤6m",
                    ov.expiring_soon.to_string(),
                    Some(cx.theme().warning_active),
                ))
            })
            .when(ov.loaned_in > 0, |row| {
                row.child(chip(
                    Some(Glyph::Globe),
                    "Loaned in",
                    ov.loaned_in.to_string(),
                    None,
                ))
            })
            .when(!picked && self.squad_injured_count > 0, |row| {
                row.child(
                    chip(
                        Some(Glyph::HeartPulse),
                        "Injured",
                        self.squad_injured_count.to_string(),
                        Some(cx.theme().danger),
                    )
                    .debug_selector(|| String::from("squad-injured-badge")),
                )
            })
            .when(!picked && self.squad_loaned_out_count > 0, |row| {
                row.child(
                    chip(
                        Some(Glyph::Globe),
                        "Loaned out",
                        self.squad_loaned_out_count.to_string(),
                        None,
                    )
                    .debug_selector(|| String::from("squad-loaned-out-badge")),
                )
            })
            .when(ov.suspended > 0, |row| {
                row.child(chip(
                    Some(Glyph::Info),
                    "Suspension records",
                    ov.suspended.to_string(),
                    Some(cx.theme().warning_active),
                ))
            })
            .into_any_element()
    }

    /// Collapsible offline Best XI & Role Suitability card inside the Squad tab.
    pub(crate) fn render_best_xi_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.best_xi_open;
        let active_formation = self.best_xi_formation;
        let first_team_only = self.best_xi_first_team_only;

        let toggle_btn = {
            let btn = Button::new("squad-best-xi-toggle")
                .small()
                .icon(if open {
                    Glyph::ChevronDown
                } else {
                    Glyph::Trophy
                })
                .label(if open {
                    "Best XI & Roles · Hide"
                } else {
                    "Best XI & Roles"
                });
            let btn = if open { btn.primary() } else { btn.outline() };
            btn.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.best_xi_open = !this.best_xi_open;
                if this.best_xi_open && this.best_xi.is_none() {
                    this.recompute_best_xi(cx);
                } else {
                    cx.notify();
                }
            }))
        };

        let mut header = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                div()
                    .debug_selector(|| String::from("squad-best-xi-toggle"))
                    .child(toggle_btn),
            );

        if let Some(result) = &self.best_xi {
            header = header.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} · Avg suitability {:.1}/100 · {} candidates",
                        result.formation, result.average_rating, result.considered_players
                    )),
            );
        }

        if !open {
            return header.into_any_element();
        }

        let mut formations = h_flex().gap_1().items_center().flex_wrap();
        for (idx, spec) in tactical_ai::FORMATIONS.iter().enumerate() {
            let name = spec.name;
            let selected = active_formation == name;
            let btn = if selected {
                Button::new(("best-xi-formation", idx)).small().primary()
            } else {
                Button::new(("best-xi-formation", idx)).small().outline()
            };
            formations = formations.child(
                div()
                    .debug_selector(move || format!("best-xi-formation-{name}"))
                    .child(btn.label(name).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.best_xi_formation = name;
                            this.recompute_best_xi(cx);
                        },
                    ))),
            );
        }

        let scope_btn = Button::new("best-xi-first-team-toggle")
            .small()
            .ghost()
            .label(if first_team_only {
                "First team only · On"
            } else {
                "First team only · Off"
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.best_xi_first_team_only = !this.best_xi_first_team_only;
                this.recompute_best_xi(cx);
            }));

        let apply_live_formation = active_formation;
        let apply_live_btn = div()
            .debug_selector(|| String::from("best-xi-apply-live"))
            .child(
                Button::new("best-xi-apply-live")
                    .small()
                    .outline()
                    .icon(Glyph::Sparkles)
                    .label("Apply Lineup in Live Game")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let prefill = serde_json::json!({ "formation": apply_live_formation });
                        this.show_settings = false;
                        this.set_view(View::Manage, cx);
                        this.select_manage_action(
                            "game_tactics_set",
                            Some(&prefill),
                            true,
                            window,
                            cx,
                        );
                    })),
            );

        let mut panel = v_flex()
            .debug_selector(|| String::from("squad-best-xi-panel"))
            .w_full()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(header)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(formations)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(scope_btn)
                            .child(apply_live_btn),
                    ),
            );

        if let Some(result) = self.best_xi.clone() {
            if result.starters.is_empty() {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No eligible players found for this squad scope."),
                );
            } else {
                let mut pitch = v_flex()
                    .id("best-xi-pitch-scroll")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .gap_1p5()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background);

                for (row_idx, line_label) in [
                    (4u8, "ATK"),
                    (3u8, "AM"),
                    (2u8, "MID"),
                    (1u8, "DEF"),
                    (0u8, "GK"),
                ] {
                    let mut line_slots: Vec<&tactical_ai::AssignedSlot> = result
                        .starters
                        .iter()
                        .filter(|s| s.slot.pitch_row == row_idx)
                        .collect();
                    if line_slots.is_empty() {
                        continue;
                    }
                    line_slots.sort_by_key(|s| s.slot.pitch_col);
                    let mut row = h_flex().gap_2().items_center().flex_wrap().child(
                        div()
                            .w(px(34.))
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(line_label),
                    );
                    for starter in line_slots {
                        let score_color = if starter.score >= 75.0 {
                            cx.theme().success
                        } else if starter.score >= 60.0 {
                            cx.theme().primary
                        } else {
                            cx.theme().muted_foreground
                        };
                        row = row.child(
                            v_flex()
                                .min_w(px(126.))
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(cx.theme().border)
                                .bg(cx.theme().secondary)
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!(
                                                    "{} · {}",
                                                    starter.slot.label, starter.role_code
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(score_color)
                                                .child(format!("{:.0}/100", starter.score)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .truncate()
                                        .child(starter.player_name.clone()),
                                ),
                        );
                    }
                    pitch = pitch.child(row);
                }
                panel = panel.child(pitch);

                if !result.bench.is_empty() {
                    let mut bench_row = h_flex().gap_1().items_center().flex_wrap().child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child("Bench:"),
                    );
                    for sub in &result.bench {
                        bench_row = bench_row.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(cx.theme().secondary)
                                .text_xs()
                                .child(format!(
                                    "{} ({} {:.0})",
                                    sub.player_name, sub.best_role_code, sub.best_score
                                )),
                        );
                    }
                    panel = panel.child(bench_row);
                }
            }
        }

        panel.into_any_element()
    }

    /// Built-in squad presets, with a confirmation before any copy is written.
    pub(crate) fn render_squad_actions(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.squad.rows();
        if rows.is_empty() {
            return div().into_any_element();
        }
        let first_team = rows
            .iter()
            .filter(|row| squad_view::first_team(row))
            .count();
        let players = if self.bulk_first_team_only {
            first_team
        } else {
            rows.len()
        };
        let scope_label = if self.bulk_first_team_only {
            "First team only · On"
        } else {
            "First team only · Off"
        };
        let borrowed = self
            .selected_entry()
            .and_then(|entry| entry.info.as_ref())
            .is_some_and(|info| !info.known_build);
        let mut presets = h_flex().gap_2().flex_wrap();
        for (index, preset) in fm_core::patch::builtin_presets().into_iter().enumerate() {
            let name = preset.name.clone();
            let label = name.clone();
            let debug_name = name.clone();
            let click_name = name.clone();
            presets = presets.child(
                div()
                    .debug_selector(move || format!("squad-preset-{debug_name}"))
                    .child(
                        Button::new(("squad-preset", index))
                            .small()
                            .outline()
                            .icon(Glyph::Shield)
                            .label(label)
                            .disabled(self.bulk_running || players == 0)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.ask_bulk_preset(click_name.clone(), cx);
                            })),
                    ),
            );
        }
        presets = presets.child(
            div()
                .debug_selector(|| String::from("squad-custom-bulk-toggle"))
                .child(
                    Button::new("toggle-custom-bulk")
                        .small()
                        .ghost()
                        .icon(Glyph::SlidersHorizontal)
                        .label(if self.custom_bulk_open {
                            "Custom edit · Hide"
                        } else {
                            "Custom edit…"
                        })
                        .disabled(self.bulk_running || players == 0)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.custom_bulk_open = !this.custom_bulk_open;
                            cx.notify();
                        })),
                ),
        );
        let mut card = v_flex()
            .debug_selector(|| String::from("squad-actions"))
            .w_full()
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
                        v_flex()
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        Icon::new(Glyph::SlidersHorizontal)
                                            .with_size(gpui_component::Size::Small)
                                            .text_color(cx.theme().primary),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child("Squad actions"),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| String::from("squad-actions-scope"))
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(squad_view::scope_line(
                                        self.bulk_first_team_only,
                                        players,
                                        rows.len(),
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .debug_selector(|| String::from("squad-first-team"))
                                    .child(
                                        Button::new("toggle-bulk-first-team")
                                            .small()
                                            .outline()
                                            .label(scope_label)
                                            .disabled(self.bulk_running)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.bulk_first_team_only =
                                                        !this.bulk_first_team_only;
                                                    this.bulk_pending = None;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("writes a new save copy"),
                            ),
                    ),
            )
            .child(presets);
        if !self.custom_presets.presets.is_empty() {
            let mut saved_row = h_flex()
                .debug_selector(|| String::from("squad-saved-custom-presets"))
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{}:", self.tr("Custom Presets"))),
                );
            for (idx, preset) in self.custom_presets.presets.iter().enumerate() {
                let apply_name = preset.name.clone();
                let delete_name = preset.name.clone();
                let field_count = preset.fields.len();
                saved_row = saved_row.child(
                    h_flex()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .debug_selector(move || format!("saved-custom-preset-apply-{idx}"))
                                .child(
                                    Button::new(("saved-cpreset-apply", idx))
                                        .small()
                                        .ghost()
                                        .label(format!("{} ({field_count})", preset.name))
                                        .disabled(self.bulk_running || players == 0)
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.stage_saved_custom_preset(&apply_name, cx);
                                            },
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(move || format!("saved-custom-preset-delete-{idx}"))
                                .child(
                                    Button::new(("saved-cpreset-del", idx))
                                        .small()
                                        .ghost()
                                        .label("×")
                                        .disabled(self.bulk_running)
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.delete_custom_preset(&delete_name, cx);
                                            },
                                        )),
                                ),
                        ),
                );
            }
            card = card.child(saved_row);
        }
        if self.custom_bulk_open {
            const CATEGORIES: &[(&str, &str)] = &[
                ("All", ""),
                ("Core", "core"),
                ("Technical", "technical"),
                ("Mental", "mental"),
                ("Physical", "physical"),
                ("Goalkeeping", "goalkeeping"),
                ("Set Pieces", "set pieces"),
                ("Hidden", "hidden"),
            ];
            let all_fields = crate::custom_presets::all_writable_fields();
            let filter_text = self
                .custom_field_filter
                .read(cx)
                .value()
                .trim()
                .to_ascii_lowercase();
            let mut cat_row = h_flex().gap_1().items_center().flex_wrap();
            for (idx, &(label, query)) in CATEGORIES.iter().enumerate() {
                let active = filter_text == query;
                let btn = if active {
                    Button::new(("cbulk-cat", idx)).small().compact().primary()
                } else {
                    Button::new(("cbulk-cat", idx)).small().compact().ghost()
                };
                cat_row = cat_row.child(btn.label(label).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        this.custom_field_filter.update(cx, |input, cx| {
                            input.set_value(query.to_owned(), window, cx);
                        });
                        cx.notify();
                    },
                )));
            }
            cat_row = cat_row.child(
                div()
                    .w(px(200.))
                    .child(gpui_component::input::Input::new(&self.custom_field_filter)),
            );

            let mut field_row = h_flex().gap_1().flex_wrap();
            let mut shown_fields = 0usize;
            for (idx, spec) in all_fields.iter().enumerate() {
                let matches = if filter_text.is_empty() {
                    true
                } else if filter_text == "core" {
                    matches!(
                        spec.group,
                        "Ability" | "Match readiness" | "Club & contract" | "Reputation" | "Feet"
                    )
                } else {
                    spec.label.to_ascii_lowercase().contains(&filter_text)
                        || spec.key.to_ascii_lowercase().contains(&filter_text)
                        || spec.group.to_ascii_lowercase().contains(&filter_text)
                };
                if !matches {
                    continue;
                }
                shown_fields += 1;
                let key = spec.key;
                let selected = self.custom_bulk_field == key;
                let btn = if selected {
                    Button::new(("cbulk-field", idx))
                        .small()
                        .compact()
                        .primary()
                } else {
                    Button::new(("cbulk-field", idx))
                        .small()
                        .compact()
                        .outline()
                };
                field_row = field_row.child(btn.label(spec.label).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.custom_bulk_field = key;
                        cx.notify();
                    },
                )));
            }
            if shown_fields == 0 {
                field_row = field_row.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No writable fields match this filter."),
                );
            }
            let selected_label = all_fields
                .iter()
                .find(|f| f.key == self.custom_bulk_field)
                .map(|f| format!("{} ({})", f.label, f.group))
                .unwrap_or_else(|| self.custom_bulk_field.to_owned());

            let is_set = matches!(self.custom_bulk_op, fm_core::patch::PresetOp::Set(_));
            let is_at_least = matches!(self.custom_bulk_op, fm_core::patch::PresetOp::AtLeast(_));
            let is_add = matches!(self.custom_bulk_op, fm_core::patch::PresetOp::Add(_));

            let mut custom_panel = v_flex()
                .debug_selector(|| String::from("squad-custom-bulk-panel"))
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(cx.theme().group_box)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .child(cat_row)
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "Showing {shown_fields}/{} · Selected: {selected_label}",
                                    all_fields.len()
                                )),
                        ),
                )
                .child(
                    div()
                        .id("cbulk-fields-scroll")
                        .max_h(px(116.))
                        .overflow_y_scroll()
                        .child(field_row),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child({
                            let btn = Button::new("cbulk-op-set").small();
                            let btn = if is_set { btn.primary() } else { btn.outline() };
                            btn.label("Set =").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.custom_bulk_op = fm_core::patch::PresetOp::Set(0);
                                    cx.notify();
                                },
                            ))
                        })
                        .child({
                            let btn = Button::new("cbulk-op-atleast").small();
                            let btn = if is_at_least {
                                btn.primary()
                            } else {
                                btn.outline()
                            };
                            btn.label("At least >=").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.custom_bulk_op = fm_core::patch::PresetOp::AtLeast(0);
                                    cx.notify();
                                },
                            ))
                        })
                        .child({
                            let btn = Button::new("cbulk-op-add").small();
                            let btn = if is_add { btn.primary() } else { btn.outline() };
                            btn.label("Add +/-").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.custom_bulk_op = fm_core::patch::PresetOp::Add(1);
                                    cx.notify();
                                },
                            ))
                        })
                        .child(
                            div()
                                .w(px(140.))
                                .child(gpui_component::input::Input::new(&self.custom_bulk_value)),
                        )
                        .child(
                            Button::new("cbulk-stage")
                                .small()
                                .primary()
                                .label("Apply single")
                                .disabled(self.bulk_running || players == 0)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.stage_custom_bulk_preset(cx);
                                })),
                        )
                        .child(
                            div()
                                .debug_selector(|| String::from("cbulk-add-draft"))
                                .child(
                                    Button::new("cbulk-add-draft")
                                        .small()
                                        .outline()
                                        .label("+ Add to multi-field")
                                        .disabled(self.bulk_running)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.add_custom_preset_draft_field(cx);
                                        })),
                                ),
                        ),
                );

            if !self.custom_preset_draft.is_empty() {
                let mut draft_chips = h_flex().gap_1().items_center().flex_wrap().child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Multi-field draft:"),
                );
                for (idx, item) in self.custom_preset_draft.iter().enumerate() {
                    let op_text = match item.op {
                        crate::custom_presets::CustomOp::Set(v) => format!("= {v}"),
                        crate::custom_presets::CustomOp::AtLeast(v) => format!(">= {v}"),
                        crate::custom_presets::CustomOp::Add(v) if v >= 0 => format!("+{v}"),
                        crate::custom_presets::CustomOp::Add(v) => format!("{v}"),
                    };
                    draft_chips = draft_chips.child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().secondary)
                            .text_xs()
                            .child(format!("{} {op_text}", labels::label(&item.field)))
                            .child(
                                Button::new(("cbulk-draft-rm", idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("×")
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        if idx < this.custom_preset_draft.len() {
                                            this.custom_preset_draft.remove(idx);
                                            cx.notify();
                                        }
                                    })),
                            ),
                    );
                }
                draft_chips = draft_chips.child(
                    Button::new("cbulk-stage-draft")
                        .small()
                        .outline()
                        .label("Stage draft")
                        .disabled(self.bulk_running || players == 0)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            let draft = crate::custom_presets::SavedPreset {
                                name: String::from("Custom multi-field"),
                                fields: this.custom_preset_draft.clone(),
                            };
                            match draft.to_core_preset() {
                                Ok(preset) => {
                                    this.bulk_pending = Some(preset.name.clone());
                                    this.custom_bulk_preset = Some(preset);
                                    this.bulk_outcome = None;
                                }
                                Err(err) => {
                                    this.bulk_outcome = Some(Err(err));
                                }
                            }
                            cx.notify();
                        })),
                );
                custom_panel = custom_panel.child(draft_chips);
            }

            custom_panel = custom_panel.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .w(px(220.))
                            .child(gpui_component::input::Input::new(&self.custom_preset_name)),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("cbulk-save-preset"))
                            .child(
                                Button::new("cbulk-save-preset")
                                    .small()
                                    .outline()
                                    .label("Save Preset")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.save_custom_preset(cx);
                                    })),
                            ),
                    )
                    .when(self.custom_presets.presets.is_empty(), |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No saved custom presets yet."),
                        )
                    }),
            );

            if let Some(error) = &self.custom_presets_error {
                custom_panel = custom_panel.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(error.clone()),
                );
            }

            card = card.child(custom_panel);
        }
        if let Some(name) = &self.bulk_pending {
            let fields = self
                .custom_bulk_preset
                .as_ref()
                .filter(|preset| &preset.name == name)
                .cloned()
                .or_else(|| {
                    fm_core::patch::builtin_presets()
                        .into_iter()
                        .find(|preset| &preset.name == name)
                })
                .map(|preset| {
                    preset
                        .fields
                        .iter()
                        .map(|field| labels::label(&field.field.name()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            card = card.child(
                v_flex()
                    .debug_selector(|| String::from("squad-bulk-confirm"))
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_xs()
                            .child(format!(
                                "Apply {name} to {}? It changes {fields}. Every change is verified and journaled.",
                                squad_view::players_text(players, self.bulk_first_team_only)
                            )),
                    )
                    .when(borrowed, |confirm| {
                        confirm.child(super::shell::warning_notice(
                            "squad-bulk-borrowed-warning",
                            "This build has no registered layout. Confirm you have a backup before writing.",
                            cx,
                        ))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .when(borrowed && !self.bulk_confirm_borrowed, |row| {
                                row.child(
                                    div()
                                        .debug_selector(|| {
                                            String::from("squad-bulk-borrowed-confirm")
                                        })
                                        .child(
                                            Button::new("confirm-bulk-borrowed")
                                                .small()
                                                .outline()
                                                .label("I understand")
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, _, cx| {
                                                        this.bulk_confirm_borrowed = true;
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .debug_selector(|| String::from("squad-bulk-apply"))
                                    .child(
                                        Button::new("apply-squad-preset")
                                            .small()
                                            .primary()
                                            .label("Apply")
                                            .disabled(
                                                self.bulk_running
                                                    || (borrowed && !self.bulk_confirm_borrowed),
                                            )
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.start_bulk_apply(cx);
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                Button::new("cancel-squad-preset")
                                    .small()
                                    .ghost()
                                    .label("Cancel")
                                    .disabled(self.bulk_running)
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            this.bulk_pending = None;
                                            cx.notify();
                                        },
                                    )),
                            ),
                    ),
            );
        }
        if self.bulk_running {
            card = card.child(
                div()
                    .debug_selector(|| String::from("squad-bulk-phase"))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.bulk_outcome.is_some() {
                        // An undo keeps the outcome it reverses on screen and names no phases.
                        String::from("Restoring the fields through the journal…")
                    } else {
                        squad_view::phase_line(self.bulk_phase)
                    }),
            );
        }
        if let Some(outcome) = &self.bulk_outcome {
            card = card.child(match outcome {
                Ok(report) => {
                    let load_path = report.output.clone();
                    v_flex()
                        .gap_1()
                        .child(div().text_xs().text_color(cx.theme().success).child(
                            if report.journal.is_some() {
                                format!(
                                    "Wrote {} field(s) for {} player(s) to {} in {:.0} ms",
                                    report.edits,
                                    report.players,
                                    report.output.display(),
                                    report.ms
                                )
                            } else {
                                format!(
                                    "Restored {} field(s) into {}",
                                    report.edits,
                                    report.output.display()
                                )
                            },
                        ))
                        .when_some(report.journal.as_ref(), |status, journal| {
                            status.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("Journal: {}", journal.display())),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .when(report.journal.is_some(), |row| {
                                    row.child(
                                        div()
                                            .debug_selector(|| String::from("squad-bulk-undo"))
                                            .child(
                                                Button::new("undo-squad-preset")
                                                    .small()
                                                    .outline()
                                                    .label("Undo this bulk edit")
                                                    .disabled(self.bulk_running)
                                                    .on_click(cx.listener(
                                                        |this, _: &ClickEvent, _, cx| {
                                                            this.start_bulk_undo(cx);
                                                        },
                                                    )),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .debug_selector(|| String::from("squad-bulk-load-live"))
                                        .child(
                                            Button::new("load-bulk-copy-live")
                                                .small()
                                                .outline()
                                                .icon(Glyph::Sparkles)
                                                .label("Load edited copy in Live Game")
                                                .disabled(self.bulk_running)
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, window, cx| {
                                                        this.open_load_path_in_game(
                                                            &load_path, window, cx,
                                                        );
                                                    },
                                                )),
                                        ),
                                ),
                        )
                }
                Err(error) => div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            });
        }
        card.into_any_element()
    }

    /// The squad's rows above, the open player's profile below.
    pub(crate) fn render_squad_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<squad_view::SquadRow> = self.squad.rows().to_vec();
        if rows.is_empty() {
            return div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("The club this save names holds no players in it.")
                .into_any_element();
        }
        let opened = self.squad.opened().map(|row| row.uid);
        // Only the main pane can hold the list: the sidebar and main padding are not available
        // to squad columns. Keep the identifying fields first as the window gets narrower.
        let window_width = window.viewport_size().width;
        let sidebar_w = sidebar_width(window, self.sidebar_collapsed);
        let width = window_width - px(sidebar_w + 32.);
        let columns: Vec<usize> = if width < px(420.) {
            vec![0, 1]
        } else if width < px(540.) {
            vec![0, 1, 2]
        } else if width < px(720.) {
            vec![0, 1, 2, 3, 4]
        } else {
            (0..squad_view::HEADERS.len()).collect()
        };
        let widths: [f32; 7] = [230., 52., 90., 52., 52., 120., 96.];
        let sort = self.squad.sort();
        // The header stays above the scrolling rows, and every column sorts on a click, as
        // every other list in the window does.
        let mut header = h_flex()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for column in &columns {
            let column = *column;
            header = header.child(
                div()
                    .id(("squad-sort", column))
                    .debug_selector(move || format!("squad-sort-{column}"))
                    .w(px(widths[column]))
                    .flex_shrink_0()
                    .truncate()
                    .text_xs()
                    .cursor_pointer()
                    .text_color(cx.theme().muted_foreground)
                    .hover(|style| style.text_color(cx.theme().foreground))
                    .when(column == 0, |label| label.pl(px(34.)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.squad.sort_by(column);
                        cx.notify();
                    }))
                    .child(sort.heading(column, squad_view::HEADERS[column])),
            );
        }
        let mut list = v_flex()
            .id("squad-list")
            .debug_selector(|| String::from("squad-list"))
            .flex_1()
            .min_h(px(0.))
            .gap_1()
            .p_1()
            .overflow_y_scroll()
            .track_scroll(&self.squad.list_scroll);
        let order = self.squad.order();
        let shown = order.len().min(squad_view::CAP);
        for index in order.into_iter().take(shown) {
            let row = &rows[index];
            let selected = opened == Some(row.uid);
            let mut cells = h_flex().gap_2().items_center();
            for column in &columns {
                if *column == 0 {
                    cells = cells.child(
                        h_flex()
                            .w(px(widths[0]))
                            .flex_shrink_0()
                            .gap_2()
                            .items_center()
                            .child(crate::graphics::picture(
                                self.person_uids
                                    .get(&(row.uid as i64))
                                    .and_then(|uid| self.graphics.face(*uid)),
                                &row.name,
                                26.,
                                cx.theme().muted,
                                cx.theme().muted_foreground,
                            ))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .truncate()
                                    .text_sm()
                                    .when(selected, |name| {
                                        name.font_weight(gpui::FontWeight::SEMIBOLD)
                                    })
                                    .child(row.name.clone()),
                            ),
                    );
                } else {
                    let raw = &row.cells[*column];
                    let text = match *column {
                        squad_view::VALUE => raw
                            .parse::<i64>()
                            .map(|value| self.display_preferences.money(value))
                            .unwrap_or_else(|_| raw.clone()),
                        squad_view::TEAM => squad_view::team_label(raw),
                        _ => raw.clone(),
                    };
                    cells = cells.child(
                        div()
                            .w(px(widths[*column]))
                            .flex_shrink_0()
                            .truncate()
                            .text_sm()
                            .child(text),
                    );
                }
            }
            list = list.child(
                div()
                    .id(("squad-row", index))
                    .debug_selector(move || format!("squad-row-{index}"))
                    .cursor_pointer()
                    .rounded_sm()
                    .px_2()
                    .py_1p5()
                    .border_l_2()
                    .border_color(gpui::transparent_black())
                    .hover(|style| style.bg(cx.theme().list_hover))
                    // The open player is marked the way the sidebar marks the open save: a
                    // filled row and a rule in the accent colour, not a tint alone.
                    .when(selected, |this| {
                        this.bg(cx.theme().list_active)
                            .border_color(cx.theme().primary)
                    })
                    .child(cells)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.squad.open(index);
                        cx.notify();
                    })),
            );
        }
        let profile: AnyElement = match self.squad.opened() {
            Some(row) => {
                let row_uid = row.uid as u32;
                let pname = row.name.clone();
                let row_json = row.json.clone();
                let editing = self
                    .player_edit
                    .as_ref()
                    .is_some_and(|edit| edit.uid == row_uid);
                let mut header_row = h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("{} · every field the save holds", row.name)),
                    );
                let edit_name = pname.clone();
                let edit_json = row_json.clone();
                let mut actions_row = h_flex().gap_1().flex_wrap().child(
                    div()
                        .debug_selector(|| String::from("squad-player-edit-toggle"))
                        .child(
                            Button::new("squad-player-edit-toggle")
                                .small()
                                .compact()
                                .outline()
                                .icon(Glyph::FileText)
                                .label(if editing {
                                    "Stop editing"
                                } else {
                                    "Edit stats"
                                })
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if this.player_edit.as_ref().is_some_and(|e| e.uid == row_uid) {
                                        this.player_edit = None;
                                        this.edit_error = None;
                                        cx.notify();
                                    } else {
                                        this.start_squad_player_edit(
                                            row_uid,
                                            edit_name.clone(),
                                            &edit_json,
                                            cx,
                                        );
                                    }
                                })),
                        ),
                );
                for (idx, (label, action)) in [
                    ("Talk", "game_player_talk"),
                    ("Transfer Status", "game_transfer_status"),
                    ("Move Squad", "game_squad_move_player"),
                    ("Training", "game_individual_training_set"),
                    ("Actions", "game_player_action"),
                ]
                .into_iter()
                .enumerate()
                {
                    let name = pname.clone();
                    actions_row = actions_row.child(
                        Button::new(("squad-player-live", idx))
                            .small()
                            .compact()
                            .ghost()
                            .label(label)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.open_player_live_action(action, &name, window, cx);
                            })),
                    );
                }
                header_row = header_row.child(actions_row);
                let mut block = v_flex()
                    .id("squad-profile")
                    .debug_selector(|| String::from("squad-profile"))
                    .flex_1()
                    .min_h(px(0.))
                    .gap_1()
                    .p_2()
                    .overflow_y_scroll()
                    .child(header_row);
                if let Some(error) = &self.edit_error {
                    block = block.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .child(error.clone()),
                    );
                }
                if editing {
                    block = block.child(self.render_player_edit(cx));
                } else {
                    block = block.child(super::player_profile_sections::all_fields_table(
                        &row_json, cx,
                    ));
                }
                block.into_any_element()
            }
            None => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Select a player above to inspect their full profile.")
                .into_any_element(),
        };
        if rows.len() > shown {
            list = list.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "the list holds the first {shown} of {} players",
                        rows.len()
                    )),
            );
        }
        // The list and the open player's fields share the room below the actions, so a long
        // squad is no longer cut at a fixed height above an empty pane.
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(v_flex().flex_1().min_h(px(160.)).child(header).child(list))
            .child(profile)
            .into_any_element()
    }
}
