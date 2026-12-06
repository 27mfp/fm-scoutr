//! Renders the Fixtures & Calendar tab: filterable fixture list for the managed club and a
//! per-player match depth panel when a played fixture is selected.

use super::super::*;
use crate::fixtures_view::{FixtureFilter, FixtureRow, MatchPlayerStat};
use crate::manage_view::ManageTab;
use serde_json::json;

impl FmScoutr {
    /// Fixtures & Calendar view showing all upcoming and played fixtures for the managed club.
    pub(crate) fn render_fixtures(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let club_name = self.fixtures.club_name.clone();
        let upcoming_count = self.fixtures.upcoming.len();
        let played_count = self.fixtures.played.len();
        let active_filter = self.fixtures.filter;
        let reading = self.fixtures.is_reading();
        let error = self.fixtures.error.clone();

        let mut filter_chips = h_flex().gap_1p5().items_center().flex_wrap();
        for (idx, filter) in FixtureFilter::ALL.into_iter().enumerate() {
            let count = match filter {
                FixtureFilter::All => upcoming_count + played_count,
                FixtureFilter::Upcoming => upcoming_count,
                FixtureFilter::Played => played_count,
            };
            let selected = active_filter == filter;
            let button = if selected {
                Button::new(("fixtures-filter", idx)).small().primary()
            } else {
                Button::new(("fixtures-filter", idx)).small().outline()
            };
            filter_chips = filter_chips.child(
                div()
                    .debug_selector(move || {
                        format!("fixtures-filter-{}", filter.label().to_ascii_lowercase())
                    })
                    .child(
                        button
                            .label(format!("{} ({count})", filter.label()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.fixtures.set_filter(filter);
                                cx.notify();
                            })),
                    ),
            );
        }

        let header = h_flex()
            .w_full()
            .gap_3()
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                v_flex()
                    .gap_0p5()
                    .min_w(px(0.))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(Glyph::CalendarClock)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(self.tr("Fixtures")),
                            )
                            .when_some(club_name, |row, club| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(club),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{upcoming_count} upcoming · {played_count} played · Click any played match for player stats"
                            )),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(filter_chips)
                    .child(
                        Button::new("fixtures-refresh")
                            .small()
                            .outline()
                            .icon(Glyph::Refresh)
                            .label(self.tr("Refresh data"))
                            .disabled(reading)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.fixtures.clear();
                                this.start_fixtures(cx);
                            })),
                    ),
            );

        let body: AnyElement = if reading {
            div()
                .p_4()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading fixtures from the save file…")
                .into_any_element()
        } else if let Some(err) = error {
            v_flex()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(cx.theme().group_box)
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(format!("Fixtures read stopped: {err}")),
                )
                .child(
                    Button::new("fixtures-retry")
                        .small()
                        .outline()
                        .icon(Glyph::Refresh)
                        .label(self.tr("Refresh data"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.fixtures.clear();
                            this.start_fixtures(cx);
                        })),
                )
                .into_any_element()
        } else {
            let visible: Vec<FixtureRow> = self
                .fixtures
                .visible_fixtures()
                .into_iter()
                .cloned()
                .collect();
            if visible.is_empty() {
                let message = if upcoming_count + played_count == 0 {
                    "No fixtures found for the managed club in this save."
                } else {
                    "No fixtures match this filter."
                };
                div()
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            } else {
                let selected_idx = self.fixtures.selected_fixture;
                let selected_played = self
                    .fixtures
                    .selected_row()
                    .filter(|row| row.played)
                    .cloned();

                let mut list = v_flex()
                    .id("fixtures-list")
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .overflow_y_scroll()
                    .gap_1p5()
                    .pr_1();
                for (idx, row) in visible.iter().enumerate() {
                    let is_selected = selected_idx == Some(idx);
                    list = list.child(self.render_fixture_row(idx, row, is_selected, cx));
                }

                if let Some(selected) = selected_played {
                    let wide = f32::from(window.viewport_size().width)
                        - sidebar_width(window, self.sidebar_collapsed)
                        >= 860.;
                    let depth_panel = self.render_fixture_match_depth(&selected, wide, cx);
                    if wide {
                        h_flex()
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .gap_3()
                            .items_start()
                            .child(list)
                            .child(depth_panel)
                            .into_any_element()
                    } else {
                        v_flex()
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .gap_3()
                            .child(list)
                            .child(depth_panel)
                            .into_any_element()
                    }
                } else {
                    list.into_any_element()
                }
            }
        };

        v_flex()
            .id("fixtures-pane")
            .debug_selector(|| String::from("fixtures-pane"))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .gap_3()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn render_fixture_row(
        &self,
        idx: usize,
        row: &FixtureRow,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = self.display_preferences.game_date_text(&row.date);
        let venue_code = fixture_venue_code(&row.venue);
        let venue_bg = fixture_venue_bg(&row.venue, cx);

        let right_side: AnyElement = if row.played {
            let tag = row.result_tag.unwrap_or("—");
            let score = row.score.as_deref().unwrap_or("—");
            let (tag_bg, tag_fg) = fixture_result_colors(tag, cx);
            h_flex()
                .gap_2()
                .items_center()
                .flex_shrink_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(score.to_owned()),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(tag_bg)
                        .text_xs()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(tag_fg)
                        .child(tag),
                )
                .into_any_element()
        } else {
            h_flex()
                .gap_1()
                .items_center()
                .flex_shrink_0()
                .child(
                    Button::new(("fixture-match-day", idx))
                        .small()
                        .compact()
                        .outline()
                        .label(self.tr("Match Day"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.set_view(View::Manage, cx);
                            this.select_manage_tab(ManageTab::MatchDay, window, cx);
                        })),
                )
                .child(
                    Button::new(("fixture-opp-report", idx))
                        .small()
                        .compact()
                        .ghost()
                        .label("Opposition Report")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.set_view(View::Manage, cx);
                            this.select_manage_action(
                                "game_opposition_report_read",
                                None,
                                true,
                                window,
                                cx,
                            );
                            this.run_manage_action(
                                "game_opposition_report_read",
                                json!({}),
                                false,
                                cx,
                            );
                        })),
                )
                .into_any_element()
        };

        let mut line = h_flex()
            .id(("fixture-row", idx))
            .debug_selector(move || format!("fixture-row-{idx}"))
            .w_full()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .items_center()
            .justify_between()
            .bg(if selected {
                cx.theme().list_active
            } else {
                cx.theme().group_box
            })
            .border_1()
            .border_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(date),
                    )
                    .child(
                        div()
                            .w(px(26.))
                            .flex_shrink_0()
                            .py_0p5()
                            .rounded_sm()
                            .bg(venue_bg)
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(venue_code),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(row.opponent.clone()),
                            )
                            .child(
                                h_flex().gap_1().items_center().min_w(px(0.)).child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(cx.theme().secondary)
                                        .min_w(px(0.))
                                        .child(
                                            Icon::new(Glyph::Trophy)
                                                .with_size(gpui_component::Size::Small)
                                                .text_color(cx.theme().muted_foreground),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(row.competition.clone()),
                                        ),
                                ),
                            ),
                    ),
            )
            .child(right_side);

        if row.played {
            line = line
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select_fixture_row(idx, cx);
                }));
        }

        line.into_any_element()
    }

    fn render_fixture_match_depth(
        &self,
        selected: &FixtureRow,
        side_by_side: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = self.display_preferences.game_date_text(&selected.date);
        let score = selected.score.as_deref().unwrap_or("—");
        let tag = selected.result_tag.unwrap_or("—");
        let (tag_bg, tag_fg) = fixture_result_colors(tag, cx);
        let stats = &self.fixtures.match_stats;

        let top_rating: Option<f64> = stats
            .iter()
            .filter_map(|s| s.rating)
            .filter(|r| *r > 0.0)
            .fold(None, |acc, r| Some(acc.map_or(r, |best| best.max(r))));

        let header = h_flex()
            .w_full()
            .gap_2()
            .items_start()
            .justify_between()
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
                                Icon::new(Glyph::Activity)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().muted_foreground)
                                    .child("MATCH PLAYER STATS"),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(format!("vs {}", selected.opponent)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(score.to_owned()),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(tag_bg)
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(tag_fg)
                                    .child(tag),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{date} · {}", selected.venue)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(cx.theme().secondary)
                                    .child(
                                        Icon::new(Glyph::Trophy)
                                            .with_size(gpui_component::Size::Small)
                                            .text_color(cx.theme().muted_foreground),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(selected.competition.clone()),
                                    ),
                            ),
                    ),
            )
            .child(
                Button::new("fixture-depth-close")
                    .small()
                    .ghost()
                    .label(self.tr("Close"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.fixtures.selected_fixture = None;
                        this.fixtures.match_stats.clear();
                        cx.notify();
                    })),
            );

        let table_body: AnyElement = if stats.is_empty() {
            div()
                .py_3()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("No per-player match stats available for this fixture.")
                .into_any_element()
        } else {
            let mut rows = v_flex()
                .id("fixture-match-depth-rows")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .gap_1();

            rows = rows.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(div().flex_1().min_w(px(0.)).child("Player"))
                    .child(div().w(px(40.)).flex_shrink_0().child("Pos"))
                    .child(div().w(px(34.)).flex_shrink_0().text_right().child("Min"))
                    .child(div().w(px(24.)).flex_shrink_0().text_right().child("G"))
                    .child(div().w(px(24.)).flex_shrink_0().text_right().child("A"))
                    .child(div().w(px(38.)).flex_shrink_0().text_right().child("Rat"))
                    .child(div().w(px(56.)).flex_shrink_0().text_right().child("Sub")),
            );

            for stat in stats {
                let is_top_rated = top_rating
                    .is_some_and(|best| stat.rating.is_some_and(|r| (r - best).abs() < 1e-4));
                rows = rows.child(render_match_stat_row(stat, is_top_rated, cx));
            }
            rows.into_any_element()
        };

        let mut panel = v_flex()
            .debug_selector(|| String::from("fixture-match-depth"))
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(header)
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(table_body);

        if side_by_side {
            panel = panel.w(px(460.)).flex_shrink_0().min_h(px(0.));
        } else {
            panel = panel.w_full().max_h(px(320.));
        }

        panel.into_any_element()
    }
}

fn render_match_stat_row(
    stat: &MatchPlayerStat,
    is_top_rated: bool,
    cx: &Context<FmScoutr>,
) -> AnyElement {
    let min_text = stat
        .minutes
        .map_or_else(|| String::from("—"), |m| format!("{m}'"));
    let rating_text = stat
        .rating
        .map_or_else(|| String::from("—"), |r| format!("{r:.1}"));
    let rating_color = match stat.rating {
        Some(r) if r >= 7.5 => cx.theme().success,
        Some(r) if r < 6.3 => cx.theme().danger,
        _ => cx.theme().foreground,
    };
    let sub_text = if !stat.started {
        match stat.entered {
            Some(m) => format!("On {m}'"),
            None => String::from("Sub"),
        }
    } else if let Some(off) = stat.left {
        format!("Off {off}'")
    } else {
        String::from("XI")
    };

    h_flex()
        .w_full()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_sm()
        .bg(cx.theme().background)
        .when(is_top_rated, |row| {
            row.border_1().border_color(cx.theme().warning.opacity(0.6))
        })
        .items_center()
        .text_xs()
        .child(
            h_flex()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .items_center()
                .when(is_top_rated, |cell| {
                    cell.child(
                        Icon::new(Glyph::Award)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().warning_active),
                    )
                })
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .font_weight(if is_top_rated {
                            gpui::FontWeight::SEMIBOLD
                        } else if stat.started {
                            gpui::FontWeight::MEDIUM
                        } else {
                            gpui::FontWeight::NORMAL
                        })
                        .truncate()
                        .child(stat.player.clone()),
                ),
        )
        .child(
            div()
                .w(px(40.))
                .flex_shrink_0()
                .text_color(cx.theme().muted_foreground)
                .truncate()
                .child(stat.position.clone()),
        )
        .child(
            div()
                .w(px(34.))
                .flex_shrink_0()
                .text_right()
                .child(min_text),
        )
        .child(
            div()
                .w(px(24.))
                .flex_shrink_0()
                .text_right()
                .font_weight(if stat.goals > 0 {
                    gpui::FontWeight::BOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .child(if stat.goals > 0 {
                    stat.goals.to_string()
                } else {
                    String::from("·")
                }),
        )
        .child(
            div()
                .w(px(24.))
                .flex_shrink_0()
                .text_right()
                .font_weight(if stat.assists > 0 {
                    gpui::FontWeight::BOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .child(if stat.assists > 0 {
                    stat.assists.to_string()
                } else {
                    String::from("·")
                }),
        )
        .child(
            div()
                .w(px(38.))
                .flex_shrink_0()
                .text_right()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rating_color)
                .child(rating_text),
        )
        .child(
            div()
                .w(px(56.))
                .flex_shrink_0()
                .text_right()
                .text_color(cx.theme().muted_foreground)
                .child(sub_text),
        )
        .into_any_element()
}

fn fixture_venue_code(venue: &str) -> &'static str {
    if venue.eq_ignore_ascii_case("Home") {
        "H"
    } else if venue.eq_ignore_ascii_case("Away") {
        "A"
    } else {
        "N"
    }
}

fn fixture_venue_bg(venue: &str, cx: &Context<FmScoutr>) -> gpui::Hsla {
    if venue.eq_ignore_ascii_case("Home") {
        cx.theme().primary.opacity(0.18)
    } else if venue.eq_ignore_ascii_case("Away") {
        cx.theme().warning.opacity(0.18)
    } else {
        cx.theme().muted
    }
}

fn fixture_result_colors(tag: &str, cx: &Context<FmScoutr>) -> (gpui::Hsla, gpui::Hsla) {
    match tag {
        "W" => (cx.theme().success.opacity(0.2), cx.theme().success),
        "L" => (cx.theme().danger.opacity(0.2), cx.theme().danger),
        "D" => (cx.theme().warning.opacity(0.2), cx.theme().warning_active),
        _ => (cx.theme().muted, cx.theme().muted_foreground),
    }
}
