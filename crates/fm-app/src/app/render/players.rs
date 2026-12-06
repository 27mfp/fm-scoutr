//! Renders the Players view: the filter bar, the player table and the profile drawer.

use super::super::*;

impl FmScoutr {
    pub(crate) fn render_players(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total = self.players.len();
        let visible = self.visible.len();
        let summary = match &self.players_state {
            LoadState::Ready => players_table::count_label(visible, total),
            _ => String::new(),
        };
        let status: AnyElement = if let Some(error) = &self.filter_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(error) = &self.shortlist_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(error) = &self.saved_filters_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(error) = &self.search_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if self.name_query_pending() {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Searching names…")
                .into_any_element()
        } else if let Some(export) = &self.export {
            div()
                .text_xs()
                .text_color(match export {
                    Ok(_) => cx.theme().muted_foreground,
                    Err(_) => cx.theme().danger,
                })
                .child(export.clone().unwrap_or_else(|error| error))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let body: AnyElement = match &self.players_state {
            LoadState::Empty => {
                let message = if self.selected_snapshot_id().is_some() {
                    "Reading the imported players…"
                } else {
                    "Import this save to browse its players."
                };
                div()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            }
            LoadState::Loading => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Loading players…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the players: {error}"))
                .into_any_element(),
            LoadState::Ready => self.render_table(window, cx),
        };
        let scroll_hint = self.table.as_ref().is_some_and(|table| {
            table
                .read(cx)
                .delegate()
                .overflows(table_available_width(window, self.sidebar_collapsed))
        });
        let summary = if scroll_hint {
            format!("{summary} · Scroll for columns · Click a row for profile")
        } else if matches!(self.players_state, LoadState::Ready) {
            format!("{summary} · Click a row for profile")
        } else {
            summary
        };
        let profile_popup = self
            .profile_drawer_shown()
            .then(|| self.render_player_profile(window, cx));
        let compare_popup = self
            .player_comparison
            .is_some()
            .then(|| self.render_player_comparison(window, cx));
        v_flex()
            .relative()
            .flex_1()
            .min_h(px(0.))
            // The drawer and the comparison cover this box; rows the table lays out below it
            // would otherwise show beneath them.
            .overflow_hidden()
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .flex_wrap()
                    .justify_between()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Players"),
                            )
                            .when(!summary.is_empty(), |heading| {
                                heading.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(summary),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .when_some(self.managed_club.as_ref(), |actions, (_, club)| {
                                let club = club.clone();
                                actions.child(
                                    div()
                                        .debug_selector(|| String::from("my-club-highlight"))
                                        .child(
                                            Button::new("toggle-my-club-highlight")
                                                .small()
                                                .outline()
                                                .icon(Glyph::Shield)
                                                .label(if self.highlight_my_club {
                                                    "My club · On"
                                                } else {
                                                    "My club · Off"
                                                })
                                                .tooltip(format!(
                                                    "Highlight players belonging to {club}"
                                                ))
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, _window, cx| {
                                                        this.highlight_my_club =
                                                            !this.highlight_my_club;
                                                        this.update_my_club_highlight(cx);
                                                    },
                                                )),
                                        ),
                                )
                            })
                            .child(
                                Button::new("export")
                                    .outline()
                                    .small()
                                    .label("Export CSV")
                                    .disabled(
                                        !matches!(self.players_state, LoadState::Ready)
                                            || self.visible.is_empty(),
                                    )
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.export_csv(cx);
                                    })),
                            ),
                    ),
            )
            .child(self.render_filter_bar(cx))
            .child(status)
            .child(body)
            .when_some(profile_popup, |pane, popup| pane.child(popup))
            .when_some(compare_popup, |pane, popup| pane.child(popup))
            .into_any_element()
    }

    /// Whether the profile drawer is drawn. The comparison covers it: the drawer is not drawn
    /// beneath it, so a tooltip of the drawer's Compare button cannot outlive the click that
    /// opened the comparison. Its state stays, and closing the comparison returns to it.
    pub(crate) fn profile_drawer_shown(&self) -> bool {
        self.player_comparison.is_none()
            && self
                .player_profile
                .as_ref()
                .is_some_and(|profile| self.selected_snapshot_id() == Some(profile.save_id))
    }

    pub(crate) fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let inputs = &self.inputs;
        let texts = inputs.texts(cx);
        let abilities_active = texts[3..7].iter().filter(|text| !text.is_empty()).count();
        let more_active = texts[7..13].iter().filter(|text| !text.is_empty()).count();
        let show_abilities = self.show_ability_filters;
        let show_more = self.show_more_filters;
        let show_saved = self.show_saved_filters;
        let show_columns = self.show_column_picker;
        let columns_label = self.tr("Columns");
        let my_club_filter = self.my_club_filter;
        let same_gender_filter = self.same_gender_filter;
        let managed_club_gender = self.managed_club_gender();
        let shortlist_filter = self.shortlist_filter;
        let has_managed_club = self.managed_club.is_some();
        let mut bar = v_flex().gap_2().child(
            h_flex()
                .flex_wrap()
                .gap_2()
                .items_end()
                .child(labeled_input("Search by name", &inputs.search, 210., cx))
                .child(labeled_input("Club", &inputs.club, 190., cx))
                .child(labeled_input("Position", &inputs.position, 120., cx))
                // The toggles wrap as one group, so a narrow window moves them to a line of their
                // own together instead of leaving one stranded beside the inputs.
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .when(has_managed_club, |row| {
                            row.child(
                                div()
                                    .debug_selector(|| String::from("my-club-filter"))
                                    .child({
                                        let button = Button::new("toggle-my-club-filter")
                                            .small()
                                            .icon(Glyph::Shield)
                                            .label("My club only");
                                        let button = if my_club_filter {
                                            button.primary()
                                        } else {
                                            button.outline()
                                        };
                                        button
                                            .tooltip(
                                                "Keep only players at the club your manager runs",
                                            )
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.my_club_filter = !this.my_club_filter;
                                                this.refilter(cx);
                                            }))
                                    }),
                            )
                        })
                        .when_some(managed_club_gender, |row, gender| {
                            let (label, tooltip) = if gender == 1 {
                                (
                                    "Women only",
                                    "Hide players at men's clubs (free agents stay visible)",
                                )
                            } else {
                                (
                                    "Men only",
                                    "Hide players at women's clubs (free agents stay visible)",
                                )
                            };
                            row.child(
                                div()
                                    .debug_selector(|| String::from("gender-filter"))
                                    .child({
                                        let button = Button::new("toggle-gender-filter")
                                            .small()
                                            .label(label);
                                        let button = if same_gender_filter {
                                            button.primary()
                                        } else {
                                            button.outline()
                                        };
                                        button.tooltip(tooltip).on_click(cx.listener(
                                            |this, _: &ClickEvent, _, cx| {
                                                this.same_gender_filter = !this.same_gender_filter;
                                                this.refilter(cx);
                                            },
                                        ))
                                    }),
                            )
                        })
                        .child(
                            div()
                                .debug_selector(|| String::from("shortlist-filter"))
                                .child({
                                    let button = Button::new("toggle-shortlist-filter")
                                        .small()
                                        .icon(Glyph::Star)
                                        .label("Shortlist only");
                                    let button = if shortlist_filter {
                                        button.primary()
                                    } else {
                                        button.outline()
                                    };
                                    button
                                        .tooltip("Keep only the players starred in this career")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.shortlist_filter = !this.shortlist_filter;
                                            this.refilter(cx);
                                        }))
                                }),
                        )
                        .child(
                            div()
                                .debug_selector(|| String::from("shortlist-sync-live"))
                                .child(
                                    Button::new("sync-shortlist-live")
                                        .small()
                                        .outline()
                                        .icon(Glyph::Refresh)
                                        .label(if self.shortlist_sync_running {
                                            "Syncing…"
                                        } else {
                                            "Sync from Live Game"
                                        })
                                        .disabled(self.shortlist_sync_running)
                                        .tooltip(
                                            "Import shortlisted players from the running Football Manager session",
                                        )
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.start_shortlist_import_from_game(cx);
                                        })),
                                ),
                        )
                        .child(filter_group_toggle(
                            "ability-filter-toggle",
                            "Ability filters",
                            Glyph::SlidersHorizontal,
                            show_abilities,
                            ToggleCount::Active(abilities_active),
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_ability_filters = !this.show_ability_filters;
                                cx.notify();
                            }),
                        ))
                        .child(filter_group_toggle(
                            "more-filter-toggle",
                            "More filters",
                            Glyph::Filter,
                            show_more,
                            ToggleCount::Active(more_active),
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_more_filters = !this.show_more_filters;
                                cx.notify();
                            }),
                        ))
                        .child(filter_group_toggle(
                            "saved-filter-toggle",
                            "Saved filters",
                            Glyph::Filter,
                            show_saved,
                            ToggleCount::Saved(self.saved_filters.filters.len()),
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_saved_filters = !this.show_saved_filters;
                                cx.notify();
                            }),
                        ))
                        .child({
                            use gpui_component::Selectable as _;
                            div()
                                .debug_selector(|| String::from("players-columns-toggle"))
                                .child(
                                    Button::new("players-columns-toggle")
                                        .small()
                                        .outline()
                                        .icon(Glyph::Columns)
                                        .label(columns_label)
                                        .selected(show_columns)
                                        .tooltip("Choose optional columns for the Players table")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.show_column_picker = !this.show_column_picker;
                                            cx.notify();
                                        })),
                                )
                        })
                        .child(
                            div()
                                .debug_selector(|| String::from("clear-player-filters"))
                                .child(
                                    Button::new("clear-player-filters")
                                        .small()
                                        .ghost()
                                        .label("Clear filters")
                                        .disabled(
                                            texts.iter().all(|text| text.is_empty())
                                                && !my_club_filter
                                                && !shortlist_filter,
                                        )
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                for input in this.inputs.states() {
                                                    input.update(cx, |state, cx| {
                                                        state.set_value("", window, cx);
                                                    });
                                                }
                                                this.my_club_filter = false;
                                                this.shortlist_filter = false;
                                                this.refilter(cx);
                                            },
                                        )),
                                ),
                        ),
                ),
        );
        if show_columns {
            let mut row = h_flex()
                .debug_selector(|| String::from("players-columns-bar"))
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Columns:"),
                );
            for (index, &key) in preferences::OPTIONAL_PLAYER_COLUMNS.iter().enumerate() {
                let active = self
                    .display_preferences
                    .player_columns
                    .iter()
                    .any(|col| col == key);
                let label = players_table::optional_column_label(key);
                let button = Button::new(("player-column-chip", index))
                    .small()
                    .label(if active {
                        format!("✓ {label}")
                    } else {
                        label.to_owned()
                    });
                let button = if active {
                    button.primary()
                } else {
                    button.outline()
                };
                row = row.child(
                    div()
                        .debug_selector(move || format!("player-column-{key}"))
                        .child(button.on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                this.toggle_player_column(key, cx);
                            },
                        ))),
                );
            }
            bar = bar.child(row);
        }
        if show_saved {
            bar = bar.child(self.render_saved_filters(cx));
        }
        if show_abilities {
            bar = bar.child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_end()
                            .child(labeled_input("CA min", &inputs.ca_min, 64., cx))
                            .child(labeled_input("CA max", &inputs.ca_max, 64., cx)),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_end()
                            .child(labeled_input("PA min", &inputs.pa_min, 64., cx))
                            .child(labeled_input("PA max", &inputs.pa_max, 64., cx)),
                    ),
            );
        }
        if show_more {
            bar = bar.child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_end()
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_end()
                                    .child(labeled_input("Age min", &inputs.age_min, 64., cx))
                                    .child(labeled_input("Age max", &inputs.age_max, 64., cx)),
                            )
                            .child(labeled_input("Max wage (raw)", &inputs.wage_max, 110., cx))
                            .child(labeled_input(
                                "Contract ends before",
                                &inputs.contract_before,
                                190.,
                                cx,
                            ))
                            .child(labeled_input(
                                "Max value (raw)",
                                &inputs.value_max,
                                110.,
                                cx,
                            ))
                            .child(labeled_input(
                                "Min familiarity",
                                &inputs.familiarity_min,
                                90.,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "Familiarity applies with a position filter (1–20). \
                             Wage and value are raw save units.",
                            ),
                    ),
            );
        }
        if let Some(sync_status) = &self.shortlist_sync_status {
            let (color, message) = match sync_status {
                Ok(msg) => (cx.theme().success, msg.clone()),
                Err(err) => (cx.theme().danger, err.clone()),
            };
            bar = bar.child(
                div()
                    .debug_selector(|| String::from("shortlist-sync-status"))
                    .text_xs()
                    .text_color(color)
                    .child(message),
            );
        }
        bar.into_any_element()
    }

    /// The saved-filter group: a name and Save for the filter as it stands, then one chip per
    /// saved filter that applies it, with a button beside it that deletes it.
    fn render_saved_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let name_empty = self.saved_filter_name.read(cx).value().trim().is_empty();
        let mut row = h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .debug_selector(|| String::from("saved-filter-name"))
                    .child(gpui_component::input::Input::new(&self.saved_filter_name).w(px(180.))),
            )
            .child(
                div()
                    .debug_selector(|| String::from("save-player-filter"))
                    .child(
                        Button::new("save-player-filter")
                            .small()
                            .outline()
                            .label("Save filter")
                            .tooltip("Keep the filters and toggles as they stand under this name")
                            .disabled(name_empty)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.save_current_filter(window, cx);
                            })),
                    ),
            );
        if self.saved_filters.filters.is_empty() {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("No saved filters yet."),
            );
        }
        for (index, saved) in self.saved_filters.filters.iter().enumerate() {
            let apply = saved.name.clone();
            let delete = saved.name.clone();
            row = row.child(
                h_flex()
                    .debug_selector(move || format!("saved-filter-{index}"))
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .debug_selector(move || format!("apply-saved-filter-{index}"))
                            .child(
                                Button::new(("apply-saved-filter", index))
                                    .small()
                                    .ghost()
                                    .label(saved.name.clone())
                                    .tooltip("Apply this saved filter")
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.apply_saved_filter(&apply, window, cx);
                                        },
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("delete-saved-filter-{index}"))
                            .child(
                                Button::new(("delete-saved-filter", index))
                                    .small()
                                    .ghost()
                                    .icon(Glyph::Trash)
                                    .tooltip("Delete this saved filter")
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.delete_saved_filter(&delete, cx);
                                    })),
                            ),
                    ),
            );
        }
        row.into_any_element()
    }

    pub(crate) fn render_table(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if self.players.is_empty() {
                "This snapshot contains no players."
            } else if self.search_error.is_some() || self.filter_error.is_some() {
                "Check the search or filter error above."
            } else {
                "No players match these filters. Try changing or clearing the filters."
            })
            .into_any_element();
        if !self.visible.is_empty() {
            if self.table.is_none() {
                let players = self.players.clone();
                let visible = self.visible.clone();
                let graphics = self.graphics.clone();
                let sidebar_collapsed = self.sidebar_collapsed;
                let highlight_club_uid = self
                    .managed_club
                    .as_ref()
                    .filter(|_| self.highlight_my_club)
                    .map(|(uid, _)| *uid);
                let enabled_optional = self.display_preferences.player_columns.clone();
                let nations = self.nations_map.clone();
                let preferences = self.display_preferences.clone();
                let save_year = self
                    .selected_entry()
                    .and_then(|entry| entry.info.as_ref())
                    .and_then(|info| info.game_date)
                    .map(|date| date.year as i32)
                    .or_else(|| {
                        self.selected_snapshot()
                            .and_then(|snapshot| snapshot.game_date.as_deref())
                            .and_then(|date| date.get(0..4))
                            .and_then(|year| year.parse::<i32>().ok())
                    });
                let table = cx.new(|cx| {
                    players_table::state_with_columns(
                        players,
                        visible,
                        graphics,
                        sidebar_collapsed,
                        highlight_club_uid,
                        &enabled_optional,
                        nations,
                        preferences,
                        save_year,
                        window,
                        cx,
                    )
                });
                self.player_table_subscription =
                    Some(cx.subscribe(&table, |this, table, event: &TableEvent, cx| {
                        if let TableEvent::ColumnWidthsChanged(_) = event {
                            table.update(cx, |state, _| state.delegate_mut().resized_by_hand());
                            return;
                        }
                        if let TableEvent::SelectRow(index) = event {
                            let player = table
                                .read(cx)
                                .delegate()
                                .row_at(*index)
                                .map(|(ordinal, row)| (ordinal, row.clone()));
                            if let Some((ordinal, player)) = player {
                                table.update(cx, |state, _| {
                                    state.delegate_mut().select_uid(player.uid);
                                });
                                this.open_player_profile(ordinal, player, cx);
                            }
                        }
                    }));
                self.table = Some(table);
                self.show_shortlist_in_table(cx);
            }
            let table = self
                .table
                .clone()
                .expect("the player table state was just created");
            let available = table_available_width(window, self.sidebar_collapsed);
            table.update(cx, |state, cx| {
                if state.delegate_mut().fit_to(available) {
                    state.refresh(cx);
                }
            });
            let height = self.data_table_height(window, true);
            // The table's scrollbars paint on a layer of their own, above an overlay drawn over
            // the table; while the drawer or the comparison covers it, they are not drawn.
            let covered = self.player_comparison.is_some() || self.player_profile.is_some();
            body = v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(
                    div().h(height).w_full().child(
                        Table::new(&table)
                            .large()
                            // Striped by the delegate, without the component's filler rows.
                            .stripe(false)
                            .bordered(false)
                            .scrollbar_visible(!covered, !covered),
                    ),
                )
                .into_any_element();
        }
        div().flex_1().min_h(px(0.)).child(body).into_any_element()
    }
}

/// A button that folds a group of filters away. Its words never change: a chevron and the
/// selected style say the group is open, and a count says how many of its fields hold a value while it is
/// folded away.
/// What a filter group's toggle counts: filters in force, or filters kept under a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToggleCount {
    Active(usize),
    Saved(usize),
}

/// A filter group toggle's label. The label never changes with the open state; an active count
/// reads `More filters · 2`, and a saved count is worded so it is not mistaken for one in force.
pub(crate) fn filter_toggle_label(label: &str, count: ToggleCount) -> String {
    match count {
        ToggleCount::Active(0) | ToggleCount::Saved(0) => String::from(label),
        ToggleCount::Active(active) => format!("{label} · {active}"),
        ToggleCount::Saved(saved) => format!("{label} ({saved} saved)"),
    }
}

fn filter_group_toggle(
    selector: &'static str,
    label: &'static str,
    icon: Glyph,
    expanded: bool,
    count: ToggleCount,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    use gpui_component::Selectable as _;
    let label = filter_toggle_label(label, count);
    div()
        .debug_selector(move || String::from(selector))
        .child(
            Button::new(selector)
                .small()
                .outline()
                .icon(if expanded { Glyph::ChevronDown } else { icon })
                .label(label)
                .selected(expanded)
                .on_click(on_click),
        )
        .into_any_element()
}
