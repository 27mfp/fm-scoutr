//! The selected player's lightweight, dismissible profile drawer. The table stays mounted
//! underneath, so closing the drawer preserves horizontal/vertical scroll and manual widths.
use super::super::*;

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
        let full_width = main_width - 470. < 240.;
        let profile_width = if full_width {
            main_width.max(210.)
        } else {
            470.
        };

        let portrait = crate::graphics::picture(
            player
                .unique_id
                .and_then(|uid| self.graphics.face(i64::from(uid))),
            &player.name,
            66.,
            cx.theme().muted,
            cx.theme().muted_foreground,
        );
        let mut info = v_flex()
            .gap_1()
            .min_w(px(0.))
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .truncate()
                    .child(player.name.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Player ID · {}", player.uid)),
            );
        if let Some(club) = &player.club {
            let filter_club = club.clone();
            info = info.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(crate::graphics::crest(
                        player.club_uid.and_then(|uid| self.graphics.club(uid)),
                        club,
                        22.,
                        cx.theme().muted,
                        cx.theme().muted_foreground,
                    ))
                    // The club name is a link to the Players table filtered to that club.
                    .child(
                        div()
                            .id("player-profile-club")
                            .debug_selector(|| String::from("player-profile-club"))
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
        }
        let mut stats = h_flex().gap_2().flex_wrap();
        for (label, value) in [
            (
                "Age",
                player
                    .age
                    .map_or_else(|| "—".to_string(), |age| age.to_string()),
            ),
            ("CA", player.current_ability.to_string()),
            (
                "PA",
                player
                    .potential_ability
                    .map_or_else(|| "—".to_string(), |pa| pa.to_string()),
            ),
            (
                "Position",
                if player.positions.is_empty() {
                    "—".into()
                } else {
                    player.positions.join(", ")
                },
            ),
        ] {
            stats = stats.child(
                v_flex()
                    .min_w(px(68.))
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(value),
                    ),
            );
        }

        let details: AnyElement = if self
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid == profile.row.uid as u32)
        {
            self.render_player_edit(cx)
        } else {
            match &profile.detail {
                PlayerProfileLoad::Loading => v_flex()
                    .flex_1()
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
                    .flex_1()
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
                PlayerProfileLoad::Ready(json) => {
                    self.render_profile_sections(json, profile_width, cx)
                }
            }
        };

        let compare_ready = match &profile.detail {
            PlayerProfileLoad::Ready(json) => Some(json.clone()),
            _ => None,
        };
        let compare_row = profile.row.clone();
        let compare_uid = compare_row.uid;
        let candidate = self.compare_candidate.clone();
        let compare_action = compare_ready.map(|json| {
            let selected = candidate
                .as_ref()
                .is_some_and(|candidate| candidate.uid == compare_row.uid);
            let label = if selected {
                String::from("Selected · Compare")
            } else if let Some(candidate) = &candidate {
                format!("Compare with {}", candidate.name)
            } else {
                String::from("Compare")
            };
            div()
                .debug_selector(|| String::from("player-compare-select"))
                .child(
                    Button::new("select-player-for-compare")
                        .small()
                        .outline()
                        .icon(Glyph::Compare)
                        .label(label)
                        .tooltip("Select this player for a side-by-side comparison")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.select_for_comparison(compare_row.clone(), json.clone(), cx);
                        })),
                )
                .into_any_element()
        });
        let compare_note: AnyElement = match (&candidate, &self.compare_error) {
            (_, Some(error)) => div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element(),
            (Some(candidate), None)
                if !candidate.name.is_empty() && candidate.uid != compare_uid =>
            {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} is selected for comparison; open another player to compare.",
                        candidate.name
                    ))
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };

        let editing = self
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid == profile.row.uid as u32);
        let edit_ready = matches!(&profile.detail, PlayerProfileLoad::Ready(_));
        let edit_uid = profile.row.uid as u32;
        // A refusal known before the click disables the button and is said beside it, rather
        // than a click that seems to do nothing.
        let edit_refusal = (!editing).then(|| self.player_edit_refusal()).flatten();
        let edit_action: AnyElement = if edit_ready || editing {
            div()
                .debug_selector(|| String::from("player-edit-toggle"))
                .child(
                    Button::new("toggle-player-edit")
                        .small()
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
        } else {
            div().into_any_element()
        };
        let edit_note: AnyElement = match (&self.edit_error, &self.player_edit) {
            (None, _) if edit_ready && edit_refusal.is_some() => div()
                .debug_selector(|| String::from("player-edit-refusal"))
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(edit_refusal.unwrap_or_default())
                .into_any_element(),
            (Some(error), _) => div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element(),
            (None, Some(edit)) if edit.uid == profile.row.uid as u32 => div()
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
            _ => div().into_any_element(),
        };

        let star_uid = profile.row.uid;
        let starred = self.is_shortlisted(star_uid);
        let star_action = div()
            .debug_selector(|| String::from("player-shortlist-toggle"))
            .child({
                let button = Button::new("toggle-player-shortlist")
                    .small()
                    .label(if starred {
                        "★ Shortlisted"
                    } else {
                        "☆ Shortlist"
                    })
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

        let panel = v_flex()
            .debug_selector(|| String::from("player-profile-popup"))
            .occlude()
            .w(px(profile_width))
            .when(full_width, |panel| panel.flex_1())
            .h_full()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("PLAYER PROFILE"),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("player-profile-close"))
                            .child(
                                Button::new("close-player-profile")
                                    .ghost()
                                    .small()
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
                    ),
            )
            .child(h_flex().gap_3().items_center().child(portrait).child(info))
            .child(stats)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(star_action)
                    .children(compare_action)
                    .child(edit_action),
            )
            .child(compare_note)
            .child(edit_note)
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(details)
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
}
