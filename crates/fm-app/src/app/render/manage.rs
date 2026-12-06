//! Renders the Manage workspace: live game control bar, domain sub-tabs, curated shortcuts,
//! interactive inbox, schema-driven action workbench, structured result viewer and session log.

use super::super::*;
use crate::manage_view::{self, ActionRun, ManageTab};
use fm_mcp::engine::ParamKind;
use fm_mcp::setup::Status as CheckStatus;
use gpui::ClipboardItem;
use serde_json::json;

impl FmScoutr {
    /// Complete career & save management workspace, usable with or without a selected `.fm` file.
    pub(crate) fn render_manage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let domain_board = self.render_manage_domain_board(cx);
        v_flex()
            .id("manage-pane")
            .debug_selector(|| String::from("manage-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .child(self.render_manage_live_bar(cx))
            .child(self.render_manage_subtabs(cx))
            .child(self.render_manage_shortcuts(cx))
            .when(
                self.manage.tab == ManageTab::Inbox && !self.manage.inbox_messages.is_empty(),
                |pane| pane.child(self.render_manage_inbox_strip(cx)),
            )
            .children(domain_board)
            .child(self.render_manage_workspace(window, cx))
            .into_any_element()
    }

    fn render_manage_live_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (status_text, connected) = self.manage.connection_summary();
        let is_live_match = self
            .manage
            .live
            .as_ref()
            .and_then(|snap| snap.is_live_match)
            == Some(true);
        let busy = self.manage.running_action.is_some();
        let running_label = self.manage.running_action.clone();
        let probing = self.manage.probing_live;
        let fog_on = self.display_preferences.fog_of_war;
        let auto_poll = self.display_preferences.auto_poll_live;
        let has_selected_save = self.selected_entry().is_some();
        let autopoll_label = match (self.display_preferences.language, auto_poll) {
            (Language::English, true) => "Auto-poll 5s: ON",
            (Language::English, false) => "Auto-poll 5s: OFF",
            (_, true) => self.tr("Auto-poll · On"),
            (_, false) => self.tr("Auto-poll · Off"),
        };

        let dot_color = if connected {
            cx.theme().success
        } else {
            cx.theme().muted_foreground
        };

        let mut bar = v_flex()
            .debug_selector(|| String::from("manage-live-bar"))
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(dot_color))
                            .child(
                                div()
                                    .debug_selector(|| String::from("manage-connection-status"))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(status_text),
                            )
                            .when(is_live_match, |row| {
                                row.child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(cx.theme().warning.opacity(0.2))
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child("Live match active"),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .flex_wrap()
                            .child(
                                Button::new("manage-probe-live")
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
                                div()
                                    .debug_selector(|| String::from("manage-autopoll-toggle"))
                                    .child({
                                        let btn = Button::new("manage-autopoll-toggle").small();
                                        let btn = if auto_poll {
                                            btn.primary()
                                        } else {
                                            btn.outline()
                                        };
                                        btn.label(autopoll_label)
                                            .tooltip(
                                                "Automatically poll live game state every 5 seconds",
                                            )
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.set_auto_poll_live(!auto_poll, cx);
                                                },
                                            ))
                                    }),
                            )
                            .when(busy, |row| {
                                let cancel_label = match &running_label {
                                    Some(name) => format!("{} ({name})", self.tr("Cancel")),
                                    None => self.tr("Cancel").to_owned(),
                                };
                                row.child(
                                    div()
                                        .debug_selector(|| String::from("manage-cancel-action"))
                                        .child(
                                            Button::new("manage-cancel-action")
                                                .small()
                                                .danger()
                                                .label(cancel_label)
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, _, cx| {
                                                        this.cancel_running_manage_action(cx);
                                                    },
                                                )),
                                        ),
                                )
                            })
                            .child(
                                Button::new("manage-quick-launch")
                                    .small()
                                    .outline()
                                    .label(self.tr("Launch"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.select_manage_action(
                                            "game_launch",
                                            None,
                                            true,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("manage-quick-load")
                                    .small()
                                    .outline()
                                    .label(self.tr("Load Career"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.select_manage_action(
                                            "game_load_career",
                                            None,
                                            true,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .when(has_selected_save, |row| {
                                row.child(
                                    Button::new("manage-quick-load-selected")
                                        .small()
                                        .outline()
                                        .label(self.tr("Load Selected"))
                                        .disabled(busy)
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.open_load_selected_save_in_game(window, cx);
                                            },
                                        )),
                                )
                            })
                            .child(
                                Button::new("manage-quick-save")
                                    .small()
                                    .outline()
                                    .label(self.tr("Save"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.select_manage_action(
                                            "game_save",
                                            None,
                                            true,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("manage-quick-continue")
                                    .small()
                                    .outline()
                                    .label(self.tr("Continue"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.select_manage_action(
                                            "game_continue",
                                            None,
                                            true,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("manage-quick-advance")
                                    .small()
                                    .primary()
                                    .label(self.tr("Advance"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.select_manage_action(
                                            "game_advance",
                                            None,
                                            true,
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                div()
                                    .debug_selector(|| String::from("manage-fog-toggle"))
                                    .child(
                                        Button::new("manage-fog-toggle")
                                            .small()
                                            .ghost()
                                            .label(if fog_on {
                                                self.tr("Fog of War · On")
                                            } else {
                                                self.tr("Fog of War · Off")
                                            })
                                            .tooltip(
                                                "When On, save queries hide CA/PA and other clubs' private data",
                                            )
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.set_fog_of_war(!fog_on, cx);
                                                },
                                            )),
                                    ),
                            ),
                    ),
            );

        if let Some(status) = &self.manage.live
            && status.connected
        {
            let blocking_flow = status
                .flow_state
                .as_deref()
                .filter(|f| !f.eq_ignore_ascii_case("CanContinue") && !f.is_empty());
            if status.is_live_match == Some(true) || blocking_flow.is_some() {
                let headline = if status.is_live_match == Some(true) {
                    match (&status.match_screen, blocking_flow) {
                        (Some(screen), Some(flow)) => {
                            format!("Live Match active ({screen} · {flow})")
                        }
                        (Some(screen), None) => format!("Live Match active ({screen})"),
                        (None, Some(flow)) => format!("Live Match active ({flow})"),
                        (None, None) => {
                            String::from("Live Match active — match-day attention required")
                        }
                    }
                } else {
                    format!(
                        "Action required before continuing: {}",
                        blocking_flow.unwrap_or("Blocked")
                    )
                };
                bar = bar.child(
                    h_flex()
                        .debug_selector(|| String::from("manage-blocker-banner"))
                        .gap_2()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().warning.opacity(0.14))
                        .border_l_2()
                        .border_color(cx.theme().warning)
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.))
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(headline),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    Button::new("blocker-open-inbox")
                                        .small()
                                        .outline()
                                        .label("Open Inbox")
                                        .disabled(busy)
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.select_manage_tab(
                                                    ManageTab::Inbox,
                                                    window,
                                                    cx,
                                                );
                                                this.run_manage_action(
                                                    "game_inbox_list",
                                                    json!({}),
                                                    false,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("blocker-open-tactics")
                                        .small()
                                        .outline()
                                        .label("Open Tactics")
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.select_manage_tab(
                                                    ManageTab::Tactics,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("blocker-open-matchday")
                                        .small()
                                        .outline()
                                        .label("Open Match Day")
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.select_manage_tab(
                                                    ManageTab::MatchDay,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                )
                                .child(
                                    Button::new("blocker-continue")
                                        .small()
                                        .primary()
                                        .label(self.tr("Continue"))
                                        .disabled(busy)
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.select_manage_action(
                                                    "game_continue",
                                                    None,
                                                    true,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                ),
                        ),
                );
            }
        }

        if let Some(snap) = &self.manage.live
            && !snap.connected
        {
            let doctor_running = self.manage.doctor_running;
            bar = bar.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "Game bridge offline ({}). Start FM with the FmAgent plugin to run live actions, or use Save Tools offline.",
                                snap.addr
                            )),
                    )
                    .child(
                        Button::new("manage-doctor")
                            .small()
                            .ghost()
                            .label(if doctor_running {
                                self.tr("Checking…")
                            } else {
                                self.tr("Check Bridge Setup")
                            })
                            .disabled(doctor_running)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.start_bridge_doctor(cx);
                            })),
                    ),
            );
            if !self.manage.doctor_checks.is_empty() {
                bar = bar.child(self.render_doctor_checks_list(cx));
            }
        }

        bar.into_any_element()
    }

    pub(crate) fn render_doctor_checks_list(&self, cx: &Context<Self>) -> AnyElement {
        let mut list = v_flex()
            .debug_selector(|| String::from("bridge-doctor-checks"))
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border);
        for check in &self.manage.doctor_checks {
            let (badge, color) = match check.status {
                CheckStatus::Ok => ("OK", cx.theme().success),
                CheckStatus::Warn => ("WARN", cx.theme().warning),
                CheckStatus::Fail => ("FAIL", cx.theme().danger),
            };
            list = list.child(
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(format!("[{badge}] {}", check.name)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_xs()
                                    .truncate()
                                    .child(check.detail.clone()),
                            ),
                    )
                    .when_some(check.next.clone(), |row, next| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .pl_2()
                                .child(format!("Fix: {next}")),
                        )
                    }),
            );
        }
        list.into_any_element()
    }

    fn render_manage_subtabs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut row = h_flex()
            .debug_selector(|| String::from("manage-subtabs"))
            .gap_1()
            .items_center()
            .flex_wrap();
        for (index, tab) in ManageTab::ALL.into_iter().enumerate() {
            let active = self.manage.tab == tab;
            let count = if tab == ManageTab::AllActions {
                self.manage.catalog.len()
            } else {
                self.manage
                    .catalog
                    .iter()
                    .filter(|s| Some(s.domain) == tab.domain())
                    .count()
            };
            let button = if active {
                Button::new(("manage-tab", index))
                    .small()
                    .compact()
                    .primary()
            } else {
                Button::new(("manage-tab", index))
                    .small()
                    .compact()
                    .outline()
            };
            let tab_title = self.tr(tab.label());
            row = row.child(
                div()
                    .debug_selector(move || format!("manage-tab-{}", tab.slug()))
                    .child(
                        button
                            .label(if tab == ManageTab::AllActions {
                                format!("{tab_title} ({count})")
                            } else {
                                tab_title.to_owned()
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.select_manage_tab(tab, window, cx);
                            })),
                    ),
            );
        }
        row.into_any_element()
    }

    fn render_manage_shortcuts(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.manage.tab == ManageTab::AllActions {
            let matching = self.manage.actions_for_tab(ManageTab::AllActions).len();
            return h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .debug_selector(|| String::from("manage-all-search"))
                        .w(px(360.))
                        .child(gpui_component::input::Input::new(&self.manage_search_input)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{matching} matching actions")),
                )
                .into_any_element();
        }
        let shortcuts = manage_view::shortcuts_for(self.manage.tab);
        if shortcuts.is_empty() {
            return div().into_any_element();
        }
        let busy = self.manage.running_action.is_some();
        let mut strip = h_flex()
            .debug_selector(|| String::from("manage-shortcuts"))
            .gap_1p5()
            .flex_wrap()
            .items_center();
        for (index, shortcut) in shortcuts.into_iter().enumerate() {
            let action = shortcut.action;
            let args = shortcut.default_args.clone();
            let run_now = shortcut.run_immediately;
            let button = if run_now {
                Button::new(("manage-shortcut", index))
                    .small()
                    .compact()
                    .outline()
            } else {
                Button::new(("manage-shortcut", index))
                    .small()
                    .compact()
                    .ghost()
            };
            strip = strip.child(
                button
                    .label(shortcut.label)
                    .disabled(busy && run_now)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_manage_action(action, Some(&args), false, window, cx);
                        if run_now {
                            this.run_manage_action(action, args.clone(), false, cx);
                        }
                    })),
            );
        }
        strip.into_any_element()
    }

    fn render_manage_inbox_strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let messages = self.manage.inbox_messages.clone();
        let selected = self.manage.selected_inbox;
        let options = self.manage.inbox_options.clone();
        let busy = self.manage.running_action.is_some();

        let mut list = v_flex().gap_1();
        for msg in messages.iter().take(200) {
            let idx = msg.index;
            let is_selected = selected == Some(idx);
            let meta = [msg.sender.clone(), msg.date.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            list = list.child(
                h_flex()
                    .id(("inbox-row", idx as usize))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(is_selected, |row| row.bg(cx.theme().list_active))
                    .hover(|row| row.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_inbox_message(idx, window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_xs()
                            .when(msg.unread || is_selected, |t| {
                                t.font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .child(format!("#{idx} {}", msg.title)),
                    )
                    .when(!meta.is_empty(), |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(meta),
                        )
                    })
                    .when(msg.is_blocker, |row| {
                        row.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(cx.theme().warning.opacity(0.2))
                                .text_xs()
                                .child("Decision"),
                        )
                    }),
            );
        }

        let mut card = v_flex()
            .debug_selector(|| String::from("manage-inbox-list"))
            .gap_2()
            .p_2()
            .rounded_md()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("Live Inbox ({} messages)", messages.len())),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .when_some(selected, |row, idx| {
                                row.child(
                                    Button::new("inbox-load-options")
                                        .small()
                                        .outline()
                                        .label(format!("Load Options for #{idx}"))
                                        .disabled(busy)
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.load_inbox_options(idx, cx);
                                            },
                                        )),
                                )
                            })
                            .child(
                                Button::new("inbox-strip-refresh")
                                    .small()
                                    .ghost()
                                    .icon(Glyph::Refresh)
                                    .label("Refresh")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.run_manage_action(
                                            "game_inbox_list",
                                            json!({}),
                                            false,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("manage-inbox-scroll")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .child(list),
            );

        if let Some(msg_idx) = selected
            && !options.is_empty()
        {
            let mut opt_row = h_flex().gap_1p5().flex_wrap().items_center().child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Reply options:"),
            );
            for opt in options {
                let opt_idx = opt.index;
                let accept = opt.requires_confirmation;
                opt_row = opt_row.child(
                    Button::new(("inbox-opt", opt_idx as usize))
                        .small()
                        .outline()
                        .label(opt.label.clone())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let prefill = json!({
                                "index": msg_idx,
                                "option_index": opt_idx,
                                "accept_confirmation": accept,
                            });
                            this.select_manage_action(
                                "game_inbox_respond",
                                Some(&prefill),
                                false,
                                window,
                                cx,
                            );
                        })),
                );
            }
            card = card.child(opt_row);
        }

        card.into_any_element()
    }

    fn render_manage_workspace(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let actions: Vec<_> = self
            .manage
            .actions_for_tab(self.manage.tab)
            .into_iter()
            .cloned()
            .collect();
        let selected_name = self.manage.form.as_ref().map(|f| f.spec.name);
        let narrow = window.viewport_size().width < px(980.);

        let mut action_list = v_flex()
            .id("manage-action-list")
            .debug_selector(|| String::from("manage-action-list"))
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .overflow_y_scroll();
        if narrow {
            action_list = action_list.w_full().max_h(px(190.));
        } else {
            action_list = action_list.w(px(270.)).flex_shrink_0().h_full();
        }

        action_list = action_list.child(
            div()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .pb_1()
                .child(format!(
                    "{} · {} action(s)",
                    self.tr(self.manage.tab.label()),
                    actions.len()
                )),
        );

        for (index, spec) in actions.into_iter().enumerate() {
            let active = selected_name == Some(spec.name);
            let name = spec.name;
            let badge = if spec.read_only {
                "Read"
            } else if spec.destructive {
                "Write !"
            } else {
                "Write"
            };
            let badge_color = if spec.read_only {
                cx.theme().muted_foreground
            } else if spec.destructive {
                cx.theme().warning
            } else {
                cx.theme().primary
            };
            action_list = action_list.child(
                v_flex()
                    .id(("manage-action-item", index))
                    .debug_selector(move || format!("manage-action-{name}"))
                    .gap_0p5()
                    .px_2()
                    .py_1p5()
                    .rounded_sm()
                    .cursor_pointer()
                    .border_l_2()
                    .border_color(if active {
                        cx.theme().primary
                    } else {
                        gpui::transparent_black()
                    })
                    .when(active, |row| row.bg(cx.theme().list_active))
                    .hover(|row| row.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select_manage_action(name, None, false, window, cx);
                    }))
                    .child(
                        h_flex()
                            .gap_1()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .font_weight(if active {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::MEDIUM
                                    })
                                    .child(spec.title),
                            )
                            .child(div().text_xs().text_color(badge_color).child(badge)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} · {}",
                                manage_view::ManageView::backend_label(spec.backend),
                                spec.name
                            )),
                    ),
            );
        }

        let detail = v_flex()
            .id("manage-detail-scroll")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .gap_3()
            .overflow_y_scroll()
            .child(self.render_manage_form(cx))
            .child(self.render_manage_result(cx))
            .when(!self.manage.history.is_empty(), |col| {
                col.child(self.render_manage_history(cx))
            });

        if narrow {
            v_flex()
                .flex_1()
                .min_h(px(0.))
                .gap_3()
                .child(action_list)
                .child(detail)
                .into_any_element()
        } else {
            h_flex()
                .flex_1()
                .min_h(px(0.))
                .gap_3()
                .items_start()
                .child(action_list)
                .child(detail)
                .into_any_element()
        }
    }

    fn render_manage_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = self.manage.form.clone() else {
            return div()
                .p_3()
                .rounded_md()
                .bg(cx.theme().group_box)
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Choose an action on the left to inspect its parameters and run it.")
                .into_any_element();
        };
        let spec = &form.spec;
        let busy = self.manage.running_action.is_some();
        let running_label = self.manage.running_action.clone();
        let planned_count = self.manage.current_planned_count();

        let mut card = v_flex()
            .debug_selector(|| String::from("manage-action-form"))
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(spec.title),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(cx.theme().secondary)
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(manage_view::ManageView::backend_label(spec.backend)),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(if spec.read_only {
                                        cx.theme().secondary
                                    } else if spec.destructive {
                                        cx.theme().warning.opacity(0.2)
                                    } else {
                                        cx.theme().primary.opacity(0.16)
                                    })
                                    .text_xs()
                                    .child(if spec.read_only {
                                        "Read-only"
                                    } else if spec.destructive {
                                        "Mutates game · Dry-run guarded"
                                    } else {
                                        "Write · Dry-run guarded"
                                    }),
                            ),
                    )
                    .child({
                        let full_desc = spec.description.clone();
                        let summary = concise_action_summary(&full_desc);
                        let normalized_full =
                            full_desc.split_whitespace().collect::<Vec<_>>().join(" ");
                        let truncated = summary != normalized_full;
                        div()
                            .id("manage-action-description")
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary)
                            .when(truncated, |el| {
                                el.tooltip(move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(full_desc.clone())
                                        .build(window, cx)
                                })
                            })
                    }),
            );

        if spec.params.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("This action takes no parameters."),
            );
        } else {
            let mut fields = v_flex().gap_2p5();
            for (idx, param) in spec.params.iter().enumerate() {
                let param_name = param.name.clone();
                let label = if param.required {
                    format!("{} *", labels::label(&param.name))
                } else {
                    labels::label(&param.name)
                };
                let control: AnyElement = match &param.kind {
                    ParamKind::Boolean => {
                        let current = form.bool_values.get(&param.name).copied().flatten();
                        let name_unset = param_name.clone();
                        let name_true = param_name.clone();
                        let name_false = param_name.clone();
                        h_flex()
                            .gap_1()
                            .when(!param.required, |row| {
                                let btn = if current.is_none() {
                                    Button::new(("bool-unset", idx)).small().primary()
                                } else {
                                    Button::new(("bool-unset", idx)).small().outline()
                                };
                                row.child(btn.label("Default").on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        if let Some(form) = this.manage.form.as_mut() {
                                            form.set_bool(&name_unset, None);
                                        }
                                        cx.notify();
                                    },
                                )))
                            })
                            .child({
                                let btn = if current == Some(true) {
                                    Button::new(("bool-true", idx)).small().primary()
                                } else {
                                    Button::new(("bool-true", idx)).small().outline()
                                };
                                btn.label("Yes (true)").on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        if let Some(form) = this.manage.form.as_mut() {
                                            form.set_bool(&name_true, Some(true));
                                        }
                                        cx.notify();
                                    },
                                ))
                            })
                            .child({
                                let btn = if current == Some(false) {
                                    Button::new(("bool-false", idx)).small().primary()
                                } else {
                                    Button::new(("bool-false", idx)).small().outline()
                                };
                                btn.label("No (false)").on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        if let Some(form) = this.manage.form.as_mut() {
                                            form.set_bool(&name_false, Some(false));
                                        }
                                        cx.notify();
                                    },
                                ))
                            })
                            .into_any_element()
                    }
                    ParamKind::Enum(choices) => {
                        let current = form.text_values.get(&param.name).map(String::as_str);
                        let mut row = h_flex().gap_1().flex_wrap();
                        if !param.required {
                            let clear_name = param_name.clone();
                            let btn = if current.is_none() {
                                Button::new(("enum-clear", idx)).small().primary()
                            } else {
                                Button::new(("enum-clear", idx)).small().outline()
                            };
                            row = row.child(btn.label("Default").on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    if let Some(form) = this.manage.form.as_mut() {
                                        form.set_text(&clear_name, String::new());
                                    }
                                    cx.notify();
                                },
                            )));
                        }
                        for (c_idx, choice) in choices.iter().enumerate() {
                            let selected = current == Some(choice.as_str());
                            let field_name = param_name.clone();
                            let value = choice.clone();
                            let btn = if selected {
                                Button::new(("enum-opt", idx * 100 + c_idx))
                                    .small()
                                    .primary()
                            } else {
                                Button::new(("enum-opt", idx * 100 + c_idx))
                                    .small()
                                    .outline()
                            };
                            row = row.child(btn.label(labels::label(choice)).on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if let Some(form) = this.manage.form.as_mut() {
                                        form.set_text(&field_name, value.clone());
                                    }
                                    cx.notify();
                                }),
                            ));
                        }
                        row.into_any_element()
                    }
                    ParamKind::String | ParamKind::Integer { .. } | ParamKind::Number => {
                        if let Some(input) = self.manage_param_inputs.get(&param.name) {
                            div()
                                .w_full()
                                .max_w(px(460.))
                                .child(gpui_component::input::Input::new(input))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }
                    }
                    ParamKind::Json => {
                        let pschema =
                            manage_forms::param_schema(&form.spec.input_schema, &param.name);
                        let skind =
                            manage_forms::structured_kind(form.spec.name, &param.name, pschema);
                        let raw_mode = self.manage_raw_json_params.contains(&param.name);
                        let current_raw = form
                            .text_values
                            .get(&param.name)
                            .cloned()
                            .unwrap_or_default();

                        if skind != manage_forms::StructuredKind::RawJson && !raw_mode {
                            let sel_name = param.name.clone();
                            let p_toggle = param.name.clone();
                            let p_add = param.name.clone();
                            let mode_hint = match skind {
                                manage_forms::StructuredKind::StringList => {
                                    String::from("List of items")
                                }
                                manage_forms::StructuredKind::IntList => {
                                    String::from("List of integers")
                                }
                                manage_forms::StructuredKind::KeyValueList {
                                    key_label,
                                    val_label,
                                    ..
                                } => format!("{key_label} / {val_label}"),
                                manage_forms::StructuredKind::RawJson => String::new(),
                            };

                            let mut box_el = v_flex()
                                .debug_selector(move || format!("manage-struct-param-{sel_name}"))
                                .w_full()
                                .max_w(px(560.))
                                .gap_1p5()
                                .p_2()
                                .rounded_md()
                                .bg(cx.theme().background)
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(mode_hint),
                                        )
                                        .child(
                                            Button::new(("struct-raw-toggle", idx))
                                                .small()
                                                .compact()
                                                .ghost()
                                                .label("Raw JSON")
                                                .on_click(cx.listener(
                                                    move |this, _: &ClickEvent, _, cx| {
                                                        this.manage_raw_json_params
                                                            .insert(p_toggle.clone());
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                );

                            match skind {
                                manage_forms::StructuredKind::StringList => {
                                    let items = manage_forms::parse_string_list(&current_raw);
                                    if items.is_empty() {
                                        box_el = box_el.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("No items added yet."),
                                        );
                                    } else {
                                        let mut chips = h_flex().gap_1().flex_wrap();
                                        for (item_idx, item) in items.into_iter().enumerate() {
                                            let p_rm = param.name.clone();
                                            chips = chips.child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(cx.theme().secondary)
                                                    .child(div().text_xs().child(item))
                                                    .child(
                                                        Button::new((
                                                            "struct-rm-str",
                                                            idx * 1000 + item_idx,
                                                        ))
                                                        .small()
                                                        .compact()
                                                        .ghost()
                                                        .label("×")
                                                        .on_click(cx.listener(
                                                            move |this,
                                                                  _: &ClickEvent,
                                                                  window,
                                                                  cx| {
                                                                this.remove_structured_param_item(
                                                                    &p_rm, skind, item_idx, window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                    ),
                                            );
                                        }
                                        box_el = box_el.child(chips);
                                    }
                                }
                                manage_forms::StructuredKind::IntList => {
                                    let items = manage_forms::parse_int_list(&current_raw);
                                    if items.is_empty() {
                                        box_el = box_el.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("No integers added yet."),
                                        );
                                    } else {
                                        let mut chips = h_flex().gap_1().flex_wrap();
                                        for (item_idx, item) in items.into_iter().enumerate() {
                                            let p_rm = param.name.clone();
                                            chips = chips.child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(cx.theme().secondary)
                                                    .child(div().text_xs().child(item.to_string()))
                                                    .child(
                                                        Button::new((
                                                            "struct-rm-int",
                                                            idx * 1000 + item_idx,
                                                        ))
                                                        .small()
                                                        .compact()
                                                        .ghost()
                                                        .label("×")
                                                        .on_click(cx.listener(
                                                            move |this,
                                                                  _: &ClickEvent,
                                                                  window,
                                                                  cx| {
                                                                this.remove_structured_param_item(
                                                                    &p_rm, skind, item_idx, window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                    ),
                                            );
                                        }
                                        box_el = box_el.child(chips);
                                    }
                                }
                                manage_forms::StructuredKind::KeyValueList { .. } => {
                                    let entries =
                                        manage_forms::parse_entries(&current_raw, &param.name);
                                    if entries.is_empty() {
                                        box_el = box_el.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("No entries added yet."),
                                        );
                                    } else {
                                        let mut rows = v_flex().gap_1();
                                        for (item_idx, entry) in entries.into_iter().enumerate() {
                                            let p_rm = param.name.clone();
                                            rows = rows.child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(cx.theme().secondary)
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w(px(0.))
                                                            .truncate()
                                                            .text_xs()
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .child(entry.key),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w(px(0.))
                                                            .truncate()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(if entry.value.is_empty() {
                                                                String::from("—")
                                                            } else {
                                                                entry.value
                                                            }),
                                                    )
                                                    .child(
                                                        Button::new((
                                                            "struct-rm-kv",
                                                            idx * 1000 + item_idx,
                                                        ))
                                                        .small()
                                                        .compact()
                                                        .ghost()
                                                        .label("×")
                                                        .on_click(cx.listener(
                                                            move |this,
                                                                  _: &ClickEvent,
                                                                  window,
                                                                  cx| {
                                                                this.remove_structured_param_item(
                                                                    &p_rm, skind, item_idx, window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                    ),
                                            );
                                        }
                                        box_el = box_el.child(rows);
                                    }
                                }
                                manage_forms::StructuredKind::RawJson => {}
                            }

                            if let Some((key_in, val_in)) =
                                self.manage_struct_inputs.get(&param.name)
                            {
                                let mut add_row = h_flex().gap_1p5().items_center().child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(gpui_component::input::Input::new(key_in)),
                                );
                                if matches!(
                                    skind,
                                    manage_forms::StructuredKind::KeyValueList { .. }
                                ) {
                                    add_row = add_row.child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .child(gpui_component::input::Input::new(val_in)),
                                    );
                                }
                                add_row = add_row.child(
                                    Button::new(("struct-add", idx))
                                        .small()
                                        .outline()
                                        .label("+ Add")
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, window, cx| {
                                                this.add_structured_param_item(
                                                    &p_add, skind, window, cx,
                                                );
                                            },
                                        )),
                                );
                                box_el = box_el.child(add_row);
                            }

                            box_el.into_any_element()
                        } else if let Some(input) = self.manage_param_inputs.get(&param.name) {
                            let valid_json = manage_forms::is_valid_json_or_empty(&current_raw);
                            let p_toggle = param.name.clone();
                            v_flex()
                                .w_full()
                                .max_w(px(560.))
                                .gap_1()
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .child(gpui_component::input::Input::new(input)),
                                        )
                                        .when(
                                            skind != manage_forms::StructuredKind::RawJson,
                                            |row| {
                                                row.child(
                                                    Button::new(("struct-back-toggle", idx))
                                                        .small()
                                                        .compact()
                                                        .outline()
                                                        .label("Structured")
                                                        .on_click(cx.listener(
                                                            move |this, _: &ClickEvent, _, cx| {
                                                                this.manage_raw_json_params
                                                                    .remove(&p_toggle);
                                                                cx.notify();
                                                            },
                                                        )),
                                                )
                                            },
                                        ),
                                )
                                .when(!valid_json, |col| {
                                    col.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().danger)
                                            .child("Invalid JSON syntax"),
                                    )
                                })
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }
                    }
                };

                fields = fields.child(
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(param.name.clone()),
                                ),
                        )
                        .child(control)
                        .when(!param.description.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(param.description.clone()),
                            )
                        }),
                );
            }
            card = card.child(fields);
        }

        if let Some(error) = &form.validation_error {
            card = card.child(
                div()
                    .debug_selector(|| String::from("manage-form-error"))
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }

        let mut buttons = h_flex().gap_2().items_center().flex_wrap();
        if spec.read_only {
            buttons = buttons.child(
                div()
                    .debug_selector(|| String::from("manage-run-action"))
                    .child(
                        Button::new("manage-run-action")
                            .small()
                            .primary()
                            .label(if busy { "Running…" } else { "Run" })
                            .disabled(busy)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.submit_manage_form(false, cx);
                            })),
                    ),
            );
        } else {
            let apply_label = match (spec.has_expect_guard, planned_count) {
                (true, Some(count)) => format!("Apply ({count} planned)"),
                _ => String::from("Apply Change"),
            };
            buttons = buttons
                .child(
                    div()
                        .debug_selector(|| String::from("manage-preview-action"))
                        .child(
                            Button::new("manage-preview-action")
                                .small()
                                .outline()
                                .label("Preview (Dry Run)")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.submit_manage_form(false, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| String::from("manage-apply-action"))
                        .child({
                            let btn = Button::new("manage-apply-action").small();
                            let btn = if spec.destructive {
                                btn.danger()
                            } else {
                                btn.primary()
                            };
                            btn.label(apply_label).disabled(busy).on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.submit_manage_form(true, cx);
                                },
                            ))
                        }),
                );
        }
        if !spec.params.is_empty() {
            buttons = buttons.child(
                Button::new("manage-clear-form")
                    .small()
                    .ghost()
                    .label(self.tr("Clear"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        if let Some(form) = this.manage.form.as_mut() {
                            form.clear();
                        }
                        this.rebuild_manage_param_inputs(window, cx);
                        cx.notify();
                    })),
            );
        }

        card = card.child(buttons);
        if let Some(label) = running_label {
            card = card.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Running {label}…")),
                    )
                    .child(
                        Button::new("manage-form-cancel-action")
                            .small()
                            .outline()
                            .label(self.tr("Cancel"))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.cancel_running_manage_action(cx);
                            })),
                    ),
            );
        }
        card.into_any_element()
    }

    fn render_manage_result(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(run) = self.manage.last_run.clone() else {
            return div()
                .debug_selector(|| String::from("manage-result-empty"))
                .p_3()
                .rounded_md()
                .bg(cx.theme().group_box)
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Action results appear here as structured cards and tables.")
                .into_any_element();
        };

        let header = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(run.action_title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if run.outcome.is_err() {
                                cx.theme().danger
                            } else if run.is_dry_run() {
                                cx.theme().warning
                            } else {
                                cx.theme().success
                            })
                            .child(run.summary_line()),
                    ),
            );

        match &run.outcome {
            Err(err) => v_flex()
                .debug_selector(|| String::from("manage-result"))
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(cx.theme().group_box)
                .border_1()
                .border_color(cx.theme().danger)
                .child(header)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(format!("[{}] {}", err.code, err.message)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Next step: {}", err.next_step)),
                )
                .into_any_element(),
            Ok(value) => {
                let formatted = manage_view::format_result(value);
                let raw_json = formatted.raw_json.clone();
                let copied = self.manage.copied_notice;
                let is_dry = run.is_dry_run();
                let busy = self.manage.running_action.is_some();

                let mut card = v_flex()
                    .debug_selector(|| String::from("manage-result"))
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .bg(cx.theme().group_box)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(header)
                            .child(
                                Button::new("manage-copy-json")
                                    .small()
                                    .ghost()
                                    .label(if copied { "Copied JSON" } else { "Copy JSON" })
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            raw_json.clone(),
                                        ));
                                        this.manage.copied_notice = true;
                                        cx.notify();
                                    })),
                            ),
                    );

                if is_dry {
                    let apply_args = {
                        let mut args = run.arguments.clone();
                        if let Some(map) = args.as_object_mut() {
                            map.insert(String::from("apply"), json!(true));
                            if let Some(count) = run.planned_count {
                                map.entry(String::from("expect"))
                                    .or_insert_with(|| json!(count));
                            }
                        }
                        args
                    };
                    let apply_name = run.action_name.clone();
                    card = card.child(
                        h_flex()
                            .debug_selector(|| String::from("manage-dry-run-banner"))
                            .gap_2()
                            .p_2()
                            .rounded_md()
                            .bg(cx.theme().warning.opacity(0.14))
                            .border_l_2()
                            .border_color(cx.theme().warning)
                            .items_center()
                            .justify_between()
                            .child(div().flex_1().min_w(px(0.)).text_xs().child(
                                "Dry-run preview — nothing changed yet. Review below, then apply.",
                            ))
                            .child(
                                Button::new("manage-apply-from-preview")
                                    .small()
                                    .primary()
                                    .label("Apply Now")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.run_manage_action(
                                            &apply_name,
                                            apply_args.clone(),
                                            true,
                                            cx,
                                        );
                                    })),
                            ),
                    );
                }

                if !formatted.scalars.is_empty() {
                    let mut chips = h_flex().gap_2().flex_wrap();
                    for (k, v) in &formatted.scalars {
                        chips = chips.child(
                            v_flex()
                                .gap_0p5()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .bg(cx.theme().background)
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(labels::label(k)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(v.clone()),
                                ),
                        );
                    }
                    card = card.child(chips);
                }

                for table in &formatted.tables {
                    let mut tbl = v_flex()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(format!(
                                    "{} ({} rows{})",
                                    labels::label(&table.title),
                                    table.total_rows,
                                    if table.total_rows > table.rows.len() {
                                        format!(", showing {}", table.rows.len())
                                    } else {
                                        String::new()
                                    }
                                )),
                        );
                    let mut hdr = h_flex()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(cx.theme().border);
                    for col in &table.columns {
                        hdr = hdr.child(
                            div()
                                .flex_1()
                                .min_w(px(70.))
                                .truncate()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(cx.theme().muted_foreground)
                                .child(labels::label(col)),
                        );
                    }
                    tbl = tbl.child(hdr);
                    for (r_idx, row_vals) in table.rows.iter().enumerate() {
                        let mut r = h_flex().gap_2().py_0p5().px_1().rounded_sm();
                        if r_idx % 2 == 1 {
                            r = r.bg(cx.theme().secondary.opacity(0.35));
                        }
                        for cell in row_vals {
                            r = r.child(
                                div()
                                    .flex_1()
                                    .min_w(px(70.))
                                    .truncate()
                                    .text_xs()
                                    .child(cell.clone()),
                            );
                        }
                        tbl = tbl.child(r);
                    }
                    card = card.child(tbl);
                }

                for (title, items) in &formatted.lists {
                    card = card.child(
                        v_flex()
                            .gap_1()
                            .p_2()
                            .rounded_md()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("{} ({})", labels::label(title), items.len())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(items.join(" · ")),
                            ),
                    );
                }

                for (title, pairs) in &formatted.nested {
                    let mut block = v_flex()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(labels::label(title)),
                        );
                    for (k, v) in pairs {
                        block = block.child(
                            h_flex()
                                .gap_2()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(labels::label(k)),
                                )
                                .child(div().text_xs().child(v.clone())),
                        );
                    }
                    card = card.child(block);
                }

                card.into_any_element()
            }
        }
    }

    fn render_manage_history(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let runs: Vec<ActionRun> = self.manage.history.iter().take(12).cloned().collect();
        let mut card = v_flex()
            .debug_selector(|| String::from("manage-history"))
            .gap_1()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().group_box)
            .border_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Recent Actions ({})", self.manage.history.len())),
            );
        for run in runs {
            let run_clone = run.clone();
            let action_name = run.action_name.clone();
            let args = run.arguments.clone();
            let failed = run.outcome.is_err();
            card = card.child(
                h_flex()
                    .id(("manage-hist", run.id as usize))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|row| row.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.manage.last_run = Some(run_clone.clone());
                        this.select_manage_action(&action_name, Some(&args), false, window, cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(run.action_title.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_xs()
                            .text_color(if failed {
                                cx.theme().danger
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(run.summary_line()),
                    ),
            );
        }
        card.into_any_element()
    }
}

/// Produce a concise 1-sentence desktop UI summary from a verbose MCP tool description.
///
/// Strips parenthetical references to internal MCP tool names (e.g.
/// `(game_inbox_respond, game_trade_offer, ...)`) and keeps only the first concise sentence
/// capped around 160 characters. Callers attach the full description as a hover tooltip when
/// this summary differs from the original text.
fn concise_action_summary(desc: &str) -> String {
    const MAX_CHARS: usize = 160;

    let normalized = desc.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return String::new();
    }

    let stripped = strip_internal_tool_parens(&normalized);
    let sentence = first_sentence(&stripped);
    if sentence.chars().count() <= MAX_CHARS {
        return sentence.to_owned();
    }
    truncate_concise(sentence, MAX_CHARS)
}

fn contains_internal_tool_name(text: &str) -> bool {
    const PREFIXES: &[&str] = &["game_", "save_", "desktop_", "server_", "fm_"];
    for prefix in PREFIXES {
        let mut search = text;
        let mut offset = 0usize;
        while let Some(pos) = search.find(prefix) {
            let abs = offset + pos;
            let before_ok = abs == 0
                || text[..abs]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_');
            let after = abs + prefix.len();
            let after_ok = text[after..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase());
            if before_ok && after_ok {
                return true;
            }
            let step = pos + prefix.len();
            search = &search[step..];
            offset += step;
        }
    }
    false
}

fn strip_internal_tool_parens(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let mut depth = 1usize;
            let mut j = i + 1;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth == 0 && contains_internal_tool_name(&text[i + 1..j - 1]) {
                if out.ends_with(' ') {
                    out.pop();
                }
                i = j;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cleaned = String::with_capacity(collapsed.len());
    for ch in collapsed.chars() {
        if matches!(ch, '.' | ',' | ';' | ':') && cleaned.ends_with(' ') {
            cleaned.pop();
        }
        cleaned.push(ch);
    }
    cleaned
}

fn first_sentence(text: &str) -> &str {
    const ABBREVIATIONS: &[&str] = &["e.g", "i.e", "etc", "vs", "mr", "mrs", "dr", "no"];
    let mut depth = 0usize;
    for (idx, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => {
                let after = &text[idx + 1..];
                if let Some(next) = after.chars().next()
                    && !next.is_whitespace()
                {
                    continue;
                }
                let before = &text[..idx];
                if before.ends_with('.') {
                    continue;
                }
                let lower = before.to_ascii_lowercase();
                let is_abbrev = ABBREVIATIONS.iter().any(|abbr| {
                    lower.ends_with(abbr)
                        && lower[..lower.len() - abbr.len()]
                            .chars()
                            .next_back()
                            .is_none_or(|c| !c.is_ascii_alphabetic())
                });
                if is_abbrev {
                    continue;
                }
                return &text[..=idx];
            }
            _ => {}
        }
    }
    text
}

fn truncate_concise(text: &str, max_chars: usize) -> String {
    let end_byte = text
        .char_indices()
        .nth(max_chars)
        .map_or(text.len(), |(idx, _)| idx);
    let mut slice = &text[..end_byte];

    if let Some(space) = slice.rfind(char::is_whitespace)
        && space >= 20
    {
        slice = &slice[..space];
    }

    // Avoid leaving an unclosed parenthesis after word-boundary trimming.
    let mut depth = 0usize;
    let mut open_pos = None;
    for (idx, ch) in slice.char_indices() {
        match ch {
            '(' => {
                if depth == 0 {
                    open_pos = Some(idx);
                }
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    open_pos = None;
                }
            }
            _ => {}
        }
    }
    if let Some(pos) = open_pos
        && pos >= 30
    {
        slice = &slice[..pos];
    }

    fn trim_punct(s: &str) -> &str {
        s.trim_end_matches(|c: char| {
            c.is_whitespace() || matches!(c, ',' | ';' | ':' | '-' | '—' | '–' | '(')
        })
    }
    let mut trimmed = trim_punct(slice);
    const TRAILING_WORDS: &[&str] = &[
        " and", " or", " a", " an", " the", " of", " to", " for", " with", " in", " on",
    ];
    loop {
        let mut changed = false;
        if trimmed.len() > 40 {
            for word in TRAILING_WORDS {
                if let Some(rest) = trimmed.strip_suffix(word) {
                    trimmed = trim_punct(rest);
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }

    if trimmed.ends_with('.') || trimmed.ends_with('…') {
        trimmed.to_owned()
    } else {
        format!("{trimmed}…")
    }
}

#[cfg(test)]
mod summary_tests {
    use super::concise_action_summary;

    #[test]
    fn strips_internal_mcp_tool_parens_and_keeps_first_sentence() {
        let desc = "Attend and answer a live press conference on PressConferenceCard (opened via game_inbox_open_action with \"Ir à Conferência de Imprensa\"). Omit `choices` and `auto` to read the current question.";
        assert_eq!(
            concise_action_summary(desc),
            "Attend and answer a live press conference on PressConferenceCard."
        );
    }

    #[test]
    fn summarizes_advance_game_concisely_without_tool_list() {
        let desc = "Play the career forward without a click: press Continue, clear the inbox on the way (send the assistant to each press conference, then mark the rest read) and stop where the game needs a decision this tool does not take: a new message with options to choose. Returns next_step (game_inbox_respond, game_trade_offer).";
        let out = concise_action_summary(desc);
        assert!(out.chars().count() <= 165, "too long: {out}");
        assert!(!out.contains("game_inbox_respond"));
        assert!(!out.contains("game_trade_offer"));
        assert!(out.ends_with('…'));
        assert!(!out.ends_with("and…"));
    }

    #[test]
    fn preserves_short_descriptions_verbatim() {
        let desc = "Save the current career to disk.";
        assert_eq!(concise_action_summary(desc), desc);
    }
}
