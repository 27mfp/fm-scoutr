//! Renders the Tables view: the season picker and the decoded table rows.

use super::super::*;

impl FmScoutr {
    pub(crate) fn render_tables(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_component::Selectable as _;
        let table = self.tables.table();
        let reading = self.tables.is_reading();
        let summary = match self.tables.state() {
            TableState::Ready { data } => data.summary_text(),
            // The body says what is being read; the summary line waits for the read's own.
            TableState::Reading { .. } | TableState::Idle | TableState::Failed { .. } => {
                String::new()
            }
        };
        let open = self.tables.picker_open();
        let mut picker = v_flex()
            .w_full()
            .min_w(px(0.))
            .debug_selector(|| String::from("tables-picker"))
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(labels::label(table)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} tables available",
                                fm_core::tables::IMPLEMENTED.len()
                            )),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("tables-picker-toggle"))
                            .child(
                                // One label in both states, like the Players filter toggles:
                                // the chevron and the selected style say whether it is open.
                                Button::new("toggle-table-picker")
                                    .outline()
                                    .small()
                                    .icon(if open {
                                        Glyph::ChevronDown
                                    } else {
                                        Glyph::ChevronRight
                                    })
                                    .label(tables_view::PICKER_LABEL)
                                    .selected(open)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.tables.toggle_picker();
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        if open {
            let mut grid = h_flex().w_full().min_w(px(0.)).gap_1().flex_wrap();
            for (index, &name) in fm_core::tables::IMPLEMENTED.iter().enumerate() {
                let button = if name == table {
                    Button::new(("pick-table", index)).small().primary()
                } else {
                    Button::new(("pick-table", index)).small().ghost()
                };
                grid = grid.child(
                    div().debug_selector(move || format!("table-{name}")).child(
                        button
                            .label(labels::label(name))
                            .disabled(reading)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.pick_table(name, cx);
                            })),
                    ),
                );
            }
            picker = picker.child(
                div()
                    .id("table-picker-grid")
                    .w_full()
                    .min_w(px(0.))
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .p_2()
                    .child(grid),
            );
        }
        // Only the one table whose rows carry a season gets a season row: for the other thirty
        // a picker would be a control that changes nothing.
        let season_picker =
            (table == tables_view::SEASON_TABLE).then(|| self.render_season_picker(reading, cx));
        let body: AnyElement = match self.tables.state() {
            TableState::Idle => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("No {table} rows read from this save yet."))
                .into_any_element(),
            TableState::Reading { table } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!(
                    "Reading {} from the save file…",
                    labels::label(table)
                ))
                .into_any_element(),
            TableState::Failed { error, .. } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Table read stopped: {error}"))
                .into_any_element(),
            TableState::Ready { data } => self.render_table_rows(window, data.clone(), cx),
        };
        v_flex()
            .debug_selector(|| String::from("tables-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Tables"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child("Read directly from the save file"),
                    ),
            )
            .child(picker)
            .when_some(season_picker, |pane, row| pane.child(row))
            .when(!summary.is_empty(), |pane| {
                pane.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(summary),
                )
            })
            .child(body)
            .into_any_element()
    }

    /// The history table's season picker: the save's own in-game year first, then every season
    /// the table holds, newest first, then all of them at once. A click re-reads the table with
    /// that season, which the summary line above the list then says.
    pub(crate) fn render_season_picker(&self, reading: bool, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.tables.season();
        let own = self.tables.save_year();
        let mut choices: Vec<Option<u16>> = Vec::new();
        if let Some(year) = own {
            choices.push(Some(year));
        }
        for &year in self.tables.seasons().unwrap_or_default() {
            if Some(year) != own {
                choices.push(Some(year));
            }
        }
        // Every season at once, after the years a reader might pick instead.
        choices.push(None);
        let mut row = h_flex()
            .debug_selector(|| String::from("season-picker"))
            .gap_1()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Season"),
            );
        for (index, choice) in choices.into_iter().enumerate() {
            let selector = match choice {
                Some(year) => format!("season-{year}"),
                None => String::from("season-all"),
            };
            let label = match choice {
                Some(year) => year.to_string(),
                None => String::from(tables_view::ALL_SEASONS),
            };
            // As with the table picker, every season button is disabled while a read runs
            // rather than queueing reads behind each other.
            let button = if choice == picked {
                Button::new(("pick-season", index)).small().primary()
            } else {
                Button::new(("pick-season", index)).small().ghost()
            };
            row = row.child(div().debug_selector(move || selector.clone()).child(
                button.label(label).disabled(reading).on_click(cx.listener(
                    move |this, _: &ClickEvent, _window, cx| {
                        this.pick_season(choice, cx);
                    },
                )),
            ));
        }
        row.into_any_element()
    }

    /// One table's rows, numbered with their leading fields, and the detail of the row that was
    /// clicked: every field it holds, in the JSON's own order.
    pub(crate) fn render_table_rows(
        &self,
        _window: &mut Window,
        data: Rc<tables_view::TableData>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if data.rows.is_empty() {
            // A table read with a season can be empty of that season and full of others, so the
            // line names the season it was read with rather than the whole save.
            let table = self.tables.table();
            let message = match self.tables.season() {
                Some(year) => {
                    format!(
                        "{table} holds no rows for season {year}; the summary above is the read."
                    )
                }
                None => format!(
                    "{table} holds no rows in this save; the summary above is the whole read."
                ),
            };
            return div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(message)
                .into_any_element();
        }
        let selected = self.tables.selected();
        // The list has no columns to click, so its header row is the fields its lines lead
        // with: a click orders the rows by one of them, the same click the other tables take.
        let fields = data.headers();
        let sort = self.tables.sort();
        // The first 52px belong to the row numbers below, and every field has the width of its
        // column in both the header and the rows, so a value stands under its own name.
        let mut headers = h_flex()
            .gap_2()
            .items_center()
            .px_2()
            .py_1()
            .child(div().w(px(52.)).flex_shrink_0());
        for (column, field) in fields.iter().enumerate() {
            let heading = sort.heading(column, &labels::label(field));
            let width = data.widths.get(column).copied().unwrap_or(80.);
            headers = headers.child(
                div()
                    .id(("table-sort", column))
                    .debug_selector(move || format!("table-sort-{column}"))
                    .w(px(width))
                    .flex_shrink_0()
                    .text_xs()
                    .truncate()
                    .cursor_pointer()
                    .text_color(cx.theme().muted_foreground)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.sort_table_rows(column, cx);
                    }))
                    .child(heading),
            );
        }
        let mut list = v_flex().gap_0p5().p_1();
        for position in self.tables.order(&data) {
            let row = &data.rows[position];
            let index = row.index;
            let open = selected == Some(index);
            let mut cells = h_flex().gap_2().items_center().child(
                div()
                    .text_xs()
                    .w(px(52.))
                    .flex_shrink_0()
                    .text_color(cx.theme().muted_foreground)
                    .child((row.index + 1).to_string()),
            );
            match data.cells.get(position).filter(|_| row.note.is_none()) {
                Some(values) if !fields.is_empty() => {
                    for (column, value) in values.iter().enumerate() {
                        let width = data.widths.get(column).copied().unwrap_or(80.);
                        cells = cells.child(
                            div()
                                .text_xs()
                                .w(px(width))
                                .flex_shrink_0()
                                .truncate()
                                .child(value.clone()),
                        );
                    }
                }
                _ => {
                    cells = cells.child(
                        div()
                            .text_xs()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(row.line.clone()),
                    );
                }
            }
            let mut line = v_flex()
                .id(("table-row", index))
                .gap_0p5()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_table_row(index, cx);
                }))
                .child(cells);
            if let Some(note) = &row.note {
                line = line.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .child(note.clone()),
                );
            }
            if open {
                line = line.bg(cx.theme().list_active);
            }
            list = list.child(line);
        }
        let cap = tables_view::cap_note(data.rows.len(), tables_view::ROW_CAP, data.counted());
        let detail: AnyElement = match selected.and_then(|index| data.row(index)) {
            None => div()
                .p_3()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Click a row to see every field it holds.")
                .into_any_element(),
            Some(row) => {
                let mut detail = v_flex().gap_0p5().p_2().child(
                    div()
                        .text_xs()
                        .pb_1()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("row {} of {}", row.index + 1, data.rows.len())),
                );
                if let Some(note) = &row.note {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(note.clone()),
                    );
                }
                // One level of nesting is one indent, so a club's fields read as the club's.
                for field in &row.fields {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .pl(px(tables_view::INDENT * field.depth as f32))
                            .child(field.text.clone()),
                    );
                }
                if let Some(raw) = &row.raw {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(raw.clone()),
                    );
                }
                detail.into_any_element()
            }
        };
        // The list and the detail share the room below the chooser: an open chooser or a long
        // summary takes from the list rather than pushing the detail below the window. The header
        // scrolls sideways with the rows, so a narrow window keeps them lined up.
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                div()
                    .id("table-rows-x")
                    .debug_selector(|| String::from("table-rows"))
                    .flex_1()
                    .min_h(px(120.))
                    .w_full()
                    .overflow_x_scroll()
                    .child(
                        v_flex()
                            .h_full()
                            .min_w_full()
                            .when(!fields.is_empty(), |body| body.child(headers))
                            .child(
                                div()
                                    .id("table-rows")
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.tables.rows_scroll)
                                    .child(list),
                            ),
                    ),
            )
            .when_some(cap, |body, note| {
                body.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(note),
                )
            })
            // The detail is sized to what it holds, up to two fifths of the room, so the list
            // keeps the larger share and a short row does not leave a tall empty box.
            .child(
                div()
                    .id("table-detail")
                    .debug_selector(|| String::from("table-detail"))
                    .flex_shrink_0()
                    .max_h(relative(0.4))
                    .w_full()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .overflow_y_scroll()
                    .child(detail),
            )
            .into_any_element()
    }
}
