//! Renders the window shell: the sidebar of saves, the main area and the shared table sizing.

use super::super::*;
use gpui_component::Selectable as _;

impl FmScoutr {
    /// The pixel height a virtual table gets. GPUI's table widget needs one, so it is measured:
    /// the pane holding the table is drawn in a region whose height and content are read back as
    /// they paint (see [`table_fit`]), which accounts for every filter row, error line, banner,
    /// wrap and interface scale above the table. Before the first measurement it falls back to
    /// an estimate of that chrome; the next frame corrects it.
    pub(crate) fn data_table_height(&self, window: &Window, player_filters: bool) -> gpui::Pixels {
        let viewport = f32::from(window.viewport_size().height);
        let height = self
            .table_fit
            .height(self.view, viewport)
            .unwrap_or_else(|| self.estimated_table_height(window, player_filters));
        self.table_fit.requested(height);
        px(height)
    }

    /// The first frame's guess, before the pane has been measured once.
    fn estimated_table_height(&self, window: &Window, player_filters: bool) -> f32 {
        let width = window.viewport_size().width;
        let filter_wrap = if player_filters {
            let narrow = if width < px(780.) {
                95.
            } else if width < px(1120.) {
                48.
            } else {
                0.
            };
            narrow + if self.show_ability_filters { 62. } else { 0. }
        } else {
            0.
        };
        let base = if player_filters { 402. } else { 362. };
        let import_panel = if self.import.is_some() { 145. } else { 0. };
        (f32::from(window.viewport_size().height) - (base + filter_wrap + import_panel))
            .max(table_fit::MIN_TABLE_HEIGHT)
    }

    /// Lay a table pane out in the room left below the tabs, and measure it as it paints. The
    /// region fills the column; the content inside it takes its natural height, so the two
    /// heights differ by exactly what the table must give up or may take.
    fn fit_table_pane(&self, body: AnyElement, window: &Window) -> AnyElement {
        let view = self.view;
        let viewport = f32::from(window.viewport_size().height);
        let region = self.table_fit.clone();
        let content = self.table_fit.clone();
        // A window too short for the chrome and the shortest table scrolls the pane rather than
        // cutting its bottom off; otherwise the content fits and there is nothing to scroll.
        div()
            .id("table-pane")
            .debug_selector(|| String::from("table-pane"))
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .child(
                gpui::canvas(
                    move |bounds, _, _| region.region(f32::from(bounds.size.height)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .debug_selector(|| String::from("table-pane-content"))
                    .relative()
                    .w_full()
                    .child(body)
                    .child(
                        gpui::canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _| {
                                if content.content(view, viewport, f32::from(bounds.size.height)) {
                                    window.on_next_frame(|window, _| window.refresh());
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let target = sidebar_width(window, self.sidebar_collapsed);
        // The GPUI headless test platform does not drive animation frames. Its layout
        // tests use the final width; the interpolation itself has deterministic tests.
        let (width, active) = self
            .sidebar_animation
            .width(target, Instant::now(), !cfg!(test));
        if active {
            window.request_animation_frame();
        }
        // The expanded content keeps its full layout width while the outer sidebar clips it.
        // Otherwise each frame rewraps career rows and makes the collapse feel like a snap.
        // Switch to the rail when the animated width becomes too narrow for those controls.
        let content = if width < 200. {
            self.render_collapsed_sidebar(cx)
        } else {
            self.render_expanded_sidebar(window, cx)
        };
        v_flex()
            .debug_selector(|| String::from("saves-sidebar"))
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(content)
            .into_any_element()
    }

    fn render_expanded_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected;
        let groups = saves_list::group_saves(&self.saves);
        let career_count = groups.len();
        let sidebar_width = sidebar_width(window, false);
        let mut blocks: Vec<AnyElement> = Vec::new();
        // Which of the list's children is the selected save, for keeping it in view.
        let mut selected_block = None;
        for (position, group) in groups.iter().enumerate() {
            let open = !self.collapsed.contains(&group.name);
            blocks.push(self.render_group_header(position, group, open, cx));
            if open {
                for index in &group.saves {
                    if selected == Some(*index) {
                        selected_block = Some(blocks.len());
                    }
                    let entry = &self.saves[*index];
                    blocks.push(self.render_save_row(
                        *index,
                        entry,
                        &group.name,
                        selected == Some(*index),
                        cx,
                    ));
                }
            }
        }
        let list: Vec<AnyElement> = if blocks.is_empty() {
            vec![
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if self.scanning {
                                "Finding saves…"
                            } else {
                                "No saves yet"
                            }),
                    )
                    // The main pane explains where Scoutr looked and how to choose a folder; the
                    // sidebar only says why its list is empty.
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if self.scanning {
                                "Checking your Football Manager save folders."
                            } else {
                                "New saves appear here automatically."
                            }),
                    )
                    .into_any_element(),
            ]
        } else {
            // Each block keeps its height: the column scrolls rather than squeezing rows.
            blocks
                .into_iter()
                .enumerate()
                .map(|(position, block)| {
                    div()
                        .flex_shrink_0()
                        .when(position > 0, |block| block.mt_1())
                        .child(block)
                        .into_any_element()
                })
                .collect()
        };
        // A resize or a new interface scale rewraps the rows above the selected save and moves
        // it while the scroll offset stays put; scroll just enough to bring it back into view.
        let layout = (
            f32::from(window.viewport_size().width),
            f32::from(window.viewport_size().height),
            f32::from(window.rem_size()),
        );
        // The scroll is asked for on this frame and the next: this frame measures against the
        // list's previous height, the next against the height the new size gave it.
        if self
            .sidebar_layout
            .replace(layout)
            .is_some_and(|before| before != layout)
        {
            self.sidebar_follow = 2;
        }
        if self.sidebar_follow > 0 {
            self.sidebar_follow -= 1;
            if let Some(block) = selected_block {
                self.sidebar_scroll.scroll_to_item(block);
            }
            if self.sidebar_follow > 0 {
                window.request_animation_frame();
            }
        }
        v_flex()
            .w(px(sidebar_width))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p_3()
            .bg(cx.theme().sidebar)
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .pb_3()
                    .border_b_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .min_w(px(0.))
                            .child(
                                div().p_2().rounded_md().bg(cx.theme().group_box).child(
                                    Icon::new(Glyph::FolderSearch)
                                        .with_size(gpui_component::Size::Large)
                                        .text_color(cx.theme().primary),
                                ),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w(px(0.))
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child("Scoutr"),
                                    )
                                    .when(sidebar_width > 220., |header| {
                                        header.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("Football Manager saves"),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                div()
                                    .debug_selector(|| String::from("refresh-saves"))
                                    .child(
                                        Button::new("refresh-saves")
                                            .ghost()
                                            .icon(Glyph::Refresh)
                                            .tooltip("Refresh saves")
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.refresh_saves(cx);
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| String::from("sidebar-toggle"))
                                    .child(
                                        Button::new("collapse-sidebar")
                                            .outline()
                                            .icon(if self.sidebar_collapsed {
                                                Glyph::PanelLeftOpen
                                            } else {
                                                Glyph::PanelLeftClose
                                            })
                                            .tooltip(if self.sidebar_collapsed {
                                                "Expand sidebar (Ctrl+B)"
                                            } else {
                                                "Collapse sidebar (Ctrl+B)"
                                            })
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.sidebar_collapsed =
                                                        !this.sidebar_collapsed;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child("Careers"),
                    )
                    .when_some(
                        saves_list::careers_count(career_count, self.saves.len()),
                        |row, count| {
                            row.child(
                                div()
                                    .debug_selector(|| String::from("careers-count"))
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(count),
                            )
                        },
                    ),
            )
            // The handle outlives the list, so folding the sidebar away and back keeps the place.
            .child(
                // The rows are the scrolled element's own children, so the handle knows where
                // each one is and can scroll the selected save into view.
                v_flex()
                    .id("saves")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .children(list),
            )
            .child(self.render_settings_access(cx))
            .into_any_element()
    }

    /// Reduced sidebar frees space for the table without discarding the selected career,
    /// expanded groups, current tab or filters. Its two destinations remain discoverable.
    fn render_collapsed_sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .w(px(60.))
            .h_full()
            .flex_shrink_0()
            .gap_2()
            .p_2()
            .items_center()
            .bg(cx.theme().sidebar)
            .child(
                div()
                    .debug_selector(|| String::from("sidebar-toggle"))
                    .child(
                        Button::new("expand-sidebar")
                            .outline()
                            .icon(if self.sidebar_collapsed {
                                Glyph::PanelLeftOpen
                            } else {
                                Glyph::PanelLeftClose
                            })
                            .tooltip(if self.sidebar_collapsed {
                                "Expand sidebar (Ctrl+B)"
                            } else {
                                "Collapse sidebar (Ctrl+B)"
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.sidebar_collapsed = !this.sidebar_collapsed;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new("show-save-list")
                    .ghost()
                    .icon(Glyph::FolderOpen)
                    .tooltip("Show careers and saves")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.sidebar_collapsed = false;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .debug_selector(|| String::from("settings-navigation"))
                    .child(
                        Button::new("sidebar-rail-settings")
                            .ghost()
                            .selected(self.show_settings)
                            .icon(Glyph::Settings)
                            .tooltip("Settings")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.show_settings = !this.show_settings;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// A career's heading: its name, what its saves are, and a click that folds them away.
    pub(crate) fn render_group_header(
        &self,
        position: usize,
        group: &Group,
        open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = group.name.clone();
        let heading =
            saves_list::group_heading_parts(group, &self.saves, &self.display_preferences);
        let marker = if open {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        };
        let toggled = name.clone();
        let shown = name.clone();
        v_flex()
            .id(("career", position))
            .debug_selector(move || format!("career-{name}"))
            .gap_0p5()
            .px_2()
            .pt_2()
            .pb_1()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if !this.collapsed.remove(&toggled) {
                    this.collapsed.insert(toggled.clone());
                }
                cx.notify();
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Icon::new(marker)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(shown),
                    ),
            )
            .child(
                whole_units(heading)
                    .text_xs()
                    .pl(px(16.))
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }

    pub(crate) fn render_save_row(
        &self,
        index: usize,
        entry: &SaveEntry,
        career: &str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = v_flex()
            .id(("save", index))
            .debug_selector(move || format!("save-{index}"))
            .gap_0p5()
            .px_2()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select(index, cx);
            }))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(Glyph::FileText)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    // Wrapped only between the pieces of the name — after a `-`, `_`, `.` or
                    // space — so a word and the extension stay whole; a piece too long for the
                    // sidebar is cut with an ellipsis, and the tooltip names the whole file.
                    .child({
                        let file = entry.file_name.clone();
                        h_flex()
                            .id(("save-name", index))
                            .flex_1()
                            .min_w(px(0.))
                            .flex_wrap()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .children(
                                saves_list::name_units(&saves_list::row_name(entry, career))
                                    .into_iter()
                                    .map(|unit| {
                                        div().min_w(px(0.)).whitespace_nowrap().truncate().child(
                                            // A trailing space would collapse at a line end.
                                            unit.replace(' ', "\u{a0}"),
                                        )
                                    }),
                            )
                            .tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(file.clone())
                                    .build(window, cx)
                            })
                    }),
            )
            .child(
                // Wrapped rather than cut: in a narrow sidebar the two facts are worth two
                // lines, and a truncated date reads as a different date.
                whole_units(saves_list::save_parts(entry, &self.display_preferences))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        if let Some(error) = &entry.error {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        if selected {
            row = row
                .bg(cx.theme().list_active)
                .border_l_1()
                .border_color(cx.theme().primary);
        }
        row.into_any_element()
    }

    pub(crate) fn render_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let content: AnyElement = if self.show_settings {
            self.render_settings(cx)
        } else {
            match self.selected_entry() {
            Some(entry) => {
                let entry = entry.clone();
                self.render_selected(entry, window, cx)
            }
            // The local feature: with no saves at all, offer a folder to search this session.
            None if !self.scanning && self.saves.is_empty() => self.render_empty_saves(cx),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .when_some(self.remove_message.as_ref(), |pane, message| {
                    pane.child(
                        div()
                            .debug_selector(|| String::from("remove-save-feedback"))
                            .text_sm()
                            .text_color(if message.is_err() {
                                cx.theme().danger
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(match message {
                                Ok(text) | Err(text) => text.clone(),
                            }),
                    )
                })
                .child(
                    div()
                        .text_2xl()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(if self.scanning {
                            "Finding your saves"
                        } else if self.saves.is_empty() {
                            "No saves found yet"
                        } else {
                            "Choose a save"
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(if self.scanning {
                            "Scoutr is checking the folders where Football Manager stores your saves."
                        } else if self.saves.is_empty() {
                            "Save a career in Football Manager to start exploring players, clubs and squads."
                        } else {
                            "Choose a save in the sidebar to explore its players, clubs and squad."
                        }),
                )
                .into_any_element(),
            }
        };
        v_flex()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .p_4()
            .gap_3()
            .child(content)
    }

    pub(crate) fn render_selected(
        &mut self,
        entry: SaveEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let identity: AnyElement = match &entry.info {
            Some(info) => self.render_identity(&entry, info, cx),
            None => v_flex()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(entry.name.clone()),
                )
                .child(
                    div().text_sm().text_color(cx.theme().danger).child(
                        entry
                            .error
                            .clone()
                            .unwrap_or_else(|| String::from("Unable to read this save")),
                    ),
                )
                .into_any_element(),
        };
        let header = h_flex()
            .w_full()
            .gap_3()
            .items_center()
            .justify_between()
            .child(div().flex_1().min_w(px(0.)).child(identity))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(self.render_import_action(cx))
                    .child(
                        div()
                            .debug_selector(|| String::from("remove-save-action"))
                            .child(
                                Button::new("remove-save")
                                    .ghost()
                                    .icon(Glyph::Trash)
                                    .label(if self.remove_running.is_some() {
                                        "Moving…"
                                    } else {
                                        "Remove"
                                    })
                                    .tooltip("Move this save to the system Trash")
                                    .disabled(
                                        self.remove_running.is_some()
                                            || self.import.is_some()
                                            || self.saves_pane.backup_action().running()
                                            || self.saves_pane.restore_action().running(),
                                    )
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.ask_remove_save(cx);
                                    })),
                            ),
                    ),
            );
        let mut content = v_flex().flex_1().min_h(px(0.)).gap_3().child(header);
        if let Some(message) = &self.remove_message {
            content = content.child(
                div()
                    .debug_selector(|| String::from("remove-save-feedback"))
                    .text_xs()
                    .text_color(if message.is_err() {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(match message {
                        Ok(text) | Err(text) => text.clone(),
                    }),
            );
        }
        if let Some(pending) = self
            .remove_pending
            .as_ref()
            .filter(|pending| pending.path == entry.path)
        {
            content = content.child(
                v_flex()
                    .debug_selector(|| String::from("remove-save-confirmation"))
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .border_1()
                    .border_color(cx.theme().warning)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("Move {} to Trash?", pending.file_name)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} · Only this .fm file will be moved. Imported snapshots and backups stay intact.",
                                pending.path.display()
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .debug_selector(|| String::from("remove-save-cancel"))
                                    .child(
                                        Button::new("cancel-remove-save")
                                            .small()
                                            .outline()
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.remove_pending = None;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| String::from("remove-save-confirm"))
                                    .child(
                                        Button::new("confirm-remove-save")
                                            .small()
                                            .danger()
                                            .icon(Glyph::Trash)
                                            .label("Move to Trash")
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.start_remove_save(cx);
                                            })),
                                    ),
                            ),
                    ),
            );
        }
        let import_here = self
            .import
            .as_ref()
            .is_some_and(|import| import.save == entry.path);
        if import_here {
            content = content.child(self.render_import(cx));
        }
        self.table_fit.begin();
        let body: AnyElement = match self.view {
            View::Players => {
                let body = self.render_players(window, cx);
                self.fit_table_pane(body, window)
            }
            View::Catalog(_) => {
                let body = self.render_catalog_view(window, cx);
                self.fit_table_pane(body, window)
            }
            View::Compare => self.render_compare(cx),
            View::Saves => self.render_saves(cx),
            View::Tables => self.render_tables(window, cx),
            View::Squad => self.render_squad(window, cx),
        };
        content
            .child(self.render_view_switcher(cx))
            .child(body)
            .into_any_element()
    }

    pub(crate) fn render_identity(
        &self,
        entry: &SaveEntry,
        info: &SaveInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = info
            .game_date
            .map(|date| self.display_preferences.game_date(date))
            .unwrap_or_else(|| String::from("date unreadable"));
        let snapshot = self.selected_snapshot();
        let mut identity = v_flex()
            .gap_1()
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(entry.name.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(entry.file_name.clone()),
            )
            .child(
                whole_units(vec![
                    format!("In-game: {date}"),
                    format!(
                        "Saved {}",
                        self.display_preferences.optional_timestamp(entry.modified)
                    ),
                    saves_view::bytes_label(entry.size_bytes),
                ])
                .debug_selector(|| String::from("identity-dates"))
                .text_xs()
                .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if snapshot.is_some() {
                        saves_list::catalog_line(
                            snapshot,
                            SystemTime::now(),
                            &self.display_preferences,
                        )
                    } else {
                        String::from("Not imported yet")
                    }),
            );
        // The one warning worth a line: this reader borrows another build's layouts. A build it
        // carries layouts for needs no line at all. Everything else about the read — the build,
        // the database version, how long it took, which tables are ported — is in the log.
        if !info.known_build {
            identity = identity.child(warning_notice(
                "compatibility-warning",
                "Compatibility mode · some values may differ from the game",
                cx,
            ));
        }
        // The save was written after the snapshot was imported, so the catalog holds an older
        // save than the file does. The import button below is the one that fixes it.
        if snapshot
            .and_then(|snapshot| saves_list::written_since_import(entry, snapshot))
            .is_some()
        {
            identity = identity.child(warning_notice(
                "outdated-warning",
                "New save data available. Update the catalog to see the latest changes.",
                cx,
            ));
        }
        identity.into_any_element()
    }

    pub(crate) fn render_import_action(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let imported = self.selected_snapshot_id();
        let importing = self.import.is_some();
        let readable = self
            .selected_entry()
            .is_some_and(|entry| entry.info.is_some());
        let outdated = self
            .selected_entry()
            .zip(self.selected_snapshot())
            .is_some_and(|(entry, snapshot)| {
                saves_list::written_since_import(entry, snapshot).is_some()
            });
        let label = if importing {
            "Importing…"
        } else if outdated {
            "Update data"
        } else if imported.is_some() {
            "Refresh data"
        } else {
            "Import save"
        };
        let button = if imported.is_some() && !outdated {
            Button::new("import").outline()
        } else {
            Button::new("import").primary()
        };
        button
            .icon(if imported.is_some() {
                Glyph::Refresh
            } else {
                Glyph::Download
            })
            .label(label)
            .disabled(importing || !readable || self.remove_running.is_some())
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.start_import(cx);
            }))
    }

    pub(crate) fn render_import(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(import) = &self.import else {
            return div().into_any_element();
        };
        let fraction = if import.total == 0 {
            0.0
        } else {
            import.completed as f32 / import.total as f32
        };
        let status: AnyElement = match &import.error {
            Some(error) => div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Import stopped: {error}"))
                .into_any_element(),
            None => div()
                .text_sm()
                .child(format!(
                    "{}/{} tables imported · {}",
                    import.completed,
                    import.total,
                    labels::label(&import.table)
                ))
                .into_any_element(),
        };
        v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Import"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Keep browsing while data imports"),
                    ),
            )
            .child(
                div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction.clamp(0.0, 1.0)))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    ),
            )
            .child(status)
            .child(
                div()
                    .id("import-lines")
                    .max_h(px(110.))
                    .overflow_y_scroll()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(import.lines.join("\n")),
            )
            .into_any_element()
    }

    /// Seven views with their original keyboard shortcuts. The active view is visually distinct.
    pub(crate) fn render_view_switcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Seven tabs do not fit one line in a narrow window, and a clipped tab is a tab a
        // reader cannot click, so the row wraps instead.
        let mut row = h_flex()
            .gap_1()
            .items_center()
            .flex_wrap()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for (index, view) in View::ALL.into_iter().enumerate() {
            let active = self.view == view;
            let icon = match view {
                View::Players => Glyph::Players,
                View::Catalog(CatalogView::Clubs) => Glyph::Building,
                View::Catalog(CatalogView::Staff) => Glyph::Person,
                View::Compare => Glyph::Compare,
                View::Saves => Glyph::Archive,
                View::Tables => Glyph::Table,
                View::Squad => Glyph::Squad,
            };
            // The showing table is filled, the others ghosted, which is the pair this
            // component styles as selected and unselected tabs.
            let button = if active {
                Button::new(view.slug()).small().compact().primary()
            } else {
                Button::new(view.slug()).small().compact().ghost()
            };
            row = row.child(
                div()
                    .debug_selector(move || format!("tab-{}", view.slug()))
                    .child(
                        button
                            .icon(icon)
                            .label(view.label())
                            .tooltip(format!("{} (Alt+{})", view.label(), index + 1))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.set_view(view, cx);
                            })),
                    ),
            );
        }
        row.into_any_element()
    }
}

/// A line of facts that wraps between them and never inside one: gpui breaks text at `/`, at
/// spaces and even at a no-break space, so a date such as `26/11/2026 23:43` would split across
/// two lines in a narrow sidebar. Each unit is its own unwrapped piece; the dot that separates it
/// from the one before travels with it.
pub(crate) fn whole_units(parts: Vec<String>) -> gpui::Div {
    h_flex()
        .flex_wrap()
        .children(parts.into_iter().enumerate().map(|(position, part)| {
            let text = if position == 0 {
                part
            } else {
                format!("\u{a0}\u{a0}·\u{a0}\u{a0}{part}")
            };
            div().whitespace_nowrap().child(text)
        }))
}

/// A warning under the identity. The text is drawn in the foreground colour on a warning-tinted
/// panel with a warning rule and icon: the theme's warning yellow is a fill and an accent, and as
/// text on the window background it is too faint to read in the light theme.
pub(crate) fn warning_notice(
    selector: &'static str,
    text: &'static str,
    cx: &Context<FmScoutr>,
) -> AnyElement {
    h_flex()
        .debug_selector(move || String::from(selector))
        .gap_2()
        .items_center()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(cx.theme().warning.opacity(0.14))
        .border_l_2()
        .border_color(cx.theme().warning)
        .child(
            Icon::new(Glyph::Info)
                .with_size(gpui_component::Size::Small)
                .text_color(cx.theme().warning_active),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_xs()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(text),
        )
        .into_any_element()
}
