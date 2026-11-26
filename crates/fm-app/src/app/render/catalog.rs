use super::super::*;

impl FmScoutr {
    /// One browsable view: its heading and count, the name search, and the virtualized table.
    pub(crate) fn render_catalog_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let noun = self.view.noun();
        let total = self.catalog_rows.len();
        let visible = self.catalog_visible.len();
        let summary = match &self.catalog_state {
            LoadState::Ready { save_id, ms } => format!(
                "{} from snapshot {save_id}, read in {ms:.0} ms",
                catalog_table::count_label(visible, total, noun)
            ),
            _ => self.catalog_headers.join(" · "),
        };
        let status: AnyElement = if let Some(error) = &self.search_error {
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
        let body: AnyElement = match &self.catalog_state {
            LoadState::Empty => {
                let message = if self.selected_snapshot_id().is_some() {
                    "Reading the imported rows…"
                } else {
                    "No imported snapshot for this save. Import it to list its clubs and staff."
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
                .child("Reading the rows from the catalog…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the rows: {error}"))
                .into_any_element(),
            LoadState::Ready { .. } => self.render_catalog_table(window, cx),
        };
        v_flex()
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
                            .child(self.view.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    )
                    .child(
                        Button::new("catalog-export")
                            .outline()
                            .small()
                            .label("Export CSV")
                            .disabled(self.catalog_visible.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.export_csv(cx);
                            })),
                    ),
            )
            .child(
                h_flex().gap_2().items_end().child(labeled_input(
                    "Search names (FTS5)",
                    &self.inputs.search,
                    260.,
                    cx,
                )),
            )
            .child(status)
            .child(body)
            .into_any_element()
    }

    pub(crate) fn render_catalog_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No rows.")
            .into_any_element();
        if !self.catalog_rows.is_empty() {
            if self.catalog_table.is_none() {
                let headers = self.catalog_headers;
                let rows = self.catalog_rows.clone();
                let visible = self.catalog_visible.clone();
                let noun = self.view.row_noun();
                self.catalog_table = Some(cx.new(|cx| {
                    catalog_table::state(headers, rows, visible, noun, window, cx)
                }));
            }
            let table = self
                .catalog_table
                .clone()
                .expect("the catalog table state was just created");
            // The virtual list needs a measured, pixel-tall parent, as the players table does.
            let height = (window.viewport_size().height - px(430.)).max(px(200.));
            body = v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(
                    div()
                        .h(height)
                        .w_full()
                        .child(Table::new(&table).stripe(true).bordered(false)),
                )
                .into_any_element();
        }
        div().flex_1().min_h(px(0.)).child(body).into_any_element()
    }
}
