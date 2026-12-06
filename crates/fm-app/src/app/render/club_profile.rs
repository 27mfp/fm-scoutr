//! The club drawer: a read-only tabbed panel over the Clubs table with the club's crest,
//! financial KPIs, facilities & stadium, staff roster, sponsorships and affiliates.
//! The table stays mounted underneath, so closing keeps its scroll.
use super::super::*;
use super::player_profile_sections::readable;
use crate::club_profile::{ClubStaffItem, Detail, Field, Group};

const CLUB_TABS: [&str; 5] = [
    "Overview",
    "Finances",
    "Facilities & Stadium",
    "Staff",
    "Affiliates & Sponsors",
];

impl FmScoutr {
    pub(crate) fn render_club_profile(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(profile) = self.club_profile.clone() else {
            return div().into_any_element();
        };
        let main_width = f32::from(window.viewport_size().width)
            - sidebar_width(window, self.sidebar_collapsed)
            - 36.;
        let target_width = 540.;
        let full_width = main_width - target_width < 240.;
        let width = if full_width {
            main_width.max(210.)
        } else {
            target_width
        };

        let active_tab = self.club_profile_tab.min(CLUB_TABS.len() - 1);
        let summary = profile.summary.as_ref();
        let display_name = summary
            .map(|s| s.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&profile.name);

        // --- Fixed Compact Top Bar ---
        let top_bar = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(120.))
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .debug_selector(|| String::from("club-profile-close"))
                            .flex_shrink_0()
                            .child(
                                Button::new("close-club-profile")
                                    .ghost()
                                    .small()
                                    .compact()
                                    .icon(Glyph::ArrowLeft)
                                    .label("Back")
                                    .tooltip("Return to the club table")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.close_club_profile(cx);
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
                            .child(display_name.to_owned()),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| String::from("club-profile-squad"))
                    .flex_shrink_0()
                    .child(
                        Button::new("club-profile-squad")
                            .outline()
                            .small()
                            .compact()
                            .icon(Glyph::Squad)
                            .label("View squad")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(profile) = this.club_profile.take()
                                    && let Ok(uid) = u32::try_from(profile.uid)
                                {
                                    this.show_club_squad(uid, profile.name, cx);
                                }
                            })),
                    ),
            );

        // --- Fixed 5-Tab Navigation Bar ---
        let mut tab_bar = h_flex()
            .gap_1()
            .items_center()
            .flex_wrap()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for (idx, title) in CLUB_TABS.into_iter().enumerate() {
            let label = if idx == 3 && !profile.staff_roster.is_empty() {
                format!("{title} ({})", profile.staff_roster.len())
            } else {
                title.to_owned()
            };
            let button = Button::new(("club-profile-tab-btn", idx))
                .small()
                .compact()
                .label(label);
            let button = if active_tab == idx {
                button.primary()
            } else {
                button.ghost()
            };
            tab_bar = tab_bar.child(
                div()
                    .debug_selector(move || format!("club-profile-tab-{idx}"))
                    .child(
                        button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.club_profile_tab = idx;
                            cx.notify();
                        })),
                    ),
            );
        }

        // --- Visual Hero Header (inside scroll so nothing is ever starved) ---
        let crest = crate::graphics::crest(
            self.graphics.club(profile.uid),
            display_name,
            64.,
            cx.theme().muted,
            cx.theme().muted_foreground,
        );
        let mut hero_info = v_flex().flex_1().min_w(px(0.)).gap_1().child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .truncate()
                .child(display_name.to_owned()),
        );
        if let Some(short) = summary.and_then(|s| s.short_name.as_deref())
            && !short.eq_ignore_ascii_case(display_name)
        {
            hero_info = hero_info.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(short.to_owned()),
            );
        }
        let mut badges = h_flex().gap_1p5().items_center().flex_wrap();
        if let Some(nation) = summary.and_then(|s| s.nation.as_deref()) {
            badges = badges.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(cx.theme().secondary)
                    .text_xs()
                    .child(
                        Icon::new(Glyph::Globe)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(nation.to_owned()),
            );
        }
        if let Some(gender) = summary.and_then(|s| s.gender.as_deref()) {
            badges = badges.child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(cx.theme().secondary)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(gender.to_owned()),
            );
        }
        if let Some(rep) = summary.and_then(|s| s.reputation) {
            badges = badges.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(cx.theme().warning.opacity(0.16))
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(readable(cx.theme().warning, cx))
                    .child(
                        Icon::new(Glyph::Trophy)
                            .with_size(gpui_component::Size::Small)
                            .text_color(readable(cx.theme().warning, cx)),
                    )
                    .child(crate::preferences::group_thousands(rep)),
            );
        }
        badges = badges.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("ID · {}", profile.uid)),
        );
        hero_info = hero_info.child(badges);

        let hero_header = h_flex()
            .gap_3()
            .items_center()
            .child(crest)
            .child(hero_info);

        // --- Compact 4-Tile KPI Strip ---
        let kpi_strip = summary.map(|s| {
            let balance_val = s
                .latest_balance
                .clone()
                .unwrap_or_else(|| String::from("—"));
            let balance_color = if balance_val.starts_with('-') {
                Some(readable(cx.theme().danger, cx))
            } else if balance_val != "—" {
                Some(readable(cx.theme().success, cx))
            } else {
                None
            };
            let transfer_val = s
                .transfer_budget
                .clone()
                .unwrap_or_else(|| String::from("—"));
            let wage_val = s.wage_budget.clone().unwrap_or_else(|| String::from("—"));
            let stadium_val = s.stadium_name.clone().unwrap_or_else(|| String::from("—"));
            let stadium_sub = s.stadium_capacity.as_ref().map(|cap| format!("{cap} cap."));

            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(club_kpi_tile(
                            Glyph::Money,
                            "Balance",
                            balance_val,
                            None,
                            balance_color,
                            cx,
                        ))
                        .child(club_kpi_tile(
                            Glyph::Money,
                            "Transfer budget",
                            transfer_val,
                            None,
                            None,
                            cx,
                        )),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(club_kpi_tile(
                            Glyph::Clock,
                            "Wage budget",
                            wage_val,
                            None,
                            None,
                            cx,
                        ))
                        .child(club_kpi_tile(
                            Glyph::Building,
                            "Stadium",
                            stadium_val,
                            stadium_sub,
                            None,
                            cx,
                        )),
                )
                .into_any_element()
        });

        // --- Club Note Card (rendered on Overview, default tab 0) ---
        let note_card = self.render_club_note_card(profile.uid, cx);

        // --- Active Tab Body ---
        let tab_body: AnyElement = match &profile.detail {
            Detail::Loading => v_flex()
                .gap_3()
                .when(active_tab == 0, |col| col.child(note_card))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Reading this club's fields…"),
                )
                .into_any_element(),
            Detail::Failed(error) => v_flex()
                .gap_3()
                .when(active_tab == 0, |col| col.child(note_card))
                .child(
                    div()
                        .debug_selector(|| String::from("club-profile-error"))
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(format!("Could not read the profile: {error}")),
                )
                .into_any_element(),
            Detail::Ready(groups) => match active_tab {
                0 => self.render_club_overview(groups, &profile.staff_roster, note_card, cx),
                1 => render_club_finances(groups, cx),
                2 => render_club_facilities_and_stadium(groups, cx),
                3 => self.render_club_staff_roster(groups, &profile.staff_roster, cx),
                _ => render_club_affiliates_and_sponsors(groups, cx),
            },
        };

        let panel = v_flex()
            .debug_selector(|| String::from("club-profile-popup"))
            .occlude()
            .w(px(width))
            .when(full_width, |panel| panel.flex_1())
            .h_full()
            .gap_2()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(top_bar)
            .child(tab_bar)
            .child(
                div()
                    .id(("club-profile-scroll", active_tab))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .pr_1()
                    .child(
                        v_flex()
                            .gap_3()
                            .pb_3()
                            .child(hero_header)
                            .children(kpi_strip)
                            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
                            .child(tab_body),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("From the selected imported snapshot"),
            );

        div()
            .debug_selector(|| String::from("club-profile-backdrop"))
            .absolute()
            .inset_0()
            .flex()
            .justify_end()
            // The backdrop is the panel's sibling, not its ancestor, so the panel's buttons still
            // receive their mouse-down.
            .child(
                div()
                    .occlude()
                    .flex_1()
                    .h_full()
                    .bg(cx.theme().overlay)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.close_club_profile(cx)),
                    ),
            )
            .child(panel)
            .into_any_element()
    }

    fn render_club_note_card(&self, club_uid: i64, cx: &mut Context<Self>) -> AnyElement {
        let saved_note = self
            .selected_entry()
            .and_then(|entry| self.notes.get(&entry.name, NoteKind::Club, club_uid))
            .map(str::to_owned);
        let editing_note = self.note_target == Some((NoteKind::Club, club_uid));
        let mut note_card = v_flex()
            .debug_selector(|| String::from("club-note-section"))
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
                        .child("Club Note"),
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
                                .debug_selector(|| String::from("club-note-save"))
                                .child(
                                    Button::new("save-club-note")
                                        .small()
                                        .primary()
                                        .label("Save note")
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.save_entity_note(NoteKind::Club, club_uid, cx);
                                            },
                                        )),
                                ),
                        )
                        .child(
                            Button::new("done-club-note")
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
                                    .child("Club Note:"),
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
                            .debug_selector(|| String::from("club-note-edit"))
                            .child(
                                Button::new("edit-club-note")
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
                                                NoteKind::Club,
                                                club_uid,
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
        note_card.into_any_element()
    }

    fn render_club_overview(
        &self,
        groups: &[Group],
        staff_roster: &[ClubStaffItem],
        note_card: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut col = v_flex()
            .debug_selector(|| String::from("club-profile-fields"))
            .gap_3()
            .child(note_card);

        if let Some(club_group) = find_group(groups, "Club") {
            col = col.child(club_field_card("Club details", &club_group.fields, 0, cx));
        }

        // Quick summary jump cards to the other sub-tabs
        let finance_count = group_record_count(find_group(groups, "Finances"));
        let stadium_count = group_record_count(find_group(groups, "Stadiums"));
        let sponsor_count = group_record_count(find_group(groups, "Sponsorships"));
        let affiliate_count = group_record_count(find_group(groups, "Affiliates"));

        let mut quick = v_flex()
            .gap_1p5()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Quick summary"),
            );
        for (target_tab, icon, label, value) in [
            (
                1usize,
                Glyph::Money,
                "Monthly finances",
                match finance_count {
                    0 => String::from("No records"),
                    1 => String::from("1 monthly snapshot"),
                    n => format!("{n} monthly snapshots"),
                },
            ),
            (
                2usize,
                Glyph::Building,
                "Facilities & stadium",
                match stadium_count {
                    0 => String::from("Facilities"),
                    1 => String::from("1 stadium · facilities"),
                    n => format!("{n} stadiums · facilities"),
                },
            ),
            (
                3usize,
                Glyph::Players,
                "Club staff",
                match staff_roster.len() {
                    0 => String::from("No staff listed"),
                    1 => String::from("1 staff member"),
                    n => format!("{n} staff members"),
                },
            ),
            (
                4usize,
                Glyph::Award,
                "Affiliates & sponsors",
                format!("{sponsor_count} sponsors · {affiliate_count} affiliate groups"),
            ),
        ] {
            quick = quick.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                Icon::new(icon)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .text_right()
                                    .child(value),
                            ),
                    )
                    .child(
                        Button::new(("club-quick-jump", target_tab))
                            .small()
                            .compact()
                            .ghost()
                            .icon(Glyph::ChevronRight)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.club_profile_tab = target_tab;
                                cx.notify();
                            })),
                    ),
            );
        }
        col = col.child(quick);

        // Render any extra unexpected groups so archived fields are never hidden.
        const STANDARD: &[&str] = &[
            "club",
            "finances",
            "facilities",
            "stadiums",
            "staff",
            "sponsorships",
            "affiliates",
        ];
        for (ix, group) in groups.iter().enumerate() {
            if !STANDARD.iter().any(|s| group.title.eq_ignore_ascii_case(s)) {
                col = col.child(club_field_card(&group.title, &group.fields, 100 + ix, cx));
            }
        }
        col.into_any_element()
    }

    fn render_club_staff_roster(
        &self,
        groups: &[Group],
        staff_roster: &[ClubStaffItem],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if staff_roster.is_empty() {
            let empty_msg = find_group(groups, "Staff")
                .and_then(|g| empty_group_message(&g.fields))
                .unwrap_or("No staff recorded for this club in this snapshot.");
            return club_empty_card(empty_msg, cx);
        }

        let mut list = v_flex().gap_2().child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("Staff roster · {}", staff_roster.len())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Archived club personnel"),
                ),
        );

        for (idx, member) in staff_roster.iter().enumerate() {
            let portrait = crate::graphics::picture(
                member.unique_id.and_then(|id| self.graphics.face(id)),
                &member.name,
                36.,
                cx.theme().muted,
                cx.theme().muted_foreground,
            );
            let ca_pa = match (member.ca, member.pa) {
                (Some(ca), Some(pa)) => Some(format!("CA {ca} · PA {pa}")),
                (Some(ca), None) => Some(format!("CA {ca}")),
                (None, Some(pa)) => Some(format!("PA {pa}")),
                (None, None) => None,
            };
            let ca_color = member.ca.and_then(|ca| {
                if ca >= 150 {
                    Some(readable(cx.theme().warning, cx))
                } else if ca >= 125 {
                    Some(readable(cx.theme().success, cx))
                } else if ca >= 100 {
                    Some(readable(cx.theme().primary, cx))
                } else {
                    None
                }
            });

            let mut meta = h_flex()
                .gap_2()
                .items_center()
                .flex_wrap()
                .text_xs()
                .text_color(cx.theme().muted_foreground);
            if let Some(age) = member.age {
                meta = meta.child(format!("Age {age}"));
            }
            if let Some(wage) = &member.wage {
                meta = meta.child(wage.clone());
            }
            if let Some(end) = &member.contract_end {
                meta = meta.child(format!("Until {end}"));
            }

            list = list.child(
                h_flex()
                    .id(("club-staff-row", idx))
                    .gap_2()
                    .items_center()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().group_box)
                    .child(portrait)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_0p5()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(member.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(cx.theme().secondary)
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(member.job.clone()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .justify_between()
                                    .child(div().flex_1().min_w(px(0.)).child(meta))
                                    .when_some(ca_pa, |row, badge| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(cx.theme().secondary)
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .when_some(ca_color, |d, c| d.text_color(c))
                                                .child(badge),
                                        )
                                    }),
                            ),
                    ),
            );
        }

        list.into_any_element()
    }
}

fn render_club_finances(groups: &[Group], cx: &App) -> AnyElement {
    let Some(group) = find_group(groups, "Finances") else {
        return club_empty_card("Finances were not imported in this snapshot.", cx);
    };
    if let Some(msg) = empty_group_message(&group.fields) {
        return club_empty_card(msg, cx);
    }

    let mut records = split_indexed_records(&group.fields);
    // Show the newest monthly snapshot first.
    records.reverse();

    let mut col = v_flex().gap_3().child(
        h_flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Monthly finances · {}", records.len())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Newest first · formatted in display currency"),
            ),
    );

    for (rec_ix, fields) in records.into_iter().enumerate() {
        let month_title = fields
            .iter()
            .find(|f| f.label.eq_ignore_ascii_case("Month"))
            .map(|f| f.value.clone())
            .unwrap_or_else(|| format!("Period {}", rec_ix + 1));

        let mut card = v_flex()
            .gap_1p5()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Icon::new(Glyph::Money)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(month_title),
                    ),
            );

        for (field_ix, field) in fields.iter().enumerate() {
            if field.label.eq_ignore_ascii_case("Month") {
                continue;
            }
            let lower = field.label.to_ascii_lowercase();
            let value_color = if field.value.starts_with('-') {
                Some(readable(cx.theme().danger, cx))
            } else if (lower.contains("net") || lower == "balance") && field.value != "—" {
                Some(readable(cx.theme().success, cx))
            } else {
                None
            };
            card = card.child(club_kv_row(
                ("club-fin-field", rec_ix * 100 + field_ix),
                &field.label,
                &field.value,
                field.note,
                value_color,
                cx,
            ));
        }
        col = col.child(card);
    }

    col.into_any_element()
}

fn render_club_facilities_and_stadium(groups: &[Group], cx: &App) -> AnyElement {
    let mut col = v_flex().gap_3();

    // --- Facilities section ---
    if let Some(fac_group) = find_group(groups, "Facilities") {
        if let Some(msg) = empty_group_message(&fac_group.fields) {
            col = col.child(club_empty_card(&format!("Facilities: {msg}"), cx));
        } else {
            let records = split_indexed_records(&fac_group.fields);
            for (rec_ix, fields) in records.into_iter().enumerate() {
                let title = if rec_ix == 0 {
                    String::from("Club facilities")
                } else {
                    format!("Facilities · {}", rec_ix + 1)
                };
                let mut card = v_flex()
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
                                Icon::new(Glyph::SlidersHorizontal)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(readable(cx.theme().primary, cx)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            ),
                    );
                for (field_ix, field) in fields.iter().enumerate() {
                    if let Some(fraction) = facility_rating_fraction(&field.label, &field.value) {
                        let bar_color = if fraction >= 0.85 {
                            readable(cx.theme().warning, cx)
                        } else if fraction >= 0.65 {
                            readable(cx.theme().success, cx)
                        } else if fraction >= 0.45 {
                            readable(cx.theme().primary, cx)
                        } else {
                            cx.theme().muted_foreground
                        };
                        card = card.child(
                            v_flex()
                                .gap_1()
                                .py_0p5()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(field.label.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(bar_color)
                                                .child(field.value.clone()),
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
                                                .w(relative(fraction.clamp(0.0, 1.0)))
                                                .bg(bar_color),
                                        ),
                                ),
                        );
                    } else {
                        card = card.child(club_kv_row(
                            ("club-fac-field", rec_ix * 100 + field_ix),
                            &field.label,
                            &field.value,
                            field.note,
                            None,
                            cx,
                        ));
                    }
                }
                col = col.child(card);
            }
        }
    } else {
        col = col.child(club_empty_card(
            "Facilities were not imported in this snapshot.",
            cx,
        ));
    }

    // --- Stadium section (handles owned, rented, and shared grounds) ---
    if let Some(stad_group) = find_group(groups, "Stadiums") {
        if let Some(msg) = empty_group_message(&stad_group.fields) {
            col = col.child(club_empty_card(&format!("Stadium: {msg}"), cx));
        } else {
            let records = split_indexed_records(&stad_group.fields);
            for (rec_ix, fields) in records.into_iter().enumerate() {
                let stadium_name = fields
                    .iter()
                    .find(|f| f.label.eq_ignore_ascii_case("Name"))
                    .map(|f| f.value.clone())
                    .filter(|v| v != "—")
                    .unwrap_or_else(|| format!("Stadium {}", rec_ix + 1));

                let mut card = v_flex()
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
                                Icon::new(Glyph::Building)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(readable(cx.theme().primary, cx)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(stadium_name),
                            ),
                    );

                for (field_ix, field) in fields.iter().enumerate() {
                    if field.label.eq_ignore_ascii_case("Name") {
                        continue;
                    }
                    card = card.child(club_kv_row(
                        ("club-stad-field", rec_ix * 100 + field_ix),
                        &field.label,
                        &field.value,
                        field.note,
                        None,
                        cx,
                    ));
                }
                col = col.child(card);
            }
        }
    } else {
        col = col.child(club_empty_card(
            "Stadium details were not imported in this snapshot.",
            cx,
        ));
    }

    col.into_any_element()
}

fn render_club_affiliates_and_sponsors(groups: &[Group], cx: &App) -> AnyElement {
    let mut col = v_flex().gap_3();

    // --- Sponsorships ---
    col = col.child(
        div()
            .text_sm()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Sponsorships"),
    );
    if let Some(spon_group) = find_group(groups, "Sponsorships") {
        if let Some(msg) = empty_group_message(&spon_group.fields) {
            col = col.child(club_empty_card(msg, cx));
        } else {
            let records = split_indexed_records(&spon_group.fields);
            for (rec_ix, fields) in records.into_iter().enumerate() {
                let kind = fields
                    .iter()
                    .find(|f| f.label.eq_ignore_ascii_case("Kind"))
                    .map(|f| f.value.clone())
                    .filter(|v| v != "—")
                    .unwrap_or_else(|| format!("Sponsorship {}", rec_ix + 1));
                let annual = fields
                    .iter()
                    .find(|f| f.label.eq_ignore_ascii_case("Annual Value"))
                    .map(|f| f.value.clone());

                let mut card = v_flex()
                    .gap_1p5()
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
                                    .flex_1()
                                    .min_w(px(0.))
                                    .child(
                                        Icon::new(Glyph::Money)
                                            .with_size(gpui_component::Size::Small)
                                            .text_color(readable(cx.theme().success, cx)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(kind),
                                    ),
                            )
                            .when_some(annual, |row, val| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(cx.theme().success.opacity(0.14))
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(readable(cx.theme().success, cx))
                                        .child(format!("{val}/yr")),
                                )
                            }),
                    );

                for (field_ix, field) in fields.iter().enumerate() {
                    if field.label.eq_ignore_ascii_case("Kind")
                        || field.label.eq_ignore_ascii_case("Annual Value")
                    {
                        continue;
                    }
                    card = card.child(club_kv_row(
                        ("club-spon-field", rec_ix * 100 + field_ix),
                        &field.label,
                        &field.value,
                        field.note,
                        None,
                        cx,
                    ));
                }
                col = col.child(card);
            }
        }
    } else {
        col = col.child(club_empty_card(
            "Sponsorships were not imported in this snapshot.",
            cx,
        ));
    }

    // --- Affiliates ---
    col = col.child(
        div()
            .text_sm()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Affiliates"),
    );
    if let Some(aff_group) = find_group(groups, "Affiliates") {
        if let Some(msg) = empty_group_message(&aff_group.fields) {
            col = col.child(club_empty_card(msg, cx));
        } else {
            let records = split_indexed_records(&aff_group.fields);
            for (rec_ix, fields) in records.into_iter().enumerate() {
                let mut card = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("AFFILIATE GROUP {}", rec_ix + 1)),
                    );

                if let Some(names_field) = fields
                    .iter()
                    .find(|f| f.label.eq_ignore_ascii_case("Club Names"))
                {
                    let clubs: Vec<&str> = names_field
                        .value
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null") && *s != "—")
                        .collect();
                    if !clubs.is_empty() {
                        let mut pills = h_flex().gap_1p5().flex_wrap();
                        for name in clubs {
                            pills = pills.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(cx.theme().group_box)
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(name.to_owned()),
                            );
                        }
                        card = card.child(pills);
                    }
                }

                for (field_ix, field) in fields.iter().enumerate() {
                    if field.label.eq_ignore_ascii_case("Club Names")
                        || field.label.eq_ignore_ascii_case("Club Uids")
                        || field.label.eq_ignore_ascii_case("Club UIDs")
                        || field.label.eq_ignore_ascii_case("Group Index")
                    {
                        continue;
                    }
                    let cleaned = sanitize_null_text(&field.value);
                    card = card.child(club_kv_row(
                        ("club-aff-field", rec_ix * 100 + field_ix),
                        &field.label,
                        &cleaned,
                        field.note,
                        None,
                        cx,
                    ));
                }
                col = col.child(card);
            }
        }
    } else {
        col = col.child(club_empty_card(
            "Affiliates were not imported in this snapshot.",
            cx,
        ));
    }

    col.into_any_element()
}

fn club_kpi_tile(
    icon: Glyph,
    label: &str,
    value: String,
    subtitle: Option<String>,
    accent: Option<gpui::Hsla>,
    cx: &App,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w(px(0.))
        .gap_0p5()
        .p_2()
        .rounded_md()
        .bg(cx.theme().group_box)
        .border_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .child(
                    Icon::new(icon)
                        .with_size(gpui_component::Size::Small)
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(label.to_owned()),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .truncate()
                .when_some(accent, |d, c| d.text_color(c))
                .child(value),
        )
        .when_some(subtitle, |tile, sub| {
            tile.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(sub),
            )
        })
        .into_any_element()
}

fn club_field_card(title: &str, fields: &[Field], group_ix: usize, cx: &App) -> AnyElement {
    let mut card = v_flex()
        .gap_1p5()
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
    for (field_ix, field) in fields.iter().enumerate() {
        card = card.child(club_kv_row(
            ("club-field", group_ix * 1000 + field_ix),
            &field.label,
            &field.value,
            field.note,
            None,
            cx,
        ));
    }
    card.into_any_element()
}

fn club_kv_row(
    id: (&'static str, usize),
    label: &str,
    value: &str,
    note: Option<&'static str>,
    value_color: Option<gpui::Hsla>,
    cx: &App,
) -> AnyElement {
    let mut val_div = div()
        .id(id)
        .flex_1()
        .min_w(px(0.))
        .text_right()
        .text_sm()
        .when_some(value_color, |d, c| {
            d.font_weight(gpui::FontWeight::SEMIBOLD).text_color(c)
        })
        .child(value.to_owned());
    if let Some(note) = note {
        val_div = val_div.tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(note).build(window, cx)
        });
    }
    h_flex()
        .gap_2()
        .items_start()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .w(px(148.))
                .flex_shrink_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_owned()),
        )
        .child(val_div)
        .into_any_element()
}

fn club_empty_card(message: &str, cx: &App) -> AnyElement {
    div()
        .p_4()
        .rounded_md()
        .bg(cx.theme().group_box)
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(message.to_owned())
        .into_any_element()
}

fn find_group<'a>(groups: &'a [Group], title: &str) -> Option<&'a Group> {
    groups.iter().find(|g| g.title.eq_ignore_ascii_case(title))
}

fn empty_group_message(fields: &[Field]) -> Option<&str> {
    if fields.is_empty() {
        return Some("None recorded");
    }
    if fields.len() == 1 && fields[0].label == "Records" {
        return Some(fields[0].value.as_str());
    }
    None
}

fn group_record_count(group: Option<&Group>) -> usize {
    let Some(group) = group else {
        return 0;
    };
    if empty_group_message(&group.fields).is_some() {
        return 0;
    }
    split_indexed_records(&group.fields).len()
}

/// Splits flattened `"{N} · {Label}"` fields back into per-entry field vectors.
fn split_indexed_records(fields: &[Field]) -> Vec<Vec<Field>> {
    let mut records: Vec<(Option<usize>, Vec<Field>)> = Vec::new();
    for field in fields {
        let (index, stripped_label) = match field.label.split_once(" · ") {
            Some((head, rest)) if head.chars().all(|c| c.is_ascii_digit()) && !head.is_empty() => {
                (head.parse::<usize>().ok(), rest.to_owned())
            }
            _ => (None, field.label.clone()),
        };
        let cleaned = Field {
            label: stripped_label,
            value: field.value.clone(),
            note: field.note,
        };
        if let Some((_, bucket)) = records.iter_mut().find(|(key, _)| *key == index) {
            bucket.push(cleaned);
        } else {
            records.push((index, vec![cleaned]));
        }
    }
    records.into_iter().map(|(_, fields)| fields).collect()
}

fn sanitize_null_text(raw: &str) -> String {
    let parts: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .collect();
    if parts.is_empty() {
        String::from("—")
    } else {
        parts.join(", ")
    }
}

/// Map a numeric `0..=20` facility rating or FM qualitative tier name to `0.0..=1.0`.
fn facility_rating_fraction(label: &str, value: &str) -> Option<f32> {
    let lower_label = label.to_ascii_lowercase();
    let is_facility_metric = lower_label.contains("facilit")
        || lower_label.contains("training")
        || lower_label.contains("youth")
        || lower_label.contains("academy")
        || lower_label.contains("recruitment")
        || lower_label.contains("coaching")
        || lower_label.contains("corporate")
        || lower_label.contains("data");
    if !is_facility_metric {
        return None;
    }
    let trimmed = value.trim();
    if let Ok(num) = trimmed.parse::<u64>()
        && num <= 20
    {
        return Some((num as f32) / 20.0);
    }
    let tier = match trimmed.to_ascii_lowercase().as_str() {
        "state of the art" | "exceptional" => 20,
        "superb" => 18,
        "excellent" => 16,
        "great" => 15,
        "good" => 13,
        "above average" => 12,
        "average" => 10,
        "adequate" => 9,
        "fairly basic" => 7,
        "below average" => 6,
        "basic" => 5,
        "limited" => 4,
        "poor" => 3,
        "basic / poor" | "minimal" => 2,
        _ => return None,
    };
    Some((tier as f32) / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_indexed_club_records_and_maps_facility_ratings() {
        let fields = vec![
            Field {
                label: "1 · Name".into(),
                value: "Estádio A".into(),
                note: None,
            },
            Field {
                label: "1 · Capacity".into(),
                value: "50,000".into(),
                note: None,
            },
            Field {
                label: "2 · Name".into(),
                value: "Estádio B".into(),
                note: None,
            },
        ];
        let records = split_indexed_records(&fields);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0][0].label, "Name");
        assert_eq!(records[0][1].label, "Capacity");
        assert_eq!(records[1][0].value, "Estádio B");

        assert_eq!(
            facility_rating_fraction("Training Facilities", "18"),
            Some(0.9)
        );
        assert_eq!(
            facility_rating_fraction("Corporate Facilities", "Fairly Basic"),
            Some(0.35)
        );
        assert_eq!(facility_rating_fraction("Club UID", "12"), None);
        assert_eq!(
            sanitize_null_text("Benfica, null, Estoril"),
            "Benfica, Estoril"
        );
    }
}
