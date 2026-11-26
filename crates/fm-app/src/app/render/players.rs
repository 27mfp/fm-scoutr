use super::super::*;

impl FmScoutr {
    pub(crate) fn render_players(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total = self.players.len();
        let visible = self.visible.len();
        let summary = match &self.players_state {
            LoadState::Ready { save_id, ms } => format!(
                "{} from snapshot {save_id}, read in {ms:.0} ms",
                players_table::count_label(visible, total)
            ),
            _ => String::from("name · club · position · age · CA · PA"),
        };
        let status: AnyElement = if let Some(error) = &self.filter_error {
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
                    "No imported snapshot for this save. Import it to list its players."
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
                .child("Decoding the player rows from the catalog…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the players: {error}"))
                .into_any_element(),
            LoadState::Ready { .. } => self.render_table(window, cx),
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
                            .child("Players"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    )
                    .child(
                        Button::new("export")
                            .outline()
                            .small()
                            .label("Export CSV")
                            .disabled(self.visible.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.export_csv(cx);
                            })),
                    ),
            )
            .child(self.render_filter_bar(cx))
            .child(status)
            .child(body)
            .into_any_element()
    }

    pub(crate) fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let inputs = &self.inputs;
        h_flex()
            .flex_wrap()
            .gap_2()
            .items_end()
            .child(labeled_input("Search names (FTS5)", &inputs.search, 210., cx))
            .child(labeled_input("Club", &inputs.club, 190., cx))
            .child(labeled_input("Position", &inputs.position, 100., cx))
            .child(labeled_input("CA min", &inputs.ca_min, 64., cx))
            .child(labeled_input("CA max", &inputs.ca_max, 64., cx))
            .child(labeled_input("PA min", &inputs.pa_min, 64., cx))
            .child(labeled_input("PA max", &inputs.pa_max, 64., cx))
            .into_any_element()
    }

    pub(crate) fn render_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No player rows.")
            .into_any_element();
        if !self.players.is_empty() {
            if self.table.is_none() {
                let players = self.players.clone();
                let visible = self.visible.clone();
                self.table = Some(cx.new(|cx| players_table::state(players, visible, window, cx)));
            }
            let table = self
                .table
                .clone()
                .expect("the player table state was just created");
            // The virtual list sizes itself from a measured, pixel-tall parent: a percentage
            // height leaves it with no viewport until the next layout, so the table gets the
            // window's height less the header, filter and identity above it.
            let height = (window.viewport_size().height - px(400.)).max(px(200.));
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
