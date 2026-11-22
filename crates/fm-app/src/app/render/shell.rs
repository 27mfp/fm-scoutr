use super::super::*;

impl FmScout {
    pub(crate) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let groups = saves_list::group_saves(&self.saves);
        let mut blocks: Vec<AnyElement> = Vec::new();
        for (position, group) in groups.iter().enumerate() {
            let open = !self.collapsed.contains(&group.name);
            blocks.push(self.render_group_header(position, group, open, cx));
            if open {
                for index in &group.saves {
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
        let list: AnyElement = if blocks.is_empty() && self.scanning {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading saves…")
                .into_any_element()
        } else {
            v_flex().gap_1().children(blocks).into_any_element()
        };
        v_flex()
            .w(px(340.))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p_3()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("fm-scout"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Football Manager saves and their catalog"),
                    ),
            )
            .child(
                div()
                    .id("saves")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(self.render_catalog_state(cx))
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
        let heading = saves_list::group_heading(group, &self.saves);
        let marker = if open { "▾" } else { "▸" };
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
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(marker),
                    )
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(shown),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .pl(px(16.))
                    .text_color(cx.theme().muted_foreground)
                    .child(heading),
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
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select(index, cx);
            }))
            .child(
                div()
                    .text_sm()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(saves_list::row_name(entry, career)),
            )
            .child(
                // Wrapped rather than cut: in a narrow sidebar the two facts are worth two
                // lines, and a truncated date reads as a different date.
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_list::save_line(entry)),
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
            row = row.bg(cx.theme().list_active);
        }
        row.into_any_element()
    }

    pub(crate) fn render_catalog_state(&self, cx: &Context<Self>) -> AnyElement {
        let status: AnyElement = if let Some(error) = &self.catalog_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else {
            // The identity above already says whether this save is imported and how old that
            // snapshot is; the footer is where the catalog itself is named, and nowhere else.
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(self.catalog_path.display().to_string())
                .into_any_element()
        };
        v_flex()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Catalog"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.catalog_path.display().to_string()),
            )
            .child(status)
            .into_any_element()
    }

    pub(crate) fn render_main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.selected_entry() {
            Some(entry) => {
                let entry = entry.clone();
                self.render_selected(entry, window, cx)
            }
            None if !self.scanning && self.saves.is_empty() => self.render_empty_saves(cx),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Select a save on the left.")
                .into_any_element(),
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
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(entry.error.clone().unwrap_or_else(|| String::from("unreadable"))),
                )
                .into_any_element(),
        };
        let mut content = v_flex().flex_1().min_h(px(0.)).gap_3().child(identity);
        if let Some(import) = self.import.as_ref().filter(|import| import.save == entry.path) {
            content = content.child(self.render_import(import, cx));
        }
        let body: AnyElement = match self.view {
            View::Players => self.render_players(window, cx),
            View::Catalog(_) => self.render_catalog_view(window, cx),
            View::Compare => self.render_compare(cx),
            View::Saves => self.render_saves(cx),
            View::Tables => self.render_tables(window, cx),
            View::Squad => self.render_squad(window, cx),
        };
        content
            .child(self.render_import_action(cx))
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
            .map(|date| date.to_string())
            .unwrap_or_else(|| String::from("date unreadable"));
        let snapshot = self.selected_snapshot();
        let mut identity = v_flex()
            .gap_1()
            .child(
                div()
                    .text_2xl()
                    .truncate()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(entry.name.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{}  ·  {}  ·  saved {}",
                        date,
                        saves_view::bytes_label(entry.size_bytes),
                        saves::last_saved_label(entry.modified)
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_list::catalog_line(snapshot, SystemTime::now())),
            );
        // The one warning worth a line: this reader borrows another build's layouts. A build it
        // carries layouts for needs no line at all. Everything else about the read — the build,
        // the database version, how long it took, which tables are ported — is in the log.
        if !info.known_build {
            identity = identity.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("build {}  ·  layouts borrowed", info.build)),
            );
        }
        // The save was written after the snapshot was imported, so the catalog holds an older
        // save than the file does. The import button below is the one that fixes it.
        if let Some(written) =
            snapshot.and_then(|snapshot| saves_list::written_since_import(entry, snapshot))
        {
            identity = identity.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().warning)
                    .child(written.line()),
            );
        }
        identity.into_any_element()
    }

    pub(crate) fn render_import_action(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let imported = self.selected_snapshot_id();
        let importing = self.import_running();
        let label = match self.import.as_ref().filter(|_| importing) {
            Some(import) if self.selected_entry().is_some_and(|entry| entry.path == import.save) => {
                "Importing…"
            }
            Some(_) => "Import in progress",
            None if imported.is_some() => "Re-import",
            None => "Import",
        };
        Button::new("import")
            .outline()
            .label(label)
            .disabled(importing)
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.start_import(cx);
            }))
    }

    fn render_import(&self, import: &ImportState, cx: &Context<Self>) -> AnyElement {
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
                    "{}/{} tables  ·  {}  ·  {} rows in the last table",
                    import.completed, import.total, import.table, import.rows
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
                            .child("read from the save, committed with the snapshot"),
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
                            .w(relative(fraction.clamp(0.02, 1.0)))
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

    /// The five tabs, as tabs. The players view is the one the app opened on, and every view
    /// reads the snapshot the selected save was imported as, but the Saves tab, which acts on
    /// the save itself.
    pub(crate) fn render_view_switcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Seven tabs do not fit one line in a narrow window, and a clipped tab is a tab a
        // reader cannot click, so the row wraps instead.
        let mut row = h_flex().gap_1().items_center().flex_wrap();
        for view in View::ALL {
            let active = self.view == view;
            // The showing table is filled, the others ghosted, which is the pair this
            // component styles as selected and unselected tabs.
            let button = if active {
                Button::new(view.slug()).small().primary()
            } else {
                Button::new(view.slug()).small().ghost()
            };
            row = row.child(
                div().debug_selector(move || format!("tab-{}", view.slug())).child(
                    button.label(view.label()).on_click(cx.listener(
                        move |this, _: &ClickEvent, _window, cx| {
                            this.set_view(view, cx);
                        },
                    )),
                ),
            );
        }
        row.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Alt+1-7 switch tabs"),
        )
        .into_any_element()
    }
}
