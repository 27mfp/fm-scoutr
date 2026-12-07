//! Renders interactive, Football Manager–specific domain boards inside the Manage workspace.
//!
//! Whenever a live read runs (Team Sheet, Inbox View, Tactics & Effectiveness, Team & Opposition
//! Instructions, Set Pieces, Data Hub, Opposition Report, Scout Reports / Shortlist / Scouting /
//! Transfers / Contract / Trade Offer, Captains & Squad Planner, League Standings & Board
//! Requests, Job Market, Staff Responsibilities, Individual Training, Intensity & Mentoring), the
//! matching domain tab displays live interactive boards with direct action buttons.

use super::super::*;
use crate::manage_view::ManageTab;
use serde_json::json;

/// Safety cap for scrollable domain board lists so full squads, leagues, fixtures, and transfer
/// tables remain visible without artificial 15/20-row truncation.
const BOARD_LIST_CAP: usize = 200;

#[derive(Clone, Copy)]
enum PitchClickMode {
    Tactics,
    MatchDayPreMatch,
    MatchDayLive,
}

impl FmScoutr {
    /// Render the interactive board(s) for the active Manage tab when data has been loaded.
    pub(crate) fn render_manage_domain_board(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let board = match self.manage.tab {
            ManageTab::Career => self.render_career_board(cx),
            ManageTab::Inbox => self.render_inbox_detail_board(cx),
            ManageTab::Tactics => self.render_tactics_board(cx),
            ManageTab::MatchDay => self.render_match_day_board(cx),
            ManageTab::Squad => self.render_squad_live_board(cx),
            ManageTab::Recruitment => self.render_recruitment_board(cx),
            ManageTab::Club => self.render_club_board(cx),
            ManageTab::Staff => self.render_staff_board(cx),
            ManageTab::Training => self.render_training_board(cx),
            ManageTab::SaveTools | ManageTab::Diagnostics | ManageTab::AllActions => None,
        }?;

        Some(
            div()
                .id("manage-domain-board-scroll")
                .flex_shrink_0()
                .max_h(px(460.))
                .overflow_y_scroll()
                .child(board)
                .into_any_element(),
        )
    }

    fn board_card(selector: &'static str, title: impl Into<String>, cx: &Context<Self>) -> Div {
        Self::board_card_with_header(selector, title, None, cx)
    }

    fn board_card_with_header(
        selector: &'static str,
        title: impl Into<String>,
        header_actions: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .debug_selector(move || String::from(selector))
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title.into()),
                    )
                    .children(header_actions),
            )
    }

    fn inline_run_btn(
        &self,
        id: &'static str,
        label: &'static str,
        action: &'static str,
        args: serde_json::Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.manage.running_action.is_some();
        Button::new(id)
            .small()
            .compact()
            .ghost()
            .icon(Glyph::Refresh)
            .label(label)
            .disabled(busy)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select_manage_action(action, Some(&args), false, window, cx);
                this.run_manage_action(action, args.clone(), false, cx);
            }))
            .into_any_element()
    }

    /// Reusable 2D visual football pitch card displaying starting lines top-to-bottom
    /// (`AM/FWD -> MID/W -> DM/WB -> DEF -> GK`).
    fn render_pitch_2d(
        &self,
        lines: Vec<Vec<manage_boards::PitchNode>>,
        mode: PitchClickMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pitch_bg = gpui::rgb(0x164227);
        let pitch_border = gpui::rgb(0x2d6a45);
        let pitch_line = gpui::rgba(0xffffff26);
        let badge_bg = gpui::rgba(0x0b2516d8);
        let badge_hover = gpui::rgb(0x215c38);
        let badge_border = gpui::rgba(0x74c69d66);
        let text_primary = gpui::rgb(0xf4faf5);
        let text_role = gpui::rgb(0xb7e4c7);
        let text_rating = gpui::rgb(0xffd166);
        let text_flag = gpui::rgb(0xff9f1c);

        let hint = match mode {
            PitchClickMode::Tactics => "Click a player to edit tactical role",
            PitchClickMode::MatchDayPreMatch => "Click a player to adjust lineup slot",
            PitchClickMode::MatchDayLive => "Click a player to prepare live substitution",
        };

        let mut pitch = v_flex()
            .debug_selector(|| String::from("board-pitch-view"))
            .gap_1p5()
            .p_3()
            .rounded_md()
            .bg(pitch_bg)
            .border_1()
            .border_color(pitch_border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pb_1()
                    .border_b_1()
                    .border_color(pitch_line)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(text_primary)
                            .child("2D Tactical Pitch"),
                    )
                    .child(div().text_xs().text_color(text_role).child(hint)),
            );

        let mut global_idx = 0usize;
        let line_tags = ["GK", "DEF", "DM", "MID", "ATK"];
        for (line_idx, nodes) in lines.into_iter().enumerate().rev() {
            if nodes.is_empty() {
                continue;
            }
            if line_idx == 1 {
                pitch = pitch.child(div().w_full().h(px(1.)).bg(pitch_line));
            }
            let tag = line_tags.get(line_idx).copied().unwrap_or("");
            let mut row = h_flex()
                .w_full()
                .gap_2()
                .py_1()
                .items_center()
                .justify_around()
                .flex_wrap()
                .child(
                    div()
                        .w(px(28.))
                        .text_xs()
                        .text_color(gpui::rgba(0xd8f3dc88))
                        .child(tag),
                );
            for node in nodes {
                let id_idx = global_idx;
                global_idx += 1;
                let slot_index = node.slot_index;
                let player_name = node.name.clone();
                let header_label = match node.shirt {
                    Some(shirt) => format!("{} #{shirt}", node.slot),
                    None => node.slot.clone(),
                };
                let role_line = match (&node.role, &node.oop_role) {
                    (Some(ip), Some(oop)) if ip != oop => Some(format!("{ip} / {oop}")),
                    (Some(ip), _) => Some(ip.clone()),
                    (None, Some(oop)) => Some(oop.clone()),
                    (None, None) => None,
                };
                row = row.child(
                    v_flex()
                        .id(("pitch-node", id_idx))
                        .min_w(px(108.))
                        .max_w(px(154.))
                        .px_2()
                        .py_1()
                        .gap_0p5()
                        .rounded_md()
                        .bg(badge_bg)
                        .border_1()
                        .border_color(badge_border)
                        .cursor_pointer()
                        .hover(move |el| el.bg(badge_hover))
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, window, cx| match mode {
                                PitchClickMode::Tactics => {
                                    let args = match slot_index {
                                        Some(slot) => json!({"slot": slot}),
                                        None => json!({}),
                                    };
                                    this.select_manage_action(
                                        "game_role_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                }
                                PitchClickMode::MatchDayPreMatch => {
                                    let args = match slot_index {
                                        Some(slot) => json!({"slot": slot, "player": player_name}),
                                        None => json!({"player": player_name}),
                                    };
                                    this.select_manage_action(
                                        "game_lineup_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                }
                                PitchClickMode::MatchDayLive => {
                                    let args = json!({"out": player_name});
                                    this.select_manage_action(
                                        "game_match_sub",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                }
                            }),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(text_role)
                                        .child(header_label),
                                )
                                .when_some(node.rating.clone(), |hdr, rating| {
                                    hdr.child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(text_rating)
                                            .child(rating),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(text_primary)
                                .child(node.name),
                        )
                        .when_some(role_line, |col, role| {
                            col.child(div().truncate().text_xs().text_color(text_role).child(role))
                        })
                        .when_some(node.flag.clone(), |col, flag| {
                            col.child(div().truncate().text_xs().text_color(text_flag).child(flag))
                        }),
                );
            }
            pitch = pitch.child(row);
        }

        pitch.into_any_element()
    }

    fn render_career_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let jobs = self.manage.boards.club_career.jobs.clone();
        if jobs.is_empty() {
            return None;
        }
        let mut rows = v_flex().gap_1();
        for (idx, job) in jobs.iter().take(BOARD_LIST_CAP).enumerate() {
            let club_apply = job.club.clone();
            let club_interest = job.club.clone();
            let meta = [
                job.competition.clone(),
                job.nation.clone(),
                job.security.clone(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            rows = rows.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(cx.theme().background)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(job.club.clone()),
                            )
                            .when(!meta.is_empty(), |col| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(meta),
                                )
                            }),
                    )
                    .child(
                        Button::new(("job-apply", idx))
                            .small()
                            .outline()
                            .label("Apply")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"club": club_apply, "action": "apply"});
                                this.select_manage_action(
                                    "game_job_apply",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new(("job-interest", idx))
                            .small()
                            .ghost()
                            .label("Interest")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args =
                                    json!({"club": club_interest, "action": "declare_interest"});
                                this.select_manage_action(
                                    "game_job_apply",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            );
        }
        let refresh = self.inline_run_btn(
            "board-jobs-refresh",
            "Refresh",
            "game_job_market_read",
            json!({}),
            cx,
        );
        Some(
            Self::board_card_with_header(
                "board-job-market",
                format!("Job Market ({} clubs)", jobs.len()),
                Some(refresh),
                cx,
            )
            .child(
                div()
                    .id("board-jobs-scroll")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(rows),
            )
            .into_any_element(),
        )
    }

    fn render_inbox_detail_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let detail = self.manage.boards.inbox_detail.clone()?;
        let msg_idx = detail.index;
        let busy = self.manage.running_action.is_some();
        let refresh = self.inline_run_btn(
            "board-inbox-refresh",
            "Re-read",
            "game_inbox_view",
            json!({"index": msg_idx}),
            cx,
        );
        let mut card = Self::board_card_with_header(
            "board-inbox-detail",
            format!("Message #{} · {}", detail.index, detail.title),
            Some(refresh),
            cx,
        );
        if let Some(sender) = &detail.sender {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("From: {sender}")),
            );
        }
        if let Some(body) = &detail.body {
            card = card.child(
                div()
                    .id("board-inbox-body")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .text_xs()
                    .child(body.clone()),
            );
        }
        if !detail.actions.is_empty() {
            let mut row = h_flex().gap_1p5().flex_wrap().items_center().child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Message actions:"),
            );
            for (idx, action_label) in detail.actions.iter().enumerate() {
                let label = action_label.clone();
                row = row.child(
                    Button::new(("inbox-open-act", idx))
                        .small()
                        .outline()
                        .label(label.clone())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let args = json!({"index": msg_idx, "action": label});
                            this.select_manage_action(
                                "game_inbox_open_action",
                                Some(&args),
                                false,
                                window,
                                cx,
                            );
                        })),
                );
            }
            card = card.child(row);
        }
        if !detail.advice_items.is_empty() {
            let mut advice_rows = v_flex().gap_1();
            for item in detail.advice_items.iter().take(BOARD_LIST_CAP) {
                let advice_text = item.advice.clone().unwrap_or_default();
                let status = item
                    .done
                    .clone()
                    .or_else(|| item.action.clone())
                    .unwrap_or_default();
                advice_rows = advice_rows.child(
                    h_flex()
                        .gap_2()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!("#{} {}", item.index, item.subject)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(advice_text),
                        )
                        .when(!status.is_empty(), |r| {
                            r.child(div().text_xs().text_color(cx.theme().primary).child(status))
                        }),
                );
            }
            let advice_box = v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(format!(
                                    "Staff Advice ({} item(s))",
                                    detail.advice_items.len()
                                )),
                        )
                        .child(
                            Button::new("inbox-advice-preview")
                                .small()
                                .primary()
                                .label("Preview All Advice")
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"index": msg_idx, "apply": false});
                                    this.select_manage_action(
                                        "game_advice_apply",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                    this.run_manage_action("game_advice_apply", args, false, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .id("board-inbox-advice-scroll")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .child(advice_rows),
                );
            card = card.child(advice_box);
        }
        Some(card.into_any_element())
    }

    fn render_tactics_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tactics = self.manage.boards.tactics.clone();
        let team_ins = self.manage.boards.team_instructions.clone();
        let opp_ins = self.manage.boards.opposition_instructions.clone();
        let set_pieces = self.manage.boards.set_pieces.clone();
        let data_hub = self.manage.boards.data_hub.clone();
        let opp_report = self.manage.boards.opposition_report.clone();

        let has_tactics = !tactics.tactic_slots.is_empty()
            || !tactics.slots.is_empty()
            || tactics.overall.is_some();
        let has_team_ins =
            !team_ins.in_possession.is_empty() || !team_ins.out_of_possession.is_empty();
        let has_set_pieces = set_pieces.routine.is_some()
            || set_pieces.priorities.is_some()
            || set_pieces.takers.is_some()
            || !set_pieces.penalty_takers.is_empty();

        if !has_tactics
            && !has_team_ins
            && opp_ins.is_none()
            && !has_set_pieces
            && data_hub.is_none()
            && opp_report.is_none()
        {
            return None;
        }

        let mut outer = v_flex().gap_2();

        if has_tactics {
            let header_actions = h_flex()
                .gap_1()
                .child(self.inline_run_btn(
                    "board-tactics-refresh-eff",
                    "Effectiveness",
                    "game_tactic_effectiveness_read",
                    json!({}),
                    cx,
                ))
                .child(self.inline_run_btn(
                    "board-tactics-refresh-roles",
                    "Roles",
                    "game_roles_read",
                    json!({}),
                    cx,
                ))
                .into_any_element();
            let mut card = Self::board_card_with_header(
                "board-tactics",
                "Live Tactics & Role Fit",
                Some(header_actions),
                cx,
            );

            if !tactics.tactic_slots.is_empty() {
                let mut slot_row = h_flex().gap_1p5().flex_wrap().items_center().child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Tactic slots:"),
                );
                for ts in &tactics.tactic_slots {
                    let slot_num = ts.slot;
                    let label = match &ts.name {
                        Some(name) => format!("Slot {slot_num}: {name}"),
                        None => format!("Slot {slot_num}"),
                    };
                    let btn = if ts.active {
                        Button::new(("tac-slot", slot_num as usize))
                            .small()
                            .primary()
                    } else {
                        Button::new(("tac-slot", slot_num as usize))
                            .small()
                            .outline()
                    };
                    slot_row = slot_row.child(btn.label(label).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            let args = json!({"slot": slot_num});
                            this.select_manage_action(
                                "game_tactic_choose",
                                Some(&args),
                                false,
                                window,
                                cx,
                            );
                        },
                    )));
                }
                card = card.child(slot_row);
            }

            let metrics: Vec<(&str, String)> = [
                ("Overall", tactics.overall.clone()),
                ("Understanding", tactics.understanding.clone()),
                ("Player Ability", tactics.player_ability.clone()),
                ("Buy-in", tactics.buy_in.clone()),
                ("Next Match", tactics.next_match.clone()),
            ]
            .into_iter()
            .filter_map(|(label, val)| val.map(|v| (label, v)))
            .collect();
            if !metrics.is_empty() {
                let mut chips = h_flex().gap_2().flex_wrap();
                for (label, val) in metrics {
                    chips = chips.child(
                        h_flex()
                            .gap_1()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .text_xs()
                            .child(div().text_color(cx.theme().muted_foreground).child(label))
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(val)),
                    );
                }
                card = card.child(chips);
            }

            if !tactics.warnings.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .child(format!("Warnings: {}", tactics.warnings.join(" · "))),
                );
            }

            if !tactics.slots.is_empty() {
                let lines = manage_boards::pitch_lines_from_tactics(&tactics);
                card = card.child(self.render_pitch_2d(lines, PitchClickMode::Tactics, cx));

                let mut list = v_flex().gap_1();
                for (idx, slot) in tactics.slots.iter().take(BOARD_LIST_CAP).enumerate() {
                    let slot_num = slot.slot;
                    let slot_pi = slot.slot;
                    let pos = slot
                        .position
                        .clone()
                        .unwrap_or_else(|| format!("#{slot_num}"));
                    let player = slot.player.clone().unwrap_or_else(|| String::from("Empty"));
                    let roles = format!(
                        "IP: {} · OOP: {}",
                        slot.ip_role.as_deref().unwrap_or("—"),
                        slot.oop_role.as_deref().unwrap_or("—")
                    );
                    let stars = slot.stars.clone().unwrap_or_default();
                    list = list.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .child(
                                div()
                                    .w(px(56.))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(pos),
                            )
                            .child(div().w(px(140.)).truncate().text_xs().child(player))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(roles),
                            )
                            .when(!stars.is_empty(), |r| r.child(div().text_xs().child(stars)))
                            .child(
                                Button::new(("tac-role", idx))
                                    .small()
                                    .ghost()
                                    .label("Set Role")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({"slot": slot_num});
                                            this.select_manage_action(
                                                "game_role_set",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                Button::new(("tac-pi", idx))
                                    .small()
                                    .ghost()
                                    .label("Instr.")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({"slot": slot_pi});
                                            this.select_manage_action(
                                                "game_player_instructions_read",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            ),
                    );
                }
                card = card.child(
                    div()
                        .id("board-tactics-slots")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .child(list),
                );
            }

            outer = outer.child(card);
        }

        if has_team_ins {
            let refresh = self.inline_run_btn(
                "board-ti-refresh",
                "Refresh",
                "game_team_instructions_read",
                json!({}),
                cx,
            );
            let mut card = Self::board_card_with_header(
                "board-team-instructions",
                format!(
                    "Team Instructions ({} IP · {} OOP)",
                    team_ins.in_possession.len(),
                    team_ins.out_of_possession.len()
                ),
                Some(refresh),
                cx,
            );
            for (phase_idx, (phase_key, phase_label, tiles)) in [
                ("in_possession", "In Possession", &team_ins.in_possession),
                (
                    "out_of_possession",
                    "Out of Possession",
                    &team_ins.out_of_possession,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if tiles.is_empty() {
                    continue;
                }
                let mut row = h_flex().gap_1p5().flex_wrap().items_center().child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{phase_label}:")),
                );
                for (t_idx, tile) in tiles.iter().take(BOARD_LIST_CAP).enumerate() {
                    let tile_index = tile.index;
                    let val = tile.value.clone();
                    let btn = if tile.editable {
                        Button::new(("ti-tile", phase_idx * 1000 + t_idx))
                            .small()
                            .compact()
                            .outline()
                    } else {
                        Button::new(("ti-tile", phase_idx * 1000 + t_idx))
                            .small()
                            .compact()
                            .ghost()
                    };
                    row = row.child(
                        btn.label(format!("#{} {}", tile.index, tile.value))
                            .disabled(!tile.editable)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({
                                    "phase": phase_key,
                                    "index": tile_index,
                                    "value": val,
                                });
                                this.select_manage_action(
                                    "game_team_instructions_set",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                card = card.child(row);
            }
            outer = outer.child(card);
        }

        if let Some(opp) = opp_ins {
            let refresh = self.inline_run_btn(
                "board-oi-refresh",
                "Refresh",
                "game_opposition_instructions_read",
                json!({}),
                cx,
            );
            let mut card = Self::board_card_with_header(
                "board-opposition-instructions",
                format!("Opposition Instructions ({} players)", opp.players.len()),
                Some(refresh),
                cx,
            );
            if opp.advice.is_some() || opp.advisor.is_some() {
                let header = [opp.advisor.clone(), opp.advice_counter.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                card = card.child(
                    v_flex()
                        .gap_0p5()
                        .p_2()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .when(!header.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(header),
                            )
                        })
                        .when_some(opp.advice.clone(), |col, advice| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(advice),
                            )
                        }),
                );
            }
            if !opp.players.is_empty() {
                let mut rows = v_flex().gap_1();
                for (idx, row) in opp.players.iter().take(BOARD_LIST_CAP).enumerate() {
                    let meta = [row.position.clone(), row.rating.clone()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let mut line = h_flex()
                        .gap_1p5()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(140.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(row.player.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(meta),
                        );
                    for (act_i, (label, instr)) in [
                        ("Press", "trigger_press"),
                        ("Mark", "tight_marking"),
                        ("Tackle", "tackling"),
                        ("Foot", "show_onto_foot"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let p = row.player.clone();
                        line = line.child(
                            Button::new(("oi-set", idx * 10 + act_i))
                                .small()
                                .compact()
                                .ghost()
                                .label(label)
                                .disabled(!row.editable)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": p, "instruction": instr});
                                    this.select_manage_action(
                                        "game_opposition_instructions_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        );
                    }
                    rows = rows.child(line);
                }
                card = card.child(
                    div()
                        .id("board-oi-scroll")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .child(rows),
                );
            }
            outer = outer.child(card);
        }

        if has_set_pieces {
            outer = outer.child(self.render_set_pieces_card(set_pieces, cx));
        }

        if let Some(hub) = data_hub {
            outer = outer.child(self.render_data_hub_card(hub, cx));
        }

        if let Some(report) = opp_report {
            outer = outer.child(self.render_opposition_report_card(report, cx));
        }

        Some(outer.into_any_element())
    }

    fn render_set_pieces_card(
        &self,
        sp: manage_boards::SetPiecesBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header_actions = h_flex()
            .gap_1()
            .flex_wrap()
            .child(self.inline_run_btn(
                "sp-read-routine",
                "Routine",
                "game_set_piece_routine",
                json!({}),
                cx,
            ))
            .child(self.inline_run_btn(
                "sp-read-priorities",
                "Priorities",
                "game_set_piece_priorities",
                json!({}),
                cx,
            ))
            .child(self.inline_run_btn(
                "sp-read-takers",
                "Takers",
                "game_set_piece_takers_manage",
                json!({}),
                cx,
            ))
            .child(self.inline_run_btn(
                "sp-read-penalties",
                "Penalties",
                "game_penalties_manage",
                json!({}),
                cx,
            ))
            .into_any_element();

        let mut card = Self::board_card_with_header(
            "board-set-pieces",
            "Set Pieces",
            Some(header_actions),
            cx,
        );

        if let Some(routine) = sp.routine {
            let meta = [
                routine.set_piece_type.clone(),
                routine.scenario.clone(),
                routine.side.clone().map(|s| format!("Side: {s}")),
                routine
                    .current_routine
                    .clone()
                    .map(|r| format!("Routine #{r}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let mut sec = v_flex().gap_1().child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if meta.is_empty() {
                                String::from("Routine Slots")
                            } else {
                                format!("Routine · {meta}")
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("sp-routine-duplicate")
                                    .small()
                                    .compact()
                                    .outline()
                                    .label("Duplicate")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let args = json!({"action": "duplicate"});
                                        this.select_manage_action(
                                            "game_set_piece_routine",
                                            Some(&args),
                                            false,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("sp-routine-create")
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("+ New Routine")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let args = json!({"action": "create"});
                                        this.select_manage_action(
                                            "game_set_piece_routine",
                                            Some(&args),
                                            false,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            );
            if let Some(note) = &routine.note {
                sec = sec.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(note.clone()),
                );
            }
            if !routine.slots.is_empty() {
                let mut rows = v_flex().gap_1();
                for (idx, slot) in routine.slots.iter().take(BOARD_LIST_CAP).enumerate() {
                    let s_code = slot.slot.clone();
                    let s_instr = slot.instruction.clone();
                    let detail = [
                        slot.area.clone(),
                        slot.category.clone(),
                        Some(slot.instruction.clone()),
                        slot.secondary.clone().map(|s| format!("Fallback: {s}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                    rows = rows.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .child(
                                div()
                                    .w(px(36.))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(slot.slot.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            )
                            .child(
                                Button::new(("sp-slot-edit", idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("Edit")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args =
                                                json!({"slot": s_code, "instruction": s_instr});
                                            this.select_manage_action(
                                                "game_set_piece_routine",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            ),
                    );
                }
                sec = sec.child(
                    div()
                        .id("board-sp-routine-scroll")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .child(rows),
                );
            }
            card = card.child(sec);
        }

        if let Some(prio) = sp.priorities {
            let busy = self.manage.running_action.is_some();
            let mut sec = v_flex().gap_1().child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!(
                                "Priorities · {}",
                                prio.category.as_deref().unwrap_or("Squad Ranking")
                            )),
                    )
                    .child(
                        Button::new("sp-prio-coach")
                            .small()
                            .compact()
                            .outline()
                            .label("Coach Assign")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                let args = json!({"action": "coach_assign"});
                                this.select_manage_action(
                                    "game_set_piece_priorities",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            );
            if !prio.categories.is_empty() {
                let mut cats = h_flex().gap_1().flex_wrap();
                for (c_idx, cat) in prio.categories.iter().enumerate() {
                    let active = prio.category.as_deref() == Some(cat.as_str());
                    let cat_name = cat.clone();
                    let btn = if active {
                        Button::new(("sp-prio-cat", c_idx))
                            .small()
                            .compact()
                            .primary()
                    } else {
                        Button::new(("sp-prio-cat", c_idx))
                            .small()
                            .compact()
                            .outline()
                    };
                    cats = cats.child(btn.label(cat.clone()).disabled(busy).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            let args = json!({"category": cat_name});
                            this.select_manage_action(
                                "game_set_piece_priorities",
                                Some(&args),
                                false,
                                window,
                                cx,
                            );
                            this.run_manage_action("game_set_piece_priorities", args, false, cx);
                        },
                    )));
                }
                sec = sec.child(cats);
            }
            if !prio.ranking.is_empty() {
                let mut rows = v_flex().gap_1();
                for (idx, row) in prio.ranking.iter().take(BOARD_LIST_CAP).enumerate() {
                    let p_up = row.player.clone();
                    let p_down = row.player.clone();
                    let cat_up = prio.category.clone();
                    let cat_down = prio.category.clone();
                    let ratings_str = row
                        .ratings
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let info = [
                        row.status.clone(),
                        (!ratings_str.is_empty()).then_some(ratings_str),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                    rows = rows.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .child(
                                div()
                                    .w(px(28.))
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("#{}", row.rank)),
                            )
                            .child(
                                div()
                                    .w(px(140.))
                                    .truncate()
                                    .text_xs()
                                    .child(row.player.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(info),
                            )
                            .child(
                                Button::new(("sp-prio-up", idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("Up")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let mut map = serde_json::Map::new();
                                            map.insert(String::from("player"), json!(p_up));
                                            map.insert(String::from("action"), json!("move_up"));
                                            if let Some(c) = &cat_up {
                                                map.insert(String::from("category"), json!(c));
                                            }
                                            let args = serde_json::Value::Object(map);
                                            this.select_manage_action(
                                                "game_set_piece_priorities",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                Button::new(("sp-prio-down", idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("Down")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let mut map = serde_json::Map::new();
                                            map.insert(String::from("player"), json!(p_down));
                                            map.insert(String::from("action"), json!("move_down"));
                                            if let Some(c) = &cat_down {
                                                map.insert(String::from("category"), json!(c));
                                            }
                                            let args = serde_json::Value::Object(map);
                                            this.select_manage_action(
                                                "game_set_piece_priorities",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            ),
                    );
                }
                sec = sec.child(
                    div()
                        .id("board-sp-prio-scroll")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .child(rows),
                );
            }
            card = card.child(sec);
        }

        if let Some(takers) = sp.takers {
            let mut sec = v_flex().gap_1().child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!(
                        "Set Piece Takers · {}",
                        takers.set_piece_type.as_deref().unwrap_or("Active Type")
                    )),
            );
            let mut cols = h_flex().gap_3().items_start().flex_wrap();
            for (side_idx, (side_key, side_label, list)) in [
                ("left", "Left Foot", &takers.left_foot),
                ("right", "Right Foot", &takers.right_foot),
            ]
            .into_iter()
            .enumerate()
            {
                let mut col = v_flex().flex_1().min_w(px(200.)).gap_1().child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(side_label),
                );
                for (t_idx, taker) in list.iter().take(BOARD_LIST_CAP).enumerate() {
                    let p_up = taker.player.clone();
                    let p_rm = taker.player.clone();
                    col = col.child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .child(format!("{}. {}", taker.rank, taker.player)),
                            )
                            .child(
                                Button::new(("sp-taker-up", side_idx * 1000 + t_idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("Up")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({
                                                "side": side_key,
                                                "player": p_up,
                                                "action": "move_up",
                                            });
                                            this.select_manage_action(
                                                "game_set_piece_takers_manage",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                Button::new(("sp-taker-rm", side_idx * 1000 + t_idx))
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label("Remove")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({
                                                "side": side_key,
                                                "player": p_rm,
                                                "action": "remove",
                                            });
                                            this.select_manage_action(
                                                "game_set_piece_takers_manage",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            ),
                    );
                }
                cols = cols.child(col);
            }
            sec = sec.child(cols);
            card = card.child(sec);
        }

        if !sp.penalty_takers.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, taker) in sp.penalty_takers.iter().take(BOARD_LIST_CAP).enumerate() {
                let p_up = taker.player.clone();
                let p_rm = taker.player.clone();
                rows = rows.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .child(format!("{}. {}", taker.rank, taker.player)),
                        )
                        .child(
                            Button::new(("sp-pen-up", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Up")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": p_up, "action": "move_up"});
                                    this.select_manage_action(
                                        "game_penalties_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("sp-pen-rm", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Remove")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": p_rm, "action": "remove"});
                                    this.select_manage_action(
                                        "game_penalties_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Penalty Takers ({})", sp.penalty_takers.len())),
                            )
                            .child(
                                Button::new("sp-pen-add")
                                    .small()
                                    .compact()
                                    .outline()
                                    .label("+ Add Taker")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let args = json!({"action": "add"});
                                        this.select_manage_action(
                                            "game_penalties_manage",
                                            Some(&args),
                                            false,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(rows),
            );
        }

        card.into_any_element()
    }

    fn render_radars_strip(
        radars: &[manage_boards::AnalyticsRadarCard],
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut grid = h_flex().gap_2().flex_wrap().items_start();
        for radar in radars {
            let mut item = v_flex()
                .min_w(px(180.))
                .flex_1()
                .gap_1()
                .p_2()
                .rounded_sm()
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(radar.title.clone()),
                        )
                        .when_some(radar.scope.clone(), |r, scope| {
                            r.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(scope),
                            )
                        }),
                )
                .when_some(radar.verdict.clone(), |col, verdict| {
                    col.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().primary)
                            .child(verdict),
                    )
                });
            if !radar.stats.is_empty() {
                let mut stats = h_flex().gap_1p5().flex_wrap();
                for (k, v) in &radar.stats {
                    stats = stats.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().secondary)
                            .text_xs()
                            .child(format!("{k}: {v}")),
                    );
                }
                item = item.child(stats);
            }
            grid = grid.child(item);
        }
        grid.into_any_element()
    }

    fn render_data_hub_card(
        &self,
        hub: manage_boards::DataHubBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.manage.running_action.is_some();
        let refresh = self.inline_run_btn(
            "board-datahub-refresh",
            "Refresh",
            "game_data_hub_read",
            json!({}),
            cx,
        );
        let title = match &hub.tab {
            Some(t) => format!("Data Hub · {t}"),
            None => String::from("Data Hub"),
        };
        let mut card = Self::board_card_with_header("board-data-hub", title, Some(refresh), cx);

        if !hub.tabs.is_empty() {
            let mut row = h_flex().gap_1().flex_wrap();
            for (idx, tab) in hub.tabs.iter().enumerate() {
                let active = hub.tab.as_deref() == Some(tab.as_str());
                let t_name = tab.clone();
                let btn = if active {
                    Button::new(("datahub-tab", idx))
                        .small()
                        .compact()
                        .primary()
                } else {
                    Button::new(("datahub-tab", idx))
                        .small()
                        .compact()
                        .outline()
                };
                row = row.child(btn.label(tab.clone()).disabled(busy).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        let args = json!({"tab": t_name});
                        this.select_manage_action(
                            "game_data_hub_read",
                            Some(&args),
                            false,
                            window,
                            cx,
                        );
                        this.run_manage_action("game_data_hub_read", args, false, cx);
                    },
                )));
            }
            card = card.child(row);
        }

        if let Some(summary) = &hub.summary {
            card = card.child(div().text_xs().child(summary.clone()));
        }

        if !hub.highlights.is_empty() {
            let mut h_rows = v_flex().gap_1();
            for hl in hub.highlights.iter().take(BOARD_LIST_CAP) {
                h_rows = h_rows.child(
                    v_flex()
                        .gap_0p5()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            h_flex()
                                .gap_2()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(hl.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().primary)
                                        .child(hl.verdict.clone()),
                                ),
                        )
                        .when_some(hl.comment.clone(), |col, comment| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(comment),
                            )
                        }),
                );
            }
            card = card.child(
                div()
                    .id("board-datahub-highlights")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .child(h_rows),
            );
        }

        if !hub.radars.is_empty() {
            card = card.child(Self::render_radars_strip(&hub.radars, cx));
        }

        if !hub.texts.is_empty() {
            let mut lines = v_flex().gap_0p5();
            for line in hub.texts.iter().take(BOARD_LIST_CAP) {
                lines = lines.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(line.clone()),
                );
            }
            card = card.child(
                div()
                    .id("board-datahub-texts")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .child(lines),
            );
        }

        card.into_any_element()
    }

    fn render_opposition_report_card(
        &self,
        rep: manage_boards::OppositionReportBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.manage.running_action.is_some();
        let refresh = self.inline_run_btn(
            "board-opprep-refresh",
            "Refresh",
            "game_opposition_report_read",
            json!({}),
            cx,
        );
        let title = match &rep.opponent {
            Some(opp) => format!("Opposition Report · {opp}"),
            None => String::from("Opposition Report"),
        };
        let mut card =
            Self::board_card_with_header("board-opposition-report", title, Some(refresh), cx);

        if !rep.tabs.is_empty() {
            let mut row = h_flex().gap_1().flex_wrap();
            for (idx, tab) in rep.tabs.iter().enumerate() {
                let active = rep.tab.as_deref() == Some(tab.as_str());
                let t_name = tab.clone();
                let btn = if active {
                    Button::new(("opprep-tab", idx)).small().compact().primary()
                } else {
                    Button::new(("opprep-tab", idx)).small().compact().outline()
                };
                row = row.child(btn.label(tab.clone()).disabled(busy).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        let args = json!({"tab": t_name});
                        this.select_manage_action(
                            "game_opposition_report_read",
                            Some(&args),
                            false,
                            window,
                            cx,
                        );
                        this.run_manage_action("game_opposition_report_read", args, false, cx);
                    },
                )));
            }
            card = card.child(row);
        }

        let match_meta = [
            rep.standing.clone(),
            rep.competition.clone(),
            rep.venue.clone(),
            rep.date.clone(),
            rep.time.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        if !match_meta.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(match_meta),
            );
        }

        if rep.manager_name.is_some() || !rep.manager_details.is_empty() {
            let mut mgr = h_flex().gap_1p5().flex_wrap().items_center();
            if let Some(name) = &rep.manager_name {
                mgr = mgr.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("Manager: {name}")),
                );
            }
            for (k, v) in &rep.manager_details {
                mgr = mgr.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .text_xs()
                        .child(format!("{}: {v}", labels::label(k))),
                );
            }
            card = card.child(mgr);
        }

        if let Some(summary) = &rep.summary {
            card = card.child(div().text_xs().child(summary.clone()));
        }

        if !rep.notable_players.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, p) in rep.notable_players.iter().take(BOARD_LIST_CAP).enumerate() {
                let p_name = p.player.clone();
                let stat_info = [
                    p.position.clone(),
                    match (&p.stat, &p.value) {
                        (Some(s), Some(v)) => Some(format!("{s}: {v}")),
                        (Some(s), None) => Some(s.clone()),
                        (None, Some(v)) => Some(v.clone()),
                        (None, None) => None,
                    },
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(140.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(p.player.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(stat_info),
                        )
                        .child(
                            Button::new(("opprep-instr", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Opp. Instr.")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({
                                        "player": p_name,
                                        "instruction": "tight_marking",
                                    });
                                    this.select_manage_action(
                                        "game_opposition_instructions_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("Key Players ({})", rep.notable_players.len())),
                    )
                    .child(
                        div()
                            .id("board-opprep-players")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }

        if !rep.news.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(format!("Team news: {}", rep.news.join(" · "))),
            );
        }

        if !rep.radars.is_empty() {
            card = card.child(Self::render_radars_strip(&rep.radars, cx));
        }

        if !rep.texts.is_empty() {
            let mut lines = v_flex().gap_0p5();
            for line in rep.texts.iter().take(BOARD_LIST_CAP) {
                lines = lines.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(line.clone()),
                );
            }
            card = card.child(
                div()
                    .id("board-opprep-texts")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .child(lines),
            );
        }

        card.into_any_element()
    }

    fn render_match_day_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sheet = self.manage.boards.team_sheet.clone();
        let live = self.manage.boards.match_live.clone();
        let opp_report = self.manage.boards.opposition_report.clone();
        let tactics_slots = self.manage.boards.tactics.clone();

        let has_live_card = live.score.is_some()
            || !live.team_talk_statements.is_empty()
            || !live.shouts.is_empty()
            || !live.press_choices.is_empty();
        if sheet.is_none() && !has_live_card && opp_report.is_none() {
            return None;
        }
        let is_live_match = live.score.is_some()
            || self.manage.live.as_ref().and_then(|s| s.is_live_match) == Some(true);

        let mut outer = v_flex().gap_2();

        if has_live_card {
            let refresh = self.inline_run_btn(
                "board-match-stats-refresh",
                "Refresh Stats",
                "game_match_stats_read",
                json!({}),
                cx,
            );
            let mut card = Self::board_card_with_header(
                "board-match-live",
                "Live Match Controls",
                Some(refresh),
                cx,
            );
            if let Some(score) = &live.score {
                let headline = format!(
                    "{} {} {}  ({})",
                    live.home_team.as_deref().unwrap_or("Home"),
                    score,
                    live.away_team.as_deref().unwrap_or("Away"),
                    live.clock.as_deref().unwrap_or("Live")
                );
                let xg = match (&live.xg_home, &live.xg_away) {
                    (Some(h), Some(a)) => format!("xG {h} – {a}"),
                    _ => String::new(),
                };
                card = card.child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .flex_wrap()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(headline),
                        )
                        .when(!xg.is_empty(), |r| {
                            r.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(xg),
                            )
                        })
                        .when_some(live.mentality.clone(), |r, m| {
                            r.child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(cx.theme().background)
                                    .text_xs()
                                    .child(format!("Mentality: {m}")),
                            )
                        }),
                );
            }
            if let Some(advice) = &live.dugout_advice {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Dugout advice: {advice}")),
                );
            }
            if !live.shouts.is_empty() {
                let mut row = h_flex().gap_1().flex_wrap().items_center().child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Touchline shouts:"),
                );
                for (idx, shout) in live.shouts.iter().enumerate() {
                    let s = shout.clone();
                    row = row.child(
                        Button::new(("live-shout", idx))
                            .small()
                            .outline()
                            .label(s.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"shout": s});
                                this.select_manage_action(
                                    "game_match_shout",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                card = card.child(row);
            }
            if !live.team_talk_statements.is_empty() {
                let mut talk_rows = v_flex().gap_1();
                for st in live.team_talk_statements.iter().take(BOARD_LIST_CAP) {
                    let st_idx = st.index;
                    let label = if st.recommended {
                        format!("★ #{st_idx}: {}", st.text)
                    } else {
                        format!("#{st_idx}: {}", st.text)
                    };
                    talk_rows = talk_rows.child(
                        Button::new(("talk-opt", st_idx))
                            .small()
                            .ghost()
                            .label(label)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"statement": st_idx});
                                this.select_manage_action(
                                    "game_team_talk",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                card = card.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Team talk options:"),
                        )
                        .child(
                            div()
                                .id("board-match-talk-scroll")
                                .max_h(px(220.))
                                .overflow_y_scroll()
                                .child(talk_rows),
                        ),
                );
            }
            if !live.press_choices.is_empty() {
                let mut press_rows = v_flex().gap_1();
                for choice in live.press_choices.iter().take(BOARD_LIST_CAP) {
                    let c_idx = choice.index;
                    press_rows = press_rows.child(
                        Button::new(("press-choice", c_idx))
                            .small()
                            .outline()
                            .label(format!("#{c_idx}: {}", choice.text))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"choices": [c_idx]});
                                this.select_manage_action(
                                    "game_press_conference",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                card = card.child(
                    v_flex()
                        .gap_1()
                        .when_some(live.press_question, |c, q| {
                            c.child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(format!("Press: {q}")),
                            )
                        })
                        .child(
                            div()
                                .id("board-match-press-scroll")
                                .max_h(px(220.))
                                .overflow_y_scroll()
                                .child(press_rows),
                        ),
                );
            }
            outer = outer.child(card);
        }

        let pitch_mode = if is_live_match {
            PitchClickMode::MatchDayLive
        } else {
            PitchClickMode::MatchDayPreMatch
        };
        if let Some(sheet_ref) = &sheet
            && !sheet_ref.pitch.is_empty()
        {
            let lines = manage_boards::pitch_lines(sheet_ref);
            outer = outer.child(self.render_pitch_2d(lines, pitch_mode, cx));
        } else if !tactics_slots.slots.is_empty() {
            let lines = manage_boards::pitch_lines_from_tactics(&tactics_slots);
            outer = outer.child(self.render_pitch_2d(lines, pitch_mode, cx));
        }

        if let Some(sheet) = sheet {
            let header_actions = h_flex()
                .gap_1()
                .child(self.inline_run_btn(
                    "board-sheet-refresh",
                    "Refresh",
                    "game_team_sheet",
                    json!({}),
                    cx,
                ))
                .child(
                    Button::new("board-sheet-quickpick")
                        .small()
                        .compact()
                        .outline()
                        .label("Quick Pick")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.select_manage_action("game_quick_pick", None, false, window, cx);
                        })),
                )
                .into_any_element();
            let mut card = Self::board_card_with_header(
                "board-team-sheet",
                format!(
                    "Team Sheet · {} XI · {} Bench · {} Unselected{}",
                    sheet.pitch.len(),
                    sheet.bench.len(),
                    sheet.left_out.len(),
                    if sheet.complete { "" } else { " (incomplete)" }
                ),
                Some(header_actions),
                cx,
            );
            let mut list = v_flex().gap_1();
            for (idx, row) in sheet.pitch.iter().take(BOARD_LIST_CAP).enumerate() {
                let slot_idx = row.selection_index;
                let slot_label = row.slot.clone().unwrap_or_else(|| format!("#{idx}"));
                let roles = row.roles.join(" / ");
                list = list.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(58.))
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(slot_label),
                        )
                        .child(
                            div()
                                .w(px(150.))
                                .truncate()
                                .text_xs()
                                .child(row.name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(roles),
                        )
                        .when_some(row.flag.clone(), |r, flag| {
                            r.child(div().text_xs().text_color(cx.theme().warning).child(flag))
                        })
                        .when_some(slot_idx, |r, si| {
                            r.child(
                                Button::new(("sheet-clear", idx))
                                    .small()
                                    .ghost()
                                    .label("Clear")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({"slot": si});
                                            this.select_manage_action(
                                                "game_lineup_clear",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                        }),
                );
            }
            for (idx, row) in sheet
                .bench
                .iter()
                .chain(sheet.left_out.iter())
                .take(BOARD_LIST_CAP)
                .enumerate()
            {
                let name = row.name.clone();
                let name_sub = row.name.clone();
                let tag = row.slot.clone().unwrap_or_else(|| String::from("Squad"));
                list = list.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .child(
                            div()
                                .w(px(58.))
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(tag),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .child(row.name.clone()),
                        )
                        .when(is_live_match, |r| {
                            r.child(
                                Button::new(("sheet-sub-in", idx))
                                    .small()
                                    .ghost()
                                    .label("Sub On")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({"in": name_sub});
                                            this.select_manage_action(
                                                "game_match_sub",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                        })
                        .child(
                            Button::new(("sheet-pick", idx))
                                .small()
                                .ghost()
                                .label("Pick…")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": name});
                                    this.select_manage_action(
                                        "game_lineup_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                div()
                    .id("board-sheet-scroll")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(list),
            );
            outer = outer.child(card);
        }

        if let Some(report) = opp_report {
            outer = outer.child(self.render_opposition_report_card(report, cx));
        }

        Some(outer.into_any_element())
    }

    fn render_squad_live_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let sq = self.manage.boards.squad.clone();
        if sq.captain.is_none()
            && sq.planner_positions.is_empty()
            && sq.issues.is_empty()
            && sq.injuries.is_empty()
        {
            return None;
        }
        let header_actions = h_flex()
            .gap_1()
            .child(self.inline_run_btn(
                "board-sq-refresh-dyn",
                "Dynamics",
                "game_squad_dynamics_read",
                json!({}),
                cx,
            ))
            .child(self.inline_run_btn(
                "board-sq-refresh-med",
                "Medical",
                "game_medical_read",
                json!({}),
                cx,
            ))
            .into_any_element();
        let mut card = Self::board_card_with_header(
            "board-squad-live",
            "Live Squad Summary",
            Some(header_actions),
            cx,
        );

        if sq.captain.is_some() || sq.vice_captain.is_some() {
            card = card.child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .text_xs()
                    .child(format!("Captain: {}", sq.captain.as_deref().unwrap_or("—")))
                    .child(format!(
                        "Vice-Captain: {}",
                        sq.vice_captain.as_deref().unwrap_or("—")
                    )),
            );
        }

        if let Some(summary) = &sq.unhappy_summary {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(summary.clone()),
            );
        }

        if !sq.planner_positions.is_empty() {
            let mut seasons = h_flex().gap_1().items_center().flex_wrap().child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Planner season:"),
            );
            for (idx, season) in ["current", "next", "following"].into_iter().enumerate() {
                let active = sq.planner_season.as_deref() == Some(season);
                let btn = if active {
                    Button::new(("planner-season", idx)).small().primary()
                } else {
                    Button::new(("planner-season", idx)).small().outline()
                };
                seasons = seasons.child(btn.label(labels::label(season)).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        let args = json!({"season": season});
                        this.select_manage_action(
                            "game_squad_planner_read",
                            Some(&args),
                            false,
                            window,
                            cx,
                        );
                        this.run_manage_action("game_squad_planner_read", args, false, cx);
                    },
                )));
            }
            card = card.child(seasons);
            if !sq.planner_ranked.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{}: {}",
                            sq.planner_selected_position.as_deref().unwrap_or("Depth"),
                            sq.planner_ranked.join(" · ")
                        )),
                );
            }
        }

        if !sq.issues.is_empty() {
            let mut list = v_flex().gap_1();
            for (idx, (player, reason)) in sq.issues.iter().take(BOARD_LIST_CAP).enumerate() {
                let p = player.clone();
                list = list.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .child(format!("{player} · {reason}")),
                        )
                        .child(
                            Button::new(("dyn-talk", idx))
                                .small()
                                .ghost()
                                .label("Talk")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": p});
                                    this.select_manage_action(
                                        "game_player_talk",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                div()
                    .id("board-sq-issues-scroll")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .child(list),
            );
        }

        if !sq.injuries.is_empty() {
            let mut inj_rows = v_flex().gap_0p5();
            for (p, inj, ret) in sq.injuries.iter().take(BOARD_LIST_CAP) {
                inj_rows = inj_rows.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{p}: {inj} ({ret})")),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("Injuries ({})", sq.injuries.len())),
                    )
                    .child(
                        div()
                            .id("board-sq-injuries-scroll")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .child(inj_rows),
                    ),
            );
        }

        Some(card.into_any_element())
    }

    fn render_recruitment_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rec = self.manage.boards.recruitment.clone();
        let transfers = self.manage.boards.transfers.clone();
        let scouting = self.manage.boards.scouting.clone();

        let has_transfers = transfers.activity.is_some()
            || transfers.clauses.is_some()
            || transfers.history.is_some();
        let has_scouting = scouting.last_section.is_some()
            || !scouting.focuses.is_empty()
            || !scouting.scouts.is_empty()
            || !scouting.range_packages.is_empty()
            || !scouting.priorities.is_empty();

        if rec.players.is_empty()
            && rec.contract.is_none()
            && rec.incoming_offer.is_none()
            && !has_transfers
            && !has_scouting
        {
            return None;
        }
        let mut outer = v_flex().gap_2();

        if let Some(offer) = rec.incoming_offer {
            let mut card = Self::board_card(
                "board-incoming-offer",
                format!(
                    "Incoming {} Offer · {} ({})",
                    labels::label(&offer.kind),
                    offer.player.as_deref().unwrap_or("Player"),
                    offer.club.as_deref().unwrap_or("Club")
                ),
                cx,
            );
            if !offer.advice.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(offer.advice.join(" ")),
                );
            }
            let mut btns = h_flex().gap_1p5().flex_wrap();
            for (idx, (label, action)) in [
                ("Accept", "accept"),
                ("Reject", "reject"),
                ("Counteroffer", "counter"),
                ("Ask Advice", "advice"),
            ]
            .into_iter()
            .enumerate()
            {
                btns = btns.child(
                    Button::new(("trade-act", idx))
                        .small()
                        .outline()
                        .label(label)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let args = json!({"action": action});
                            this.select_manage_action(
                                "game_trade_offer",
                                Some(&args),
                                false,
                                window,
                                cx,
                            );
                        })),
                );
            }
            card = card.child(btns);
            outer = outer.child(card);
        }

        if let Some(contract) = rec.contract {
            let mut card = Self::board_card(
                "board-contract",
                format!(
                    "Contract Negotiation · {}",
                    contract.person.as_deref().unwrap_or("Open Contract")
                ),
                cx,
            );
            if !contract.says.is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(contract.says.join(" ")),
                );
            }
            if !contract.term_rows.is_empty() {
                let mut rows = h_flex().gap_2().flex_wrap();
                for (term, val) in contract.term_rows.iter().take(BOARD_LIST_CAP) {
                    rows = rows.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .text_xs()
                            .child(format!("{term}: {val}")),
                    );
                }
                card = card.child(rows);
            }
            card = card.child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("contract-sign")
                            .small()
                            .primary()
                            .label("Sign / Propose")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                let args = json!({"action": "sign"});
                                this.select_manage_action(
                                    "game_contract_negotiate",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("contract-cancel")
                            .small()
                            .outline()
                            .label("Cancel Negotiation")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                let args = json!({"action": "cancel"});
                                this.select_manage_action(
                                    "game_contract_negotiate",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            );
            outer = outer.child(card);
        }

        if !rec.players.is_empty() {
            let mut list = v_flex().gap_1();
            for (idx, p) in rec.players.iter().take(BOARD_LIST_CAP).enumerate() {
                let n_rep = p.name.clone();
                let n_off = p.name.clone();
                let n_sh = p.name.clone();
                let info = [
                    p.club.clone(),
                    p.position.clone(),
                    p.value.clone(),
                    p.grade.clone(),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                list = list.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(150.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(p.name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(info),
                        )
                        .child(
                            Button::new(("rec-rep", idx))
                                .small()
                                .ghost()
                                .label("Report")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"name": n_rep});
                                    this.select_manage_action(
                                        "game_player_read",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("rec-off", idx))
                                .small()
                                .outline()
                                .label("Offer")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"name": n_off});
                                    this.select_manage_action(
                                        "game_transfer_offer",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("rec-sh", idx))
                                .small()
                                .ghost()
                                .label("Shortlist")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"player": n_sh});
                                    this.select_manage_action(
                                        "game_shortlist_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            let refresh_action = if rec.list_kind == "Live Shortlist" {
                "game_shortlist_read"
            } else {
                "game_recruitment_read"
            };
            let refresh = self.inline_run_btn(
                "board-rec-refresh",
                "Refresh",
                refresh_action,
                json!({}),
                cx,
            );
            outer = outer.child(
                Self::board_card_with_header(
                    "board-recruitment-list",
                    format!("{} ({} players)", rec.list_kind, rec.players.len()),
                    Some(refresh),
                    cx,
                )
                .child(
                    div()
                        .id("board-rec-scroll")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .child(list),
                ),
            );
        }

        if let Some(act) = transfers.activity {
            outer = outer.child(self.render_transfer_activity_card(act, cx));
        }
        if let Some(clauses) = transfers.clauses {
            outer = outer.child(self.render_transfer_clauses_card(clauses, cx));
        }
        if let Some(hist) = transfers.history {
            outer = outer.child(self.render_transfer_history_card(hist, cx));
        }
        if has_scouting {
            outer = outer.child(self.render_scouting_card(scouting, cx));
        }

        Some(outer.into_any_element())
    }

    fn render_transfer_activity_card(
        &self,
        act: manage_boards::TransferActivityBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header_actions = h_flex()
            .gap_1()
            .child(self.inline_run_btn(
                "board-tr-act-refresh",
                "Refresh",
                "game_transfer_activity_read",
                json!({}),
                cx,
            ))
            .child(
                Button::new("board-tr-act-respond")
                    .small()
                    .compact()
                    .outline()
                    .label("Respond")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.select_manage_action("game_trade_offer", None, false, window, cx);
                    })),
            )
            .child(
                Button::new("board-tr-act-negotiate")
                    .small()
                    .compact()
                    .ghost()
                    .label("Negotiate")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.select_manage_action(
                            "game_contract_negotiate",
                            None,
                            false,
                            window,
                            cx,
                        );
                    })),
            )
            .into_any_element();

        let title = match &act.activity_tab {
            Some(t) => format!("Transfer Activity · {t}"),
            None => format!("Transfer Activity ({})", act.entries.len()),
        };
        let mut card = Self::board_card_with_header(
            "board-transfer-activity",
            title,
            Some(header_actions),
            cx,
        );

        let kpis: Vec<(&str, String)> = [
            ("Transfer Budget", act.transfer_budget),
            ("Wage Budget", act.wage_budget),
            ("Spending", act.current_spending),
            ("Transfer Impact", act.potential_transfer_impact),
            ("Wage Impact", act.potential_wage_impact),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|val| (k, val)))
        .collect();
        if !kpis.is_empty() {
            let mut chips = h_flex().gap_2().flex_wrap();
            for (k, v) in kpis {
                chips = chips.child(
                    h_flex()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .text_xs()
                        .child(div().text_color(cx.theme().muted_foreground).child(k))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(v)),
                );
            }
            card = card.child(chips);
        }

        if act.empty && act.offers.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("No active transfer offers right now."),
            );
        }

        if !act.entries.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, entry) in act.entries.iter().take(BOARD_LIST_CAP).enumerate() {
                let selected = act.selected_player.as_deref() == Some(entry.as_str());
                let name_wd = entry.clone();
                let name_neg = entry.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(if selected {
                            cx.theme().list_active
                        } else {
                            cx.theme().background
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .font_weight(if selected {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::MEDIUM
                                })
                                .child(entry.clone()),
                        )
                        .child(
                            Button::new(("tr-act-wd", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Withdraw")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"name": name_wd});
                                    this.select_manage_action(
                                        "game_transfer_offer_withdraw",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("tr-act-off", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Offer")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"name": name_neg});
                                    this.select_manage_action(
                                        "game_transfer_offer",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                div()
                    .id("board-tr-act-entries")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .child(rows),
            );
        }

        if !act.offers.is_empty() {
            let mut rows = v_flex().gap_1();
            for offer in act.offers.iter().take(BOARD_LIST_CAP) {
                let meta = [
                    offer.kind.clone(),
                    offer.amount.clone(),
                    offer.status.clone(),
                    (!offer.terms.is_empty()).then(|| offer.terms.join(", ")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(130.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(offer.club.clone().unwrap_or_else(|| String::from("Club"))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(meta),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!(
                                "Offers for {}",
                                act.selected_player.as_deref().unwrap_or("Selected Player")
                            )),
                    )
                    .child(
                        div()
                            .id("board-tr-act-offers")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }

        card.into_any_element()
    }

    fn render_transfer_clauses_card(
        &self,
        clauses: manage_boards::TransferClausesBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let refresh = self.inline_run_btn(
            "board-tr-clauses-refresh",
            "Refresh",
            "game_transfer_clauses_read",
            json!({}),
            cx,
        );
        let mut card = Self::board_card_with_header(
            "board-transfer-clauses",
            format!("Transfer Clauses ({})", clauses.clauses.len()),
            Some(refresh),
            cx,
        );

        let kpis: Vec<(&str, String)> = [
            ("Balance", clauses.balance),
            ("Available Budget", clauses.available_budget),
            ("Spent", clauses.spent_this_season),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|val| (k, val)))
        .collect();
        if !kpis.is_empty() {
            let mut chips = h_flex().gap_2().flex_wrap();
            for (k, v) in kpis {
                chips = chips.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .text_xs()
                        .child(format!("{k}: {v}")),
                );
            }
            card = card.child(chips);
        }

        if let Some(sel) = clauses.selected {
            let mut detail = v_flex()
                .gap_0p5()
                .p_2()
                .rounded_sm()
                .bg(cx.theme().background)
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!(
                            "Selected: {} ({})",
                            sel.player.as_deref().unwrap_or("Player"),
                            sel.club.as_deref().unwrap_or("Club")
                        )),
                );
            for item in sel.items {
                let text = [item.title, item.amount, item.description]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                detail = detail.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                );
            }
            card = card.child(detail);
        }

        if !clauses.clauses.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, row) in clauses.clauses.iter().take(BOARD_LIST_CAP).enumerate() {
                let p_name = row.player.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(150.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(row.player.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(row.clause.clone().unwrap_or_else(|| String::from("—"))),
                        )
                        .child(
                            Button::new(("tr-clause-act", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Clause")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({
                                        "name": p_name,
                                        "clause": "buy_back",
                                    });
                                    this.select_manage_action(
                                        "game_clause_activate",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                div()
                    .id("board-tr-clauses-scroll")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(rows),
            );
        }

        card.into_any_element()
    }

    fn render_transfer_history_card(
        &self,
        hist: manage_boards::TransferHistoryBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let refresh = self.inline_run_btn(
            "board-tr-hist-refresh",
            "Refresh",
            "game_transfer_history_read",
            json!({}),
            cx,
        );
        let title = format!(
            "Transfer History{} ({} In · {} Out)",
            hist.season
                .as_deref()
                .map(|s| format!(" · {s}"))
                .unwrap_or_default(),
            hist.incoming.len(),
            hist.outgoing.len()
        );
        let mut card =
            Self::board_card_with_header("board-transfer-history", title, Some(refresh), cx);

        let mut cols = h_flex().gap_3().items_start().flex_wrap();
        for (side_id, heading, list) in [
            ("board-tr-hist-in", "Incoming", &hist.incoming),
            ("board-tr-hist-out", "Outgoing", &hist.outgoing),
        ] {
            let mut rows = v_flex().gap_1();
            for row in list.iter().take(BOARD_LIST_CAP) {
                let meta = [row.club.clone(), row.date.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(130.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(row.player.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(meta),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(row.fee.clone().unwrap_or_else(|| String::from("—"))),
                        ),
                );
            }
            cols = cols.child(
                v_flex()
                    .flex_1()
                    .min_w(px(240.))
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("{heading} ({})", list.len())),
                    )
                    .child(
                        div()
                            .id(side_id)
                            .max_h(px(360.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }
        card = card.child(cols);
        card.into_any_element()
    }

    fn render_scouting_card(
        &self,
        sc: manage_boards::ScoutingBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.manage.running_action.is_some();
        let mut section_btns = h_flex().gap_1().flex_wrap();
        for (idx, (sec_key, sec_label)) in [
            ("focuses", "Focuses"),
            ("assignments", "Assignments"),
            ("range", "Range"),
            ("priorities", "Priorities"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = sc.last_section.as_deref() == Some(sec_key);
            let btn = if active {
                Button::new(("sc-sec", idx)).small().compact().primary()
            } else {
                Button::new(("sc-sec", idx)).small().compact().outline()
            };
            section_btns = section_btns.child(btn.label(sec_label).disabled(busy).on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let args = json!({"section": sec_key});
                    this.select_manage_action("game_scouting_read", Some(&args), false, window, cx);
                    this.run_manage_action("game_scouting_read", args, false, cx);
                }),
            ));
        }
        section_btns = section_btns.child(
            Button::new("sc-create-focus")
                .small()
                .compact()
                .outline()
                .label("Create Focus")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let args = json!({"action": "create"});
                    this.select_manage_action(
                        "game_scouting_focus_manage",
                        Some(&args),
                        false,
                        window,
                        cx,
                    );
                })),
        );

        let mut card = Self::board_card_with_header(
            "board-scouting",
            "Scouting Centre",
            Some(section_btns.into_any_element()),
            cx,
        );

        if !sc.focuses.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, f) in sc.focuses.iter().take(BOARD_LIST_CAP).enumerate() {
                let f_idx = f.index;
                let info = f
                    .results
                    .clone()
                    .or_else(|| f.count.map(|c| format!("{c} results")))
                    .unwrap_or_default();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(f.name.clone()),
                        )
                        .when(!info.is_empty(), |r| {
                            r.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(info),
                            )
                        })
                        .child(
                            Button::new(("sc-foc-assign", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Assign Scout")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"action": "assign_scout", "index": f_idx});
                                    this.select_manage_action(
                                        "game_scouting_focus_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("sc-foc-done", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Complete")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"action": "complete", "index": f_idx});
                                    this.select_manage_action(
                                        "game_scouting_focus_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(sc.focuses_header.clone().unwrap_or_else(|| {
                                format!("Recruitment Focuses ({})", sc.focuses.len())
                            })),
                    )
                    .child(
                        div()
                            .id("board-sc-focuses-scroll")
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }

        if !sc.scouts.is_empty() || sc.assignments_summary.is_some() {
            let mut rows = v_flex().gap_1();
            for (idx, scout) in sc.scouts.iter().take(BOARD_LIST_CAP).enumerate() {
                let s_name = scout.name.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(scout.name.clone()),
                        )
                        .when_some(scout.role.clone(), |r, role| {
                            r.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(role),
                            )
                        })
                        .child(
                            Button::new(("sc-asgn-scout", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Assign Scout")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"action": "assign_scout", "scout": s_name});
                                    this.select_manage_action(
                                        "game_scouting_focus_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(sc.assignments_summary.clone().unwrap_or_else(|| {
                                format!("Scout Assignments ({})", sc.scouts.len())
                            })),
                    )
                    .child(
                        div()
                            .id("board-sc-scouts-scroll")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }

        if !sc.range_packages.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, pkg) in sc.range_packages.iter().take(BOARD_LIST_CAP).enumerate() {
                let p_idx = pkg.index;
                let info = [pkg.cost.clone(), pkg.description.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(if pkg.selected {
                            cx.theme().list_active
                        } else {
                            cx.theme().background
                        })
                        .child(
                            div()
                                .w(px(140.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(if pkg.selected {
                                    format!("✓ {}", pkg.name)
                                } else {
                                    pkg.name.clone()
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(info),
                        )
                        .child(
                            Button::new(("sc-range-set", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Set Range")
                                .disabled(pkg.selected)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({"section": "range", "index": p_idx});
                                    this.select_manage_action(
                                        "game_scouting_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(match &sc.range_budget {
                                Some(b) => format!("Scouting Range · Budget remaining: {b}"),
                                None => String::from("Scouting Range"),
                            }),
                    )
                    .child(rows),
            );
        }

        if !sc.priorities.is_empty() || !sc.priorities_empty_lines.is_empty() {
            let mut rows = v_flex().gap_1();
            for (idx, p) in sc.priorities.iter().take(BOARD_LIST_CAP).enumerate() {
                let p_top = p.player.clone();
                let p_cancel = p.player.clone();
                let label = match &p.rank {
                    Some(r) => format!("{r} {}", p.player),
                    None => p.player.clone(),
                };
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .child(label),
                        )
                        .when_some(p.grade.clone(), |r, g| {
                            r.child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().primary)
                                    .child(g),
                            )
                        })
                        .child(
                            Button::new(("sc-prio-top", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Prioritise")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({
                                        "section": "priorities",
                                        "action": "prioritise",
                                        "player": p_top,
                                    });
                                    this.select_manage_action(
                                        "game_scouting_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new(("sc-prio-cancel", idx))
                                .small()
                                .compact()
                                .ghost()
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({
                                        "section": "priorities",
                                        "action": "cancel",
                                        "player": p_cancel,
                                    });
                                    this.select_manage_action(
                                        "game_scouting_manage",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            for line in &sc.priorities_empty_lines {
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(line.clone()),
                );
            }
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!(
                                "Scout Priorities{}",
                                sc.priorities_scout
                                    .as_deref()
                                    .map(|s| format!(" · {s}"))
                                    .unwrap_or_default()
                            )),
                    )
                    .child(
                        div()
                            .id("board-sc-prio-scroll")
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .child(rows),
                    ),
            );
        }

        card.into_any_element()
    }

    fn render_club_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let club = self.manage.boards.club_career.clone();
        let data_hub = self.manage.boards.data_hub.clone();
        if club.standings.is_empty()
            && club.board_grade.is_none()
            && club.board_requests.is_empty()
            && data_hub.is_none()
        {
            return None;
        }
        let mut outer = v_flex().gap_2();

        if club.board_grade.is_some()
            || !club.board_requests.is_empty()
            || !club.objectives.is_empty()
        {
            let refresh = self.inline_run_btn(
                "board-club-vision-refresh",
                "Refresh",
                "game_club_vision_read",
                json!({}),
                cx,
            );
            let mut card = Self::board_card_with_header(
                "board-club-vision",
                "Club Vision & Board",
                Some(refresh),
                cx,
            );
            let chips: Vec<(&str, String)> = [
                ("Board Grade", club.board_grade),
                ("Board Mood", club.board_mood),
                ("Supporters", club.supporters_mood),
            ]
            .into_iter()
            .filter_map(|(k, v)| v.map(|val| (k, val)))
            .collect();
            if !chips.is_empty() {
                let mut row = h_flex().gap_2().flex_wrap();
                for (k, v) in chips {
                    row = row.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .text_xs()
                            .child(format!("{k}: {v}")),
                    );
                }
                card = card.child(row);
            }
            if !club.objectives.is_empty() {
                let mut obj_rows = v_flex().gap_0p5();
                for (text, status) in club.objectives.iter().take(BOARD_LIST_CAP) {
                    obj_rows = obj_rows.child(
                        h_flex()
                            .gap_2()
                            .justify_between()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .text_xs()
                            .child(div().flex_1().min_w(px(0.)).truncate().child(text.clone()))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(status.clone()),
                            ),
                    );
                }
                card = card.child(
                    div()
                        .id("board-club-obj-scroll")
                        .max_h(px(200.))
                        .overflow_y_scroll()
                        .child(obj_rows),
                );
            }
            if !club.board_requests.is_empty() {
                let mut reqs = h_flex().gap_1().flex_wrap().items_center().child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Available board requests:"),
                );
                for (idx, (cat, req)) in club.board_requests.iter().take(BOARD_LIST_CAP).enumerate()
                {
                    let c = cat.clone();
                    let r = req.clone();
                    reqs = reqs.child(
                        Button::new(("board-req-item", idx))
                            .small()
                            .outline()
                            .label(r.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let mut map = serde_json::Map::new();
                                map.insert(String::from("request"), json!(r));
                                if let Some(cat) = &c {
                                    map.insert(String::from("category"), json!(cat));
                                }
                                let args = serde_json::Value::Object(map);
                                this.select_manage_action(
                                    "game_board_request_make",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    );
                }
                card = card.child(reqs);
            }
            outer = outer.child(card);
        }

        if !club.standings.is_empty() {
            let mut tables_box = v_flex().gap_2();
            for table in &club.standings {
                if let Some(group) = &table.group {
                    tables_box = tables_box.child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(group.clone()),
                    );
                }
                let mut rows = v_flex().gap_0p5();
                for row in table.rows.iter().take(BOARD_LIST_CAP) {
                    rows = rows.child(
                        h_flex()
                            .gap_2()
                            .px_2()
                            .py_0p5()
                            .text_xs()
                            .child(div().w(px(28.)).child(row.position.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .child(row.team.clone()),
                            )
                            .child(div().w(px(36.)).text_right().child(row.played.clone()))
                            .child(div().w(px(42.)).text_right().child(row.gd.clone()))
                            .child(
                                div()
                                    .w(px(38.))
                                    .text_right()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(row.points.clone()),
                            ),
                    );
                }
                tables_box = tables_box.child(rows);
            }
            let refresh = self.inline_run_btn(
                "board-standings-refresh",
                "Refresh",
                "game_standings_read",
                json!({}),
                cx,
            );
            outer = outer.child(
                Self::board_card_with_header(
                    "board-standings",
                    format!(
                        "Standings · {}",
                        club.competition.as_deref().unwrap_or("Competition")
                    ),
                    Some(refresh),
                    cx,
                )
                .child(
                    div()
                        .id("board-standings-scroll")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .child(tables_box),
                ),
            );
        }

        if let Some(hub) = data_hub {
            outer = outer.child(self.render_data_hub_card(hub, cx));
        }

        Some(outer.into_any_element())
    }

    fn render_staff_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let items = self.manage.boards.staff_training.responsibilities.clone();
        if items.is_empty() {
            return None;
        }
        let mut rows = v_flex().gap_1();
        for (idx, item) in items.iter().take(BOARD_LIST_CAP).enumerate() {
            let r_toggle = item.responsibility.clone();
            let r_assign = item.responsibility.clone();
            let holder = item
                .person
                .clone()
                .unwrap_or_else(|| String::from("Unassigned"));
            rows = rows.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(cx.theme().background)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_xs()
                            .child(format!(
                                "[{}] {} · {holder}",
                                labels::label(&item.area),
                                item.responsibility
                            )),
                    )
                    .child(
                        Button::new(("resp-toggle", idx))
                            .small()
                            .outline()
                            .label(
                                item.action
                                    .clone()
                                    .unwrap_or_else(|| String::from("Toggle")),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"responsibility": r_toggle});
                                this.select_manage_action(
                                    "game_staff_responsibilities_set",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new(("resp-assign", idx))
                            .small()
                            .ghost()
                            .label("Assign…")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                let args = json!({"responsibility": r_assign});
                                this.select_manage_action(
                                    "game_staff_responsibility_assign",
                                    Some(&args),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            );
        }
        let refresh = self.inline_run_btn(
            "board-resp-refresh",
            "Refresh",
            "game_staff_responsibilities_read",
            json!({}),
            cx,
        );
        Some(
            Self::board_card_with_header(
                "board-responsibilities",
                format!("Staff Responsibilities ({})", items.len()),
                Some(refresh),
                cx,
            )
            .child(
                div()
                    .id("board-resp-scroll")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .child(rows),
            )
            .into_any_element(),
        )
    }

    fn render_training_board(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.manage.boards.staff_training.clone();
        let has_indiv = !st.individual_training.is_empty() || !st.mentoring_lines.is_empty();
        let has_bands = !st.intensity_bands.is_empty();
        if !has_indiv && !has_bands {
            return None;
        }
        let mut outer = v_flex().gap_2();

        if has_bands {
            let refresh = self.inline_run_btn(
                "board-intensity-refresh",
                "Refresh",
                "game_training_intensity_read",
                json!({}),
                cx,
            );
            let mut rows = v_flex().gap_1();
            for (idx, band) in st.intensity_bands.iter().take(BOARD_LIST_CAP).enumerate() {
                let b_idx = band.index;
                let cond = band.condition.clone();
                let inten = band.intensity.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            div()
                                .w(px(28.))
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("#{}", band.index)),
                        )
                        .child(
                            div()
                                .w(px(140.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(band.condition.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(band.intensity.clone()),
                        )
                        .child(
                            Button::new(("train-band-set", idx))
                                .small()
                                .compact()
                                .outline()
                                .label("Set Intensity")
                                .disabled(!band.enabled)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let args = json!({
                                        "index": b_idx,
                                        "condition": cond,
                                        "intensity": inten,
                                    });
                                    this.select_manage_action(
                                        "game_training_intensity_set",
                                        Some(&args),
                                        false,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            outer = outer.child(
                Self::board_card_with_header(
                    "board-training-intensity",
                    format!("Training Intensity Bands ({})", st.intensity_bands.len()),
                    Some(refresh),
                    cx,
                )
                .child(
                    div()
                        .id("board-intensity-scroll")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .child(rows),
                ),
            );
        }

        if has_indiv {
            let refresh = self.inline_run_btn(
                "board-training-refresh",
                "Refresh",
                "game_individual_training_read",
                json!({}),
                cx,
            );
            let mut card = Self::board_card_with_header(
                "board-training",
                "Individual Training & Mentoring",
                Some(refresh),
                cx,
            );
            if !st.individual_training.is_empty() {
                let mut rows = v_flex().gap_1();
                for (idx, row) in st
                    .individual_training
                    .iter()
                    .take(BOARD_LIST_CAP)
                    .enumerate()
                {
                    let pname = row.player.clone();
                    rows = rows.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().background)
                            .child(
                                div()
                                    .w(px(140.))
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(row.player.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} / {} · {} · {}",
                                        row.ip_role, row.oop_role, row.focus, row.intensity
                                    )),
                            )
                            .child(
                                Button::new(("train-edit", idx))
                                    .small()
                                    .ghost()
                                    .label("Edit")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            let args = json!({"player": pname});
                                            this.select_manage_action(
                                                "game_individual_training_set",
                                                Some(&args),
                                                false,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            ),
                    );
                }
                card = card.child(
                    div()
                        .id("board-training-scroll")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .child(rows),
                );
            }
            if !st.mentoring_lines.is_empty() {
                let mut m_lines = v_flex().gap_0p5();
                for line in st.mentoring_lines.iter().take(BOARD_LIST_CAP) {
                    m_lines = m_lines.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(line.clone()),
                    );
                }
                card = card.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Mentoring"),
                        )
                        .child(
                            div()
                                .id("board-mentoring-scroll")
                                .max_h(px(180.))
                                .overflow_y_scroll()
                                .child(m_lines),
                        ),
                );
            }
            outer = outer.child(card);
        }

        Some(outer.into_any_element())
    }
}
