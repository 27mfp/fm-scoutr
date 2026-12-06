//! Renders the global Command Palette (`Ctrl+K`) overlay: live-filtered tabs, Manage actions,
//! loaded players, and loaded clubs/staff.

use super::super::*;

const POPULAR_ACTIONS: &[&str] = &[
    "game_state",
    "game_advance",
    "game_inbox_list",
    "game_tactic_effectiveness_read",
    "game_team_sheet",
    "game_opposition_report_read",
    "game_medical_read",
    "save_finances_read",
];

impl FmScoutr {
    /// Global Command Palette overlay toggled by `Ctrl+K` or the sidebar quick-search button.
    pub(crate) fn render_command_palette(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.palette_input.read(cx).value().trim().to_lowercase();

        // 1. Tabs & Views (+ Settings)
        let mut tab_items: Vec<AnyElement> = Vec::new();
        for (idx, view) in View::ALL.into_iter().enumerate() {
            let label = self.tr(view.label());
            let hint = view.shortcut_hint();
            if query.is_empty()
                || matches_query(view.label(), &query)
                || matches_query(label, &query)
                || matches_query(view.slug(), &query)
                || matches_query(hint, &query)
            {
                tab_items.push(
                    h_flex()
                        .id(("palette-tab", idx))
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|style| style.bg(cx.theme().list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.palette_open = false;
                            this.set_view(view, cx);
                        }))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(hint),
                        )
                        .into_any_element(),
                );
            }
        }
        let settings_label = self.tr("Settings");
        if query.is_empty()
            || matches_query("Settings", &query)
            || matches_query(settings_label, &query)
        {
            tab_items.push(
                h_flex()
                    .id("palette-settings")
                    .w_full()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|style| style.bg(cx.theme().list_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.palette_open = false;
                        this.show_settings = true;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(settings_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Preferences"),
                    )
                    .into_any_element(),
            );
        }

        // 2. Manage Actions (up to 15 matching, or top 8 popular when empty)
        let action_specs: Vec<(&'static str, &'static str, &'static str)> = if query.is_empty() {
            let mut popular: Vec<_> = POPULAR_ACTIONS
                .iter()
                .filter_map(|&name| {
                    self.manage
                        .catalog
                        .iter()
                        .find(|spec| spec.name == name)
                        .map(|spec| (spec.name, spec.title, spec.domain.label()))
                })
                .collect();
            if popular.is_empty() {
                popular = self
                    .manage
                    .catalog
                    .iter()
                    .take(8)
                    .map(|spec| (spec.name, spec.title, spec.domain.label()))
                    .collect();
            }
            popular
        } else {
            self.manage
                .catalog
                .iter()
                .filter(|spec| {
                    matches_query(spec.name, &query)
                        || matches_query(spec.title, &query)
                        || matches_query(&spec.description, &query)
                        || matches_query(spec.domain.label(), &query)
                })
                .take(15)
                .map(|spec| (spec.name, spec.title, spec.domain.label()))
                .collect()
        };

        let mut action_items: Vec<AnyElement> = Vec::with_capacity(action_specs.len());
        for (idx, (name, title, domain_label)) in action_specs.into_iter().enumerate() {
            action_items.push(
                h_flex()
                    .id(("palette-action", idx))
                    .w_full()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|style| style.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.palette_open = false;
                        this.show_settings = false;
                        this.set_view(View::Manage, cx);
                        this.select_manage_action(name, None, true, window, cx);
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(name),
                            ),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().group_box)
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .flex_shrink_0()
                            .child(domain_label),
                    )
                    .into_any_element(),
            );
        }

        // 3. Loaded Players (up to 8 matching)
        let mut player_items: Vec<AnyElement> = Vec::new();
        if !self.players.is_empty() {
            let matching_players: Vec<(usize, PlayerRow)> = self
                .players
                .iter()
                .enumerate()
                .filter(|(_, pv)| {
                    query.is_empty()
                        || matches_query(&pv.row.name, &query)
                        || pv
                            .row
                            .club
                            .as_deref()
                            .is_some_and(|club| matches_query(club, &query))
                })
                .take(8)
                .map(|(ordinal, pv)| (ordinal, pv.row.clone()))
                .collect();

            for (idx, (ordinal, row)) in matching_players.into_iter().enumerate() {
                let subtitle = match (row.club.as_deref(), row.position()) {
                    (Some(club), pos) if !pos.is_empty() => format!("{club} · {pos}"),
                    (Some(club), _) => club.to_owned(),
                    (None, pos) if !pos.is_empty() => format!("Free agent · {pos}"),
                    (None, _) => String::from("Free agent"),
                };
                let ca_label = format!("CA {}", row.current_ability);
                let name = row.name.clone();
                player_items.push(
                    h_flex()
                        .id(("palette-player", idx))
                        .w_full()
                        .gap_2()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|style| style.bg(cx.theme().list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.palette_open = false;
                            this.show_settings = false;
                            this.set_view(View::Players, cx);
                            this.open_player_profile(ordinal, row.clone(), cx);
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .truncate()
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(subtitle),
                                ),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(cx.theme().group_box)
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .flex_shrink_0()
                                .child(ca_label),
                        )
                        .into_any_element(),
                );
            }
        }

        // 4. Loaded Clubs and Staff (up to 5 matching per catalog view)
        let mut catalog_sections: Vec<(&'static str, Vec<AnyElement>)> = Vec::new();
        for catalog_view in [CatalogView::Clubs, CatalogView::Staff] {
            let slot = self.catalog(catalog_view);
            if slot.rows.is_empty() {
                continue;
            }
            let matching_rows: Vec<CatalogRow> = slot
                .rows
                .iter()
                .filter(|row| {
                    query.is_empty()
                        || row
                            .cells
                            .iter()
                            .flatten()
                            .any(|cell| matches_query(cell, &query))
                })
                .take(5)
                .cloned()
                .collect();

            if !matching_rows.is_empty() {
                let id_prefix = match catalog_view {
                    CatalogView::Clubs => "palette-club",
                    CatalogView::Staff => "palette-staff",
                };
                let mut items = Vec::with_capacity(matching_rows.len());
                for (idx, row) in matching_rows.into_iter().enumerate() {
                    let primary = row
                        .cells
                        .first()
                        .and_then(|c| c.clone())
                        .unwrap_or_else(|| format!("#{}", row.uid));
                    let secondary = row.cells.get(1).and_then(|c| c.clone()).unwrap_or_default();
                    items.push(
                        h_flex()
                            .id((id_prefix, idx))
                            .w_full()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded_md()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|style| style.bg(cx.theme().list_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.palette_open = false;
                                this.show_settings = false;
                                this.set_view(View::Catalog(catalog_view), cx);
                                match catalog_view {
                                    CatalogView::Clubs => {
                                        this.open_club_profile(row.clone(), cx);
                                    }
                                    CatalogView::Staff => {
                                        this.open_staff_profile(row.clone(), cx);
                                    }
                                }
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(primary),
                            )
                            .when(!secondary.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .flex_shrink_0()
                                        .child(secondary),
                                )
                            })
                            .into_any_element(),
                    );
                }
                let heading = match catalog_view {
                    CatalogView::Clubs => self.tr("Clubs"),
                    CatalogView::Staff => self.tr("Staff"),
                };
                catalog_sections.push((heading, items));
            }
        }

        let has_any = !tab_items.is_empty()
            || !action_items.is_empty()
            || !player_items.is_empty()
            || !catalog_sections.is_empty();

        let mut results = v_flex()
            .id("command-palette-results")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap_3()
            .p_3();

        if !has_any {
            results = results.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr("No matching commands")),
            );
        } else {
            if !tab_items.is_empty() {
                results = results.child(palette_section(self.tr("Jump to tab"), tab_items, cx));
            }
            if !action_items.is_empty() {
                results = results.child(palette_section(self.tr("Actions"), action_items, cx));
            }
            if !player_items.is_empty() {
                results = results.child(palette_section(self.tr("Players"), player_items, cx));
            }
            for (heading, items) in catalog_sections {
                results = results.child(palette_section(heading, items, cx));
            }
        }

        let panel = v_flex()
            .debug_selector(|| String::from("command-palette-panel"))
            .relative()
            .occlude()
            .w(px(640.))
            .max_w(relative(0.92))
            .max_h(relative(0.8))
            .rounded_lg()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .px_3()
                    .pt_3()
                    .pb_2()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr("Command Palette").to_uppercase()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Esc"),
                            )
                            .child(
                                Button::new("palette-close")
                                    .small()
                                    .compact()
                                    .ghost()
                                    .label(self.tr("Close"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.palette_open = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(gpui_component::input::Input::new(&self.palette_input)),
            )
            .child(results);

        div()
            .debug_selector(|| String::from("command-palette-overlay"))
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(64.))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(cx.theme().overlay)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.palette_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .child(panel)
            .into_any_element()
    }
}

fn palette_section(title: &str, items: Vec<AnyElement>, cx: &Context<FmScoutr>) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .px_2()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(title.to_uppercase()),
        )
        .children(items)
        .into_any_element()
}

/// Fast case-insensitive substring check without allocating for ASCII strings.
fn matches_query(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h
            .windows(n.len())
            .any(|window| window.eq_ignore_ascii_case(n));
    }
    haystack.to_lowercase().contains(needle_lower)
}
