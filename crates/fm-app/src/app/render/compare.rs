use super::super::*;

impl FmScoutr {
    /// The Compare pane: the pair its two pickers hold, one row per table either snapshot
    /// imported, and the keys of the picked table. The pair, the list and the picked row live
    /// in [`compare_view`], so leaving the tab and coming back shows what was read.
    pub(crate) fn render_compare(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ready = match self.compare.state() {
            PairState::Ready { diff } => Some(diff.clone()),
            _ => None,
        };
        let failed = match self.compare.state() {
            PairState::Failed { error } => Some(error.clone()),
            _ => None,
        };
        if matches!(self.compare.state(), PairState::NeedsTwo) {
            return div()
                .debug_selector(|| String::from("compare-pane"))
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(compare_view::NEEDS_TWO)
                .into_any_element();
        }
        let summary = match ready {
            Some(ref diff) => compare_view::pair_line(diff, &self.display_preferences),
            None if failed.is_some() => String::new(),
            None => String::from("reading the pair from the catalog…"),
        };
        let counts = ready
            .as_ref()
            .map(|diff| compare_view::summary_line(diff))
            .unwrap_or_default();
        let body: AnyElement = match (ready, failed) {
            (Some(diff), _) => self.render_compare_tables(&diff, cx),
            (None, Some(error)) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Comparison stopped: {error}"))
                .into_any_element(),
            (None, None) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Comparing the two snapshots…")
                .into_any_element(),
        };
        let mut heading = h_flex()
            .gap_3()
            .items_center()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Compare"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            );
        if !counts.is_empty() {
            heading = heading.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(counts),
            );
        }
        v_flex()
            .debug_selector(|| String::from("compare-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(heading)
            .child(self.render_compare_pickers(cx))
            .child(body)
            .into_any_element()
    }

    /// The two pickers. Each steps through the catalog's snapshots, newest first, and never onto
    /// the snapshot the other picker holds, so the pair is always two different snapshots.
    pub(crate) fn render_compare_pickers(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let old =
            self.compare
                .picker_label(&self.snapshots, Picker::Old, &self.display_preferences);
        let new =
            self.compare
                .picker_label(&self.snapshots, Picker::New, &self.display_preferences);
        h_flex()
            .gap_6()
            .items_start()
            .child(self.render_compare_picker("Older snapshot", old, Picker::Old, cx))
            .child(self.render_compare_picker("Newer snapshot", new, Picker::New, cx))
            .into_any_element()
    }

    pub(crate) fn render_compare_picker(
        &self,
        label: &'static str,
        value: String,
        picker: Picker,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // With two snapshots the pickers hold the only two there are, and a step could only land
        // on the snapshot the other one holds.
        let stuck = self.snapshots.len() < 3;
        let (older, newer) = match picker {
            Picker::Old => ("compare-old-older", "compare-old-newer"),
            Picker::New => ("compare-new-older", "compare-new-newer"),
        };
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .w_full()
                    .child(
                        Button::new(older)
                            .small()
                            .ghost()
                            .label("‹ older")
                            .disabled(stuck)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.step_compare(picker, 1, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .flex_1()
                            .min_w(px(0.))
                            .child(value),
                    )
                    .child(
                        Button::new(newer)
                            .small()
                            .ghost()
                            .label("newer ›")
                            .disabled(stuck)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.step_compare(picker, -1, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The summary table, then the picked table's differing keys.
    pub(crate) fn render_compare_tables(
        &self,
        diff: &Rc<fm_store::SnapshotDiff>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut header = h_flex().gap_2().px_2().py_1();
        for (column, label) in compare_view::TABLE_HEADERS.iter().enumerate() {
            header = header.child(
                compare_cell(*label, column)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        }
        let mut rows = v_flex().gap_1().p_1().child(header);
        for (index, table) in diff
            .tables
            .iter()
            .filter(|table| table.old_imported || table.new_imported)
            .enumerate()
        {
            let name = table.table;
            let selected = self.compare.selected() == Some(name);
            let mut cells = h_flex().gap_2();
            for (column, text) in compare_view::table_cells(table).into_iter().enumerate() {
                cells = cells.child(compare_cell(text, column));
            }
            let row = v_flex()
                .id(("compare-table", index))
                .gap_1()
                .px_1()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .child(cells)
                .when_some(compare_view::table_note(table), |row, note| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(note),
                    )
                })
                .when(selected, |row| row.bg(cx.theme().list_active))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.start_compare_keys(name, cx);
                }));
            rows = rows.child(row);
        }
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .child(
                div()
                    .id("compare-tables")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .child(rows),
            )
            .child(self.render_compare_keys(diff, cx))
            .into_any_element()
    }

    /// The picked table's differing keys, changed first, then added, then removed — the order
    /// the store returns them in.
    pub(crate) fn render_compare_keys(
        &self,
        diff: &fm_store::SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.compare.keys() {
            KeysState::None => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Every row above is one table; select one to list the keys that differ.")
                .into_any_element(),
            KeysState::Loading { table } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Reading the differing {table} keys…"))
                .into_any_element(),
            KeysState::Keyless { note } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(note.clone())
                .into_any_element(),
            KeysState::Failed { table, error } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!(
                    "The differing {table} keys could not be read: {error}"
                ))
                .into_any_element(),
            KeysState::Ready { table, rows } => {
                let listed = diff.tables.iter().find(|known| known.table == *table);
                let columns = listed.map(|known| known.key).unwrap_or(&[]);
                let total = listed.map(compare_view::listed_keys).unwrap_or(0);
                let mut list = v_flex().gap_2().p_1();
                for line in compare_view::key_lines(rows, columns) {
                    let colour = match line.change {
                        "added" => cx.theme().success,
                        "removed" => cx.theme().danger,
                        _ => cx.theme().warning,
                    };
                    let mut entry = v_flex().gap_0p5().child(
                        h_flex()
                            .gap_3()
                            .items_start()
                            .text_xs()
                            .child(div().w(px(64.)).text_color(colour).child(line.change))
                            .child(div().w(px(240.)).truncate().child(line.name))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(line.key),
                            ),
                    );
                    for field in &line.fields {
                        entry = entry.child(
                            div()
                                .pl(px(76.))
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(field.clone()),
                        );
                    }
                    list = list.child(entry);
                }
                v_flex()
                    .flex_1()
                    .min_h(px(140.))
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Differing {table} keys")),
                            )
                            .when_some(
                                compare_view::cap_line(rows.len(), total),
                                |heading, cap| {
                                    heading.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(cap),
                                    )
                                },
                            ),
                    )
                    .child(
                        div()
                            .id("compare-keys")
                            .flex_1()
                            .overflow_y_scroll()
                            .child(list),
                    )
                    .into_any_element()
            }
        }
    }
}
