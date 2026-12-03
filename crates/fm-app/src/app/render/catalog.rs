//! Renders the Catalog view: the imported snapshots and the table they hold.

use super::super::*;

impl FmScoutr {
    /// One browsable view: its heading and count, the name search, and the virtualized table.
    pub(crate) fn render_catalog_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let noun = self.view.noun();
        // Each catalog tab has its own search box, so a query typed in Clubs stays in Clubs.
        let search_input = match self.view {
            View::Catalog(view) => self.inputs.catalog_search(view).clone(),
            _ => self.inputs.clubs_search.clone(),
        };
        let total = self.catalog_rows.len();
        let visible = self.catalog_visible.len();
        let summary = match &self.catalog_state {
            LoadState::Ready => catalog_table::count_label(visible, total, noun),
            _ => String::new(),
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
                    "Import this save to browse its clubs and staff."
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
                .child("Loading records…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the rows: {error}"))
                .into_any_element(),
            LoadState::Ready => self.render_catalog_table(window, cx),
        };
        let scroll_hint = self.catalog_table.as_ref().is_some_and(|table| {
            table
                .read(cx)
                .delegate()
                .overflows(table_available_width(window, self.sidebar_collapsed))
        });
        let summary = if scroll_hint {
            format!("{summary} · Scroll sideways for more columns")
        } else {
            summary
        };
        let click_hint = match self.view {
            View::Catalog(fm_store::View::Clubs) => "Click a club for its profile",
            View::Catalog(fm_store::View::Staff) => "Click a row for the profile",
            _ => "",
        };
        let summary =
            if summary.is_empty() || click_hint.is_empty() || self.catalog_visible.is_empty() {
                summary
            } else {
                format!("{summary} · {click_hint}")
            };
        let staff_popup = (self.view == View::Catalog(fm_store::View::Staff)
            && self
                .staff_profile
                .as_ref()
                .is_some_and(|profile| self.selected_snapshot_id() == Some(profile.save_id)))
        .then(|| self.render_staff_profile(window, cx));
        let club_popup = (self.view == View::Catalog(fm_store::View::Clubs)
            && self
                .club_profile
                .as_ref()
                .is_some_and(|profile| self.selected_snapshot_id() == Some(profile.save_id)))
        .then(|| self.render_club_profile(window, cx));
        v_flex()
            .relative()
            .flex_1()
            .min_h(px(0.))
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
                                    .child(self.view.label()),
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
                        Button::new("catalog-export")
                            .outline()
                            .small()
                            .label("Export CSV")
                            .disabled(
                                !matches!(self.catalog_state, LoadState::Ready)
                                    || self.catalog_visible.is_empty(),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.export_csv(cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .flex_wrap()
                    .child(labeled_input("Search by name", &search_input, 260., cx))
                    .child(
                        Button::new("clear-catalog-search")
                            .small()
                            .ghost()
                            .label("Clear search")
                            .disabled(search_input.read(cx).value().is_empty())
                            .on_click({
                                let search_input = search_input.clone();
                                cx.listener(move |_, _: &ClickEvent, window, cx| {
                                    search_input
                                        .update(cx, |state, cx| state.set_value("", window, cx));
                                })
                            }),
                    ),
            )
            .child(status)
            .child(body)
            .children(staff_popup)
            .children(club_popup)
            .into_any_element()
    }

    pub(crate) fn render_catalog_table(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if self.catalog_rows.is_empty() {
                "This snapshot contains no records."
            } else if self.search_error.is_some() {
                "Check the search or filter error above."
            } else {
                "No records match this name. Try a different name or clear the search."
            })
            .into_any_element();
        if !self.catalog_visible.is_empty() {
            if self.catalog_table.is_none() {
                let headers = self.catalog_headers;
                let rows = self.catalog_rows.clone();
                let visible = self.catalog_visible.clone();
                let graphics = self.graphics.clone();
                let noun = self.view.row_noun();
                let sidebar_collapsed = self.sidebar_collapsed;
                let table = cx.new(|cx| {
                    catalog_table::state(
                        headers,
                        rows,
                        visible,
                        graphics,
                        noun,
                        sidebar_collapsed,
                        window,
                        cx,
                    )
                });
                self.catalog_table_subscription =
                    Some(cx.subscribe(&table, |this, table, event: &TableEvent, cx| {
                        if let TableEvent::ColumnWidthsChanged(_) = event {
                            table.update(cx, |state, _| state.delegate_mut().resized_by_hand());
                            return;
                        }
                        let TableEvent::SelectRow(line) = event else {
                            return;
                        };
                        let Some(row) = table.read(cx).delegate().row_at(*line).cloned() else {
                            return;
                        };
                        this.catalog_row_clicked(row, cx);
                    }));
                self.catalog_table = Some(table);
            }
            let table = self
                .catalog_table
                .clone()
                .expect("the catalog table state was just created");
            // The last text column takes the room the others leave, at any window width, so the
            // table ends at its right edge rather than in an empty strip that reads as a column.
            let available = table_available_width(window, self.sidebar_collapsed);
            table.update(cx, |state, cx| {
                if state.delegate_mut().fit_to(available) {
                    state.refresh(cx);
                }
            });
            let height = self.data_table_height(window, false);
            body = v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(
                    div().h(height).w_full().child(
                        // The delegate stripes its own rows: the component's stripe also draws
                        // blank filler rows under a short result, which read as data.
                        Table::new(&table)
                            .stripe(false)
                            .bordered(false)
                            .scrollbar_visible(true, true),
                    ),
                )
                .into_any_element();
        }
        div().flex_1().min_h(px(0.)).child(body).into_any_element()
    }
}
