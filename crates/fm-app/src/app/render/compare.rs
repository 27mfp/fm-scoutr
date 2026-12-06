//! Renders the Compare view: the two save pickers, the table list and the keyed differences.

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
            .gap_x_3()
            .gap_y_1()
            .flex_wrap()
            .items_center()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Compare"),
            )
            .child(render_compare_summary(summary, cx));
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
                        // Wrapped between semantic units rather than inside a date, so the
                        // snapshot id stays visible and dates like `02/12/2029` never split
                        // across two lines.
                        render_picker_value(value, cx),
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

    /// The summary table, then the picked table's differing keys. The summary takes the pane's
    /// height until a table is picked, then shares it with the keys. Its header stays put while
    /// its rows scroll beneath it, and in a window too narrow for the nine columns the counts
    /// scroll sideways under a pinned table name, the way the Players table pins its names.
    pub(crate) fn render_compare_tables(
        &self,
        diff: &Rc<fm_store::SnapshotDiff>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut count_header = h_flex().gap_2().pr_2();
        for (column, label) in compare_view::TABLE_HEADERS.iter().enumerate().skip(1) {
            count_header = count_header.child(compare_cell(*label, column));
        }
        let mut names = v_flex();
        let mut counts = v_flex().min_w(px(compare_counts_width()));
        for (index, table) in diff
            .tables
            .iter()
            .filter(|table| table.old_imported || table.new_imported)
            .enumerate()
        {
            let name = table.table;
            let selected = self.compare.selected() == Some(name);
            let note = compare_view::table_note(table);
            // Both halves of a row are one height, so the pinned names line up with the counts
            // they belong to; a row with a note holds it under its counts.
            let height = if note.is_some() {
                COMPARE_NOTE_ROW_HEIGHT
            } else {
                COMPARE_ROW_HEIGHT
            };
            let cells = compare_view::table_cells(table);
            let mut numbers = h_flex().gap_2().pr_2();
            for (column, text) in cells.iter().enumerate().skip(1) {
                numbers = numbers.child(compare_cell(text.clone(), column));
            }
            let half = |id: (&'static str, usize)| {
                div()
                    .id(id)
                    .h(gpui::rems(height))
                    .py_1()
                    .cursor_pointer()
                    .hover(|style| style.bg(cx.theme().list_hover))
                    .when(selected, |row| row.bg(cx.theme().list_active))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.start_compare_keys(name, cx);
                    }))
            };
            names = names.child(
                half(("compare-table", index))
                    .w(px(COMPARE_WIDTHS[0] + 8.))
                    .px_2()
                    .child(div().truncate().child(cells[0].clone())),
            );
            counts = counts.child(half(("compare-counts", index)).child(numbers).when_some(
                note,
                |row, note| {
                    row.child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(note),
                    )
                },
            ));
        }
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .child(
                v_flex()
                    .debug_selector(|| String::from("compare-tables"))
                    .flex_1()
                    .min_h(px(120.))
                    .w_full()
                    .text_sm()
                    .child(
                        h_flex()
                            .py_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                div()
                                    .w(px(COMPARE_WIDTHS[0] + 8.))
                                    .flex_shrink_0()
                                    .px_2()
                                    .child(compare_view::TABLE_HEADERS[0]),
                            )
                            .child(
                                div()
                                    .id("compare-header-x")
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_x_scroll()
                                    .track_scroll(&self.compare.counts_scroll)
                                    .child(count_header),
                            ),
                    )
                    .child(
                        div()
                            .id("compare-tables")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .track_scroll(&self.compare.tables_scroll)
                            .child(
                                h_flex()
                                    .items_start()
                                    .w_full()
                                    .child(
                                        names
                                            .flex_shrink_0()
                                            .border_r_1()
                                            .border_color(cx.theme().border),
                                    )
                                    .child(
                                        div()
                                            .id("compare-tables-x")
                                            .flex_1()
                                            .min_w(px(0.))
                                            .overflow_x_scroll()
                                            .track_scroll(&self.compare.counts_scroll)
                                            .child(counts),
                                    ),
                            ),
                    ),
            )
            .child(self.render_compare_keys(diff, cx))
            .into_any_element()
    }

    /// The picked table's differing keys, changed first, then added, then removed — the order
    /// the store returns them in. The lines were built on the worker that read them, so a
    /// render only lays out their previews.
    pub(crate) fn render_compare_keys(
        &self,
        diff: &fm_store::SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Until a table is picked the keys area is one line, so the summary above keeps the
        // pane's height rather than half of it.
        let note = |text: String, colour| {
            div()
                .flex_shrink_0()
                .p_3()
                .text_sm()
                .text_color(colour)
                .child(text)
                .into_any_element()
        };
        match self.compare.keys() {
            KeysState::None => note(
                String::from(
                    "Every row above is one table; select one to list the keys that differ.",
                ),
                cx.theme().muted_foreground,
            ),
            KeysState::Loading { table } => note(
                format!("Reading the differing {} keys…", labels::label(table)),
                cx.theme().muted_foreground,
            ),
            KeysState::Keyless { note: text } => note(text.clone(), cx.theme().muted_foreground),
            KeysState::Failed { table, error } => note(
                format!(
                    "The differing {} keys could not be read: {error}",
                    labels::label(table)
                ),
                cx.theme().danger,
            ),
            KeysState::Ready { table, lines } => {
                let listed = diff.tables.iter().find(|known| known.table == *table);
                let total = listed.map(compare_view::listed_keys).unwrap_or(0);
                let mut list = v_flex().gap_2().p_1();
                for (line_index, line) in lines.iter().enumerate() {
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
                            .child(
                                div()
                                    .w(px(64.))
                                    .flex_shrink_0()
                                    .text_color(colour)
                                    .child(line.change),
                            )
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex_wrap()
                                    .gap_x_3()
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(line.title().to_owned()),
                                    )
                                    .when(line.name.is_some(), |title| {
                                        title.child(
                                            div()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(line.key.clone()),
                                        )
                                    }),
                            ),
                    );
                    for (field_index, field) in line.fields.iter().enumerate() {
                        entry = entry.child(self.render_compare_field(
                            line_index,
                            field_index,
                            field,
                            cx,
                        ));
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
                            .flex_wrap()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Differing {} keys", labels::label(table))),
                            )
                            .when_some(
                                compare_view::cap_line(lines.len(), total),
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
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .track_scroll(&self.compare.keys_scroll)
                            .child(list),
                    )
                    .into_any_element()
            }
        }
    }

    /// One moved field. A value too long to show is cut, and the line says how much it left
    /// out; clicking it shows a longer cut, and **Copy value** puts the whole of it on the
    /// clipboard.
    fn render_compare_field(
        &self,
        line: usize,
        field: usize,
        text: &compare_view::FieldLine,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = div()
            .pl(px(76.))
            .text_xs()
            .text_color(cx.theme().muted_foreground);
        let Some(long) = &text.long else {
            return row.child(text.text.clone()).into_any_element();
        };
        let expanded = self.compare.is_expanded(line, field);
        let full = long.full.clone();
        v_flex()
            .pl(px(76.))
            .gap_1()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(
                div()
                    .id(("compare-field", line * 64 + field))
                    .debug_selector(move || format!("compare-field-{line}-{field}"))
                    .cursor_pointer()
                    .hover(|style| style.text_color(cx.theme().foreground))
                    .child(if expanded {
                        long.expanded.clone()
                    } else {
                        text.text.clone()
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.compare.toggle_expanded(line, field);
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(("compare-field-toggle", line * 64 + field))
                            .xsmall()
                            .ghost()
                            .label(if expanded { "Show less" } else { "Show more" })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.compare.toggle_expanded(line, field);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(("compare-field-copy", line * 64 + field))
                            .xsmall()
                            .ghost()
                            .label("Copy value")
                            .tooltip("Copy the whole old -> new value")
                            .on_click(move |_: &ClickEvent, _window, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    full.clone(),
                                ));
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// Render a Compare snapshot picker label without ever breaking a date like `02/12/2029`
/// across two lines. `picker_label` formats snapshots as `"{save}  ·  {date}  ·  snapshot {id}"`.
fn render_picker_value(value: String, cx: &Context<FmScoutr>) -> AnyElement {
    let parts: Vec<&str> = value.split("  ·  ").collect();
    if parts.len() <= 1 {
        return div()
            .text_sm()
            .flex_1()
            .min_w(px(0.))
            .whitespace_nowrap()
            .child(value)
            .into_any_element();
    }
    let mut meta = h_flex()
        .flex_wrap()
        .items_center()
        .gap_x_1p5()
        .text_xs()
        .text_color(cx.theme().muted_foreground);
    for (idx, part) in parts[1..].iter().enumerate() {
        if idx > 0 {
            meta = meta.child(div().whitespace_nowrap().child("·"));
        }
        meta = meta.child(div().whitespace_nowrap().child((*part).to_owned()));
    }
    h_flex()
        .flex_1()
        .min_w(px(0.))
        .flex_wrap()
        .items_center()
        .gap_x_2()
        .gap_y_0p5()
        .child(
            div()
                .min_w(px(0.))
                .text_sm()
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(parts[0].to_owned()),
        )
        .child(meta)
        .into_any_element()
}

/// Render the Compare pair summary line so individual dates stay whole on one line.
fn render_compare_summary(summary: String, cx: &Context<FmScoutr>) -> AnyElement {
    if !summary.contains("  ·  ") && !summary.contains("  →  ") {
        return div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(summary)
            .into_any_element();
    }
    let mut row = h_flex()
        .flex_wrap()
        .items_center()
        .gap_x_1p5()
        .text_xs()
        .text_color(cx.theme().muted_foreground);
    for (side_idx, side) in summary.split("  →  ").enumerate() {
        if side_idx > 0 {
            row = row.child(div().whitespace_nowrap().child("→"));
        }
        for (part_idx, part) in side.split("  ·  ").enumerate() {
            if part_idx > 0 {
                row = row.child(div().whitespace_nowrap().child("·"));
            }
            row = row.child(div().whitespace_nowrap().child(part.to_owned()));
        }
    }
    row.into_any_element()
}

/// The counts' full width: their eight columns and the gaps between them, so a narrow window
/// scrolls them sideways rather than squeezing a count out of its cell.
fn compare_counts_width() -> f32 {
    COMPARE_WIDTHS[1..].iter().sum::<f32>() + 8. * (COMPARE_WIDTHS.len() as f32 - 2.) + 8.
}

/// One line of the summary table, and one with a note under its counts, in rems so a larger
/// interface scale grows the row with its text.
const COMPARE_ROW_HEIGHT: f32 = 1.75;
const COMPARE_NOTE_ROW_HEIGHT: f32 = 3.;
