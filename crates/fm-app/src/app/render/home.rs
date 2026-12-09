//! Renders the Manager Home Dashboard: live game status, blocker alert banner, next match,
//! recent results strip, squad health, finances snapshot and quick navigation grid.

use super::super::*;
use crate::dashboard_view::DashboardData;
use crate::fixtures_view::FixtureRow;
use crate::manage_view::ManageTab;
use serde_json::json;

impl FmScoutr {
    /// Manager Home Dashboard: works both standalone (for live bridge control and onboarding)
    /// and with a selected save's aggregated club telemetry.
    pub(crate) fn render_home(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut pane = v_flex()
            .id("home-pane")
            .debug_selector(|| String::from("home-pane"))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .gap_3()
            .pb_4();

        pane = pane.child(self.render_home_live_bar(cx));

        if let Some(offer) = self.render_incoming_offer(cx) {
            pane = pane.child(offer);
        }
        if let Some(banner) = self.render_home_blocker_banner(cx) {
            pane = pane.child(banner);
        }

        if self.selected_entry().is_none() {
            pane = pane.child(self.render_home_onboarding(cx));
            pane = pane.child(self.render_home_quick_nav(cx));
            return pane.into_any_element();
        }

        if self.dashboard.is_reading() {
            pane = pane.child(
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr("Loading club dashboard…")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr(
                                "Reading squad, fixtures, finances and injuries from the selected save.",
                            )),
                    ),
            );
            pane = pane.child(self.render_home_quick_nav(cx));
            return pane.into_any_element();
        }

        if let Some(error) = self.dashboard.error().map(str::to_owned) {
            let not_imported = self.selected_snapshot_id().is_none();
            let err_msg = match self.display_preferences.language {
                Language::English => format!("Dashboard read stopped: {error}"),
                Language::Portuguese => format!("Leitura do painel interrompida: {error}"),
            };
            pane = pane.child(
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().danger)
                            .child(err_msg),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new("home-retry-dashboard")
                                    .small()
                                    .outline()
                                    .icon(Glyph::Refresh)
                                    .label(self.tr("Reload"))
                                    .tooltip(self.tr("Read this dashboard from the save again"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.dashboard.reset();
                                        this.start_dashboard(cx);
                                    })),
                            )
                            .when(not_imported, |row| {
                                row.child(
                                    Button::new("home-error-import")
                                        .small()
                                        .primary()
                                        .icon(Glyph::Download)
                                        .label(self.tr("Import save"))
                                        .disabled(self.import_running())
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.start_import(cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("home-error-manage")
                                    .small()
                                    .ghost()
                                    .icon(Glyph::Shield)
                                    .label(self.tr("Manage Game"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.open_manage_view(cx);
                                    })),
                            ),
                    ),
            );
            pane = pane.child(self.render_home_quick_nav(cx));
            return pane.into_any_element();
        }

        let Some(data) = self.dashboard.data().cloned() else {
            pane = pane.child(self.render_home_onboarding(cx));
            pane = pane.child(self.render_home_quick_nav(cx));
            return pane.into_any_element();
        };

        pane = pane
            .child(self.render_home_club_header(&data, cx))
            .children(self.render_home_signals(&data, cx))
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_start()
                    .flex_wrap()
                    .child(self.render_home_next_match(&data, cx))
                    .child(self.render_home_finances(&data, cx)),
            )
            .child(self.render_home_recent_results(&data, cx))
            .child(self.render_home_squad_health(&data, cx))
            .child(self.render_home_quick_nav(cx));

        pane.into_any_element()
    }

    /// Top live bridge connection bar with quick Check State and Manage triggers.
    fn render_home_live_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (status_text, connected) = self
            .manage
            .connection_summary_in(self.display_preferences.language);
        let probing = self.manage.probing_live;
        let busy = self.manage.running_action.is_some();
        let dot_color = if connected {
            cx.theme().success
        } else {
            cx.theme().muted_foreground
        };

        h_flex()
            .debug_selector(|| String::from("home-live-bar"))
            .w_full()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w(px(0.))
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(dot_color))
                    .child(
                        Icon::new(Glyph::Clock)
                            .with_size(gpui_component::Size::Small)
                            .text_color(dot_color),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(status_text),
                    ),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .flex_wrap()
                    .child(
                        Button::new("home-probe-live")
                            .small()
                            .outline()
                            .icon(Glyph::Refresh)
                            .label(if probing {
                                self.tr("Checking…")
                            } else {
                                self.tr("Check State")
                            })
                            .disabled(probing || busy)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.probe_live_game(cx);
                            })),
                    )
                    .child(
                        Button::new("home-open-manage")
                            .small()
                            .outline()
                            .icon(Glyph::Shield)
                            .label(self.tr("Manage"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_manage_view(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Blocker Alert Banner whenever the live game reports an active match or a flow state other
    /// than `CanContinue` (e.g. `Messages`, `NeedAction`, `Fixtures`, `Tactics`, `SubmitTeam`).
    fn render_home_blocker_banner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let snap = self.manage.live.as_ref()?;
        let is_live_match = snap.is_live_match == Some(true);
        let blocking_flow = snap
            .flow_state
            .as_deref()
            .map(str::trim)
            .filter(|flow| !flow.is_empty() && !flow.eq_ignore_ascii_case("CanContinue"))
            .map(str::to_owned);
        if !is_live_match && blocking_flow.is_none() {
            return None;
        }

        let match_screen = snap.match_screen.clone();
        let probing = self.manage.probing_live;
        let busy = self.manage.running_action.is_some();

        let lang = self.display_preferences.language;
        let title = if is_live_match {
            match match_screen.as_deref() {
                Some(screen) if !screen.trim().is_empty() => {
                    format!("{} · {screen}", self.tr("Live Match Active"))
                }
                _ => self.tr("Live Match Active").to_owned(),
            }
        } else {
            let flow = blocking_flow.as_deref().unwrap_or("Blocked");
            match lang {
                Language::English => format!("Action Required · {flow}"),
                Language::Portuguese => format!("Ação Necessária · {flow}"),
            }
        };

        let detail = if is_live_match {
            self.tr("A match is currently running in Football Manager. Use Match Day or Tactics to respond.").to_owned()
        } else {
            let flow = blocking_flow.as_deref().unwrap_or("Blocked");
            match lang {
                Language::English => format!(
                    "Game flow state is \"{flow}\". Resolve pending items before continuing."
                ),
                Language::Portuguese => format!(
                    "O estado do jogo é \"{flow}\". Resolve os itens pendentes antes de continuar."
                ),
            }
        };

        Some(
            v_flex()
                .debug_selector(|| String::from("home-blocker-banner"))
                .w_full()
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(cx.theme().warning.opacity(0.14))
                .border_1()
                .border_color(cx.theme().warning)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .min_w(px(0.))
                                .child(
                                    Icon::new(Glyph::Info)
                                        .with_size(gpui_component::Size::Small)
                                        .text_color(cx.theme().warning_active),
                                )
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .min_w(px(0.))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(cx.theme().foreground)
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(detail),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    Button::new("home-blocker-inbox")
                                        .small()
                                        .outline()
                                        .label(self.tr("Open Inbox"))
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.set_view(View::Manage, cx);
                                                this.select_manage_tab(
                                                    ManageTab::Inbox,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("home-blocker-tactics")
                                        .small()
                                        .outline()
                                        .label(self.tr("Open Tactics"))
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.set_view(View::Manage, cx);
                                                this.select_manage_tab(
                                                    ManageTab::Tactics,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("home-blocker-match-day")
                                        .small()
                                        .primary()
                                        .label(self.tr("Open Match Day"))
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.set_view(View::Manage, cx);
                                                this.select_manage_tab(
                                                    ManageTab::MatchDay,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("home-blocker-refresh")
                                        .small()
                                        .ghost()
                                        .icon(Glyph::Refresh)
                                        .label(self.tr("Refresh Live Status"))
                                        .disabled(probing || busy)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.probe_live_game(cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Onboarding card shown when no save is selected yet or dashboard data has not loaded.
    fn render_home_onboarding(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let has_selected = self.selected_entry().is_some();
        let readable = self
            .selected_entry()
            .is_some_and(|entry| entry.info.is_some());
        let not_imported = has_selected && self.selected_snapshot_id().is_none();

        v_flex()
            .debug_selector(|| String::from("home-onboarding"))
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.tr(if has_selected {
                                "Manager Home Dashboard"
                            } else {
                                "Welcome to Scoutr"
                            })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr(if has_selected {
                                "Load your club's next match, squad health and finances from this save, or jump straight into Manage for live game control."
                            } else {
                                "Select a save in the sidebar to view your club dashboard, or open Manage to connect to a running Football Manager session."
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("home-onboard-manage")
                            .small()
                            .primary()
                            .icon(Glyph::Shield)
                            .label(self.tr("Manage Game"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_manage_view(cx);
                            })),
                    )
                    .when(has_selected, |row| {
                        row.child(
                            Button::new("home-onboard-load-dashboard")
                                .small()
                                .outline()
                                .icon(Glyph::Refresh)
                                .label(self.tr("Reload"))
.tooltip(self.tr("Read this dashboard from the save again"))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.dashboard.reset();
                                    this.start_dashboard(cx);
                                })),
                        )
                    })
                    .when(not_imported && readable, |row| {
                        row.child(
                            Button::new("home-onboard-import")
                                .small()
                                .outline()
                                .icon(Glyph::Download)
                                .label(self.tr("Import save"))
                                .disabled(self.import_running())
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.start_import(cx);
                                })),
                        )
                    })
                    .when(!has_selected, |row| {
                        row.child(
                            Button::new("home-onboard-refresh-saves")
                                .small()
                                .outline()
                                .icon(Glyph::Refresh)
                                .label(self.tr("Refresh saves"))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.refresh_saves(cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Club name, in-game date, optional import reminder, and Refresh trigger.
    fn render_home_club_header(
        &mut self,
        data: &DashboardData,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let club = data
            .club_name
            .clone()
            .unwrap_or_else(|| self.tr("Managed Club").to_owned());
        let crest = crate::graphics::crest(
            data.club_uid
                .and_then(|id| self.graphics.club(i64::from(id))),
            &club,
            44.,
            cx.theme().muted,
            cx.theme().muted_foreground,
        );
        let game_date = data
            .in_game_date
            .as_deref()
            .map(|d| self.display_preferences.game_date_text(d));
        let not_imported = self.selected_snapshot_id().is_none();

        h_flex()
            .debug_selector(|| String::from("home-club-header"))
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .min_w(px(0.))
                    .child(crest)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(club),
                            )
                            .when_some(game_date, |col, date| {
                                col.child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Icon::new(Glyph::CalendarClock)
                                                .with_size(gpui_component::Size::Small)
                                                .text_color(cx.theme().muted_foreground),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!(
                                                    "{} · {date}",
                                                    self.tr("In-game date")
                                                )),
                                        ),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .when(not_imported, |row| {
                        row.child(
                            Button::new("home-header-import")
                                .small()
                                .primary()
                                .icon(Glyph::Download)
                                .label(self.tr("Import save"))
                                .disabled(self.import_running())
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.start_import(cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("home-refresh-dashboard")
                            .small()
                            .outline()
                            .icon(Glyph::Refresh)
                            .label(self.tr("Reload"))
                            .tooltip(self.tr("Read this dashboard from the save again"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.dashboard.reset();
                                this.start_dashboard(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Next upcoming match card with quick links to Fixtures, Match Day and Opposition Report.
    fn render_home_next_match(
        &mut self,
        data: &DashboardData,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut card = v_flex()
            .debug_selector(|| String::from("home-next-match"))
            .flex_1()
            .min_w(px(280.))
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Trophy)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(self.tr("NEXT MATCH")),
                            ),
                    )
                    .child(
                        Button::new("home-next-to-fixtures")
                            .small()
                            .compact()
                            .ghost()
                            .icon(Glyph::CalendarClock)
                            .label(self.tr("Fixtures"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Fixtures, cx);
                            })),
                    ),
            );

        if let Some(next) = &data.next_match {
            let venue_short = venue_badge_text(&next.venue);
            let date = self.display_preferences.game_date_text(&next.date);
            card = card
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(venue_badge_bg(&next.venue, cx))
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(cx.theme().foreground)
                                .child(venue_short),
                        )
                        .child(
                            div()
                                .text_lg()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(next.opponent.clone()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} · {}", next.competition, date)),
                );
        } else {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr("No upcoming fixtures scheduled in this save.")),
            );
        }

        card = card.child(
            h_flex()
                .gap_1p5()
                .pt_1()
                .flex_wrap()
                .child(
                    Button::new("home-next-match-day")
                        .small()
                        .outline()
                        .label(self.tr("Match Day"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.set_view(View::Manage, cx);
                            this.select_manage_tab(ManageTab::MatchDay, window, cx);
                        })),
                )
                .child(
                    Button::new("home-next-opp-report")
                        .small()
                        .outline()
                        .label(self.tr("Opposition Report"))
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
                ),
        );

        card.into_any_element()
    }

    /// Last 5 played matches with W/D/L colored pills and scores.
    fn render_home_recent_results(
        &mut self,
        data: &DashboardData,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut strip = v_flex()
            .debug_selector(|| String::from("home-recent-results"))
            .w_full()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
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
                                    .child(self.tr("RECENT RESULTS")),
                            ),
                    )
                    .child(
                        Button::new("home-results-all-fixtures")
                            .small()
                            .compact()
                            .ghost()
                            .label(self.tr("Fixtures"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Fixtures, cx);
                            })),
                    ),
            );

        if data.recent_results.is_empty() {
            strip = strip.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.tr("No completed matches recorded yet.")),
            );
            return strip.into_any_element();
        }

        let mut pills = h_flex().gap_2().flex_wrap().items_start();
        for (idx, row) in data.recent_results.iter().take(5).enumerate() {
            pills = pills.child(self.render_recent_result_pill(idx, row, cx));
        }

        strip.child(pills).into_any_element()
    }

    fn render_recent_result_pill(
        &self,
        idx: usize,
        row: &FixtureRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tag = row.result_tag.unwrap_or("—");
        let score = row.score.as_deref().unwrap_or("—");
        let venue = venue_badge_text(&row.venue);
        let date = self.display_preferences.game_date_text(&row.date);
        let (pill_bg, pill_fg) = result_tag_colors(tag, cx);

        v_flex()
            .id(("home-result", idx))
            .gap_1()
            .px_3()
            .py_2()
            .min_w(px(136.))
            .rounded_md()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.set_view(View::Fixtures, cx);
            }))
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(pill_bg)
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(pill_fg)
                            .child(tag),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(score.to_owned()),
                    ),
            )
            .child(
                super::ui::ellipsis(div().text_xs().font_weight(gpui::FontWeight::MEDIUM))
                    .child(format!("{venue} · {}", row.opponent)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(date),
            )
            .into_any_element()
    }

    /// Squad Health Card: first-team count, averages, expiring contracts, active injuries & loans.
    fn render_home_squad_health(
        &mut self,
        data: &DashboardData,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let avg_age = data
            .avg_age
            .map_or_else(|| String::from("—"), |v| format!("{v:.1}"));
        let avg_ca = data
            .avg_ca
            .map_or_else(|| String::from("—"), |v| format!("{v:.0}"));
        let team_count = if data.squad_first_team > 0 && data.squad_total > data.squad_first_team {
            format!("{} ({} total)", data.squad_first_team, data.squad_total)
        } else {
            data.squad_total.to_string()
        };

        let mut card = v_flex()
            .debug_selector(|| String::from("home-squad-health"))
            .w_full()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::HeartPulse)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(self.tr("SQUAD HEALTH")),
                            ),
                    )
                    .child(
                        Button::new("home-health-to-squad")
                            .small()
                            .compact()
                            .ghost()
                            .icon(Glyph::Squad)
                            .label(self.tr("Squad"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Squad, cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(home_stat_chip(
                        Some(Glyph::Squad),
                        self.tr("First Team"),
                        team_count,
                        None,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::CalendarClock),
                        self.tr("Avg Age"),
                        avg_age,
                        None,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Activity),
                        self.tr("Avg CA"),
                        avg_ca,
                        None,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Clock),
                        self.tr("Expiring ≤ 6m"),
                        data.expiring_6m.to_string(),
                        (data.expiring_6m > 0).then(|| cx.theme().warning_active),
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::HeartPulse),
                        self.tr("Injured"),
                        data.injured_count.to_string(),
                        (data.injured_count > 0).then(|| cx.theme().danger),
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Globe),
                        self.tr("Loaned In"),
                        data.loaned_in.to_string(),
                        None,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Globe),
                        self.tr("Loaned Out"),
                        data.loaned_out.to_string(),
                        None,
                        cx,
                    ))
                    .when(data.suspended > 0, |row| {
                        row.child(home_stat_chip(
                            Some(Glyph::Info),
                            self.tr("Suspended"),
                            data.suspended.to_string(),
                            Some(cx.theme().warning_active),
                            cx,
                        ))
                    }),
            );

        if !data.injured_players.is_empty() {
            let mut list = v_flex().gap_1().pt_1().child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Icon::new(Glyph::HeartPulse)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().danger),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr("Active Injuries")),
                    ),
            );
            for (name, detail) in data.injured_players.iter().take(6) {
                let detail = format_injury_detail(&self.display_preferences, detail);
                list = list.child(
                    h_flex()
                        .gap_2()
                        .min_w_0()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(cx.theme().background)
                        .child(
                            super::ui::ellipsis(div().min_w_0())
                                .text_xs()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(name.clone()),
                        )
                        .child(
                            super::ui::ellipsis(div().min_w_0())
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child(detail),
                        ),
                );
            }
            if data.injured_players.len() > 6 {
                let extra = data.injured_players.len() - 6;
                let more = match self.display_preferences.language {
                    Language::English => format!("+{extra} more injured players"),
                    Language::Portuguese => format!("+{extra} jogadores lesionados"),
                };
                list = list.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(more),
                );
            }
            card = card.child(list);
        }

        card.into_any_element()
    }

    /// Finances Snapshot Card: latest balance, income and expenditure with Manage jump.
    fn render_home_finances(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> AnyElement {
        let month_label = data
            .latest_finance_month
            .as_deref()
            .map(|m| self.display_preferences.game_date_text(m));
        let balance_text = data
            .latest_balance
            .map(|v| format_signed_money(&self.display_preferences, v))
            .unwrap_or_else(|| String::from("—"));
        let income_text = data
            .latest_income
            .map(|v| format_signed_money(&self.display_preferences, v))
            .unwrap_or_else(|| String::from("—"));
        let expenditure_text = data
            .latest_expenditure
            .map(|v| format_signed_money(&self.display_preferences, v))
            .unwrap_or_else(|| String::from("—"));
        let balance_color = data.latest_balance.map(|v| {
            if v < 0 {
                cx.theme().danger
            } else {
                cx.theme().success
            }
        });

        v_flex()
            .debug_selector(|| String::from("home-finances"))
            .flex_1()
            .min_w(px(280.))
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Money)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().muted_foreground)
                                    .child(match month_label {
                                        Some(m) => format!("{} · {m}", self.tr("FINANCES")),
                                        None => self.tr("FINANCES").to_owned(),
                                    }),
                            ),
                    )
                    .child(
                        Button::new("home-finances-manage")
                            .small()
                            .compact()
                            .ghost()
                            .icon(Glyph::Money)
                            .label(format!("{} · {}", self.tr("Manage"), self.tr("Finances")))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.set_view(View::Manage, cx);
                                this.select_manage_action(
                                    "save_finances_read",
                                    None,
                                    true,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(home_stat_chip(
                        Some(Glyph::Money),
                        self.tr("Balance"),
                        balance_text,
                        balance_color,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Activity),
                        self.tr("Income"),
                        income_text,
                        None,
                        cx,
                    ))
                    .child(home_stat_chip(
                        Some(Glyph::Activity),
                        self.tr("Expenditure"),
                        expenditure_text,
                        None,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// Quick Navigation Grid for jumping directly to core management tabs and Command Palette.
    fn render_home_quick_nav(&mut self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .debug_selector(|| String::from("home-quick-nav"))
            .w_full()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Icon::new(Glyph::Sparkles)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr("Quick actions").to_uppercase()),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("home-nav-manage")
                            .small()
                            .outline()
                            .icon(Glyph::Shield)
                            .label(format!("{} (Alt+8)", self.tr("Manage")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.open_manage_view(cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-tactics")
                            .small()
                            .outline()
                            .label(self.tr("Tactics"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.set_view(View::Manage, cx);
                                this.select_manage_tab(ManageTab::Tactics, window, cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-inbox")
                            .small()
                            .outline()
                            .label(self.tr("Inbox"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.set_view(View::Manage, cx);
                                this.select_manage_tab(ManageTab::Inbox, window, cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-fixtures")
                            .small()
                            .outline()
                            .icon(Glyph::CalendarClock)
                            .label(format!("{} (Alt+0)", self.tr("Fixtures")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Fixtures, cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-squad")
                            .small()
                            .outline()
                            .icon(Glyph::Squad)
                            .label(format!("{} (Alt+7)", self.tr("Squad")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Squad, cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-players")
                            .small()
                            .outline()
                            .icon(Glyph::Players)
                            .label(format!("{} (Alt+1)", self.tr("Players")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.set_view(View::Players, cx);
                            })),
                    )
                    .child(
                        Button::new("home-nav-palette")
                            .small()
                            .outline()
                            .icon(Glyph::FolderSearch)
                            .label(format!("{} (Ctrl+K)", self.tr("Command Palette")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.palette_open = true;
                                this.palette_selected = 0;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn home_stat_chip(
    icon: Option<Glyph>,
    label: &'static str,
    value: String,
    accent: Option<gpui::Hsla>,
    cx: &Context<FmScoutr>,
) -> AnyElement {
    let mut header = h_flex().gap_1().items_center();
    if let Some(glyph) = icon {
        header = header.child(
            Icon::new(glyph)
                .with_size(gpui_component::Size::Small)
                .text_color(accent.unwrap_or(cx.theme().muted_foreground)),
        );
    }
    header = header.child(
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(label),
    );
    v_flex()
        .gap_0p5()
        .px_3()
        .py_2()
        .min_w(px(110.))
        .rounded_md()
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .child(header)
        .child(
            div()
                .text_sm()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(accent.unwrap_or(cx.theme().foreground))
                .child(value),
        )
        .into_any_element()
}

fn format_injury_detail(prefs: &Preferences, detail: &str) -> String {
    if let Some((prefix, raw_date)) = detail
        .rsplit_once(" · until ")
        .or_else(|| detail.rsplit_once(" · since "))
    {
        let formatted = prefs.game_date_text(raw_date.trim());
        let label = crate::i18n::tr(prefs.language, "until");
        format!("{prefix} · {label} {formatted}")
    } else {
        detail.to_owned()
    }
}

fn format_signed_money(prefs: &Preferences, raw: i64) -> String {
    if raw < 0 {
        format!("-{}", prefs.money(raw.saturating_abs()))
    } else {
        prefs.money(raw)
    }
}

fn venue_badge_text(venue: &str) -> &'static str {
    if venue.eq_ignore_ascii_case("Home") {
        "H"
    } else if venue.eq_ignore_ascii_case("Away") {
        "A"
    } else {
        "N"
    }
}

fn venue_badge_bg(venue: &str, cx: &Context<FmScoutr>) -> gpui::Hsla {
    if venue.eq_ignore_ascii_case("Home") {
        cx.theme().primary.opacity(0.18)
    } else if venue.eq_ignore_ascii_case("Away") {
        cx.theme().warning.opacity(0.18)
    } else {
        cx.theme().muted
    }
}

fn result_tag_colors(tag: &str, cx: &Context<FmScoutr>) -> (gpui::Hsla, gpui::Hsla) {
    match tag {
        "W" => (cx.theme().success.opacity(0.2), cx.theme().success),
        "L" => (cx.theme().danger.opacity(0.2), cx.theme().danger),
        "D" => (cx.theme().warning.opacity(0.2), cx.theme().warning_active),
        _ => (cx.theme().muted, cx.theme().muted_foreground),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::DateStyle;

    #[test]
    fn format_injury_detail_formats_return_date_with_user_preference_and_language() {
        let mut prefs = Preferences {
            date_style: DateStyle::European,
            ..Preferences::default()
        };
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring · until 2026-07-31"),
            "Pulled Hamstring · until 31/07/2026"
        );

        prefs.language = crate::i18n::Language::Portuguese;
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring · until 2026-07-31"),
            "Pulled Hamstring · até 31/07/2026"
        );

        prefs.language = crate::i18n::Language::English;
        prefs.date_style = DateStyle::Iso;
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring · until 2026-07-31"),
            "Pulled Hamstring · until 2026-07-31"
        );

        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring"),
            "Pulled Hamstring"
        );
    }
}
