use super::super::*;

impl FmScoutr {
    /// The Tables pane: the picked table's name, the read's own summary line, one line per row
    /// and, under it, the detail of the row that was clicked. The rows come out of the save file
    /// rather than the catalog, so nothing has to be imported first.
    /// The Squad tab: the club the manager runs, its players, and the whole profile of the one
    /// clicked. The list is the club's, not the first team's — the club field holds every team
    /// it runs — so each row carries its team slot.
    pub(crate) fn render_squad(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let club = self.squad.club().map(str::to_owned);
        let summary = String::from(self.squad.summary());
        let reading = self.squad.is_reading();
        let error = self.squad.error().map(str::to_owned);
        let mut heading = h_flex().gap_3().items_center().child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(club.clone().unwrap_or_else(|| String::from("Squad"))),
        );
        if !summary.is_empty() {
            heading = heading.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            );
        }
        let body: AnyElement = match (error, reading, club) {
            (Some(error), _, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Squad read stopped: {error}"))
                .into_any_element(),
            (None, true, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading the club and its players out of the save…")
                .into_any_element(),
            (None, false, None) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(squad_view::NO_CLUB)
                .into_any_element(),
            (None, false, Some(_)) => self.render_squad_rows(window, cx),
        };
        v_flex()
            .debug_selector(|| String::from("squad-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(heading)
            .child(body)
            .into_any_element()
    }

    /// The squad's rows above, the open player's profile below.
    pub(crate) fn render_squad_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<squad_view::SquadRow> = self.squad.rows().to_vec();
        if rows.is_empty() {
            return div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("The club this save names holds no players in it.")
                .into_any_element();
        }
        let opened = self.squad.opened().map(|row| row.uid);
        // Only the main pane can hold the list: the sidebar and main padding are not available
        // to squad columns. Keep the identifying fields first as the window gets narrower.
        let window_width = window.viewport_size().width;
        let sidebar_width = if window_width < px(780.) {
            220.
        } else if window_width < px(1050.) {
            280.
        } else {
            340.
        };
        let width = window_width - px(sidebar_width + 32.);
        let columns: Vec<usize> = if width < px(420.) {
            vec![0, 1]
        } else if width < px(540.) {
            vec![0, 1, 2]
        } else if width < px(720.) {
            vec![0, 1, 2, 3, 4]
        } else {
            (0..squad_view::HEADERS.len()).collect()
        };
        let widths: [f32; 7] = [230., 52., 90., 52., 52., 96., 56.];
        let mut header = h_flex()
            .gap_2()
            .px_2()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border);
        for column in &columns {
            header = header.child(
                div()
                    .w(px(widths[*column]))
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .when(*column == 0, |label| label.pl(px(34.)))
                    .child(squad_view::HEADERS[*column]),
            );
        }
        let mut list = v_flex()
            .id("squad-list")
            .debug_selector(|| String::from("squad-list"))
            .gap_1()
            .p_1()
            .max_h(px(420.))
            .overflow_y_scroll()
            .child(header);
        let shown = rows.len().min(squad_view::CAP);
        for (index, row) in rows.iter().take(shown).enumerate() {
            let selected = opened == Some(row.uid);
            let mut cells = h_flex().gap_2().items_center();
            for column in &columns {
                if *column == 0 {
                    cells = cells.child(
                        h_flex()
                            .w(px(widths[0]))
                            .gap_2()
                            .items_center()
                            .child(crate::graphics::picture(
                                self.person_uids
                                    .get(&(row.uid as i64))
                                    .and_then(|uid| self.graphics.face(*uid)),
                                &row.name,
                                26.,
                                cx.theme().muted,
                                cx.theme().muted_foreground,
                            ))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .truncate()
                                    .text_sm()
                                    .child(row.name.clone()),
                            ),
                    );
                } else {
                    cells = cells.child(
                        div()
                            .w(px(widths[*column]))
                            .truncate()
                            .text_sm()
                            .child(row.cells[*column].clone()),
                    );
                }
            }
            list = list.child(
                div()
                    .id(("squad-row", index))
                    .debug_selector(move || format!("squad-row-{index}"))
                    .cursor_pointer()
                    .rounded_sm()
                    .px_2()
                    .py_1p5()
                    .hover(|style| style.bg(cx.theme().list_hover))
                    .when(selected, |this| this.bg(cx.theme().list_active))
                    .child(cells)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.squad.open(index);
                        cx.notify();
                    })),
            );
        }
        let profile: AnyElement = match self.squad.opened() {
            Some(row) => {
                let mut block = v_flex()
                    .id("squad-profile")
                    .debug_selector(|| String::from("squad-profile"))
                    .flex_1()
                    .min_h(px(0.))
                    .gap_1()
                    .p_2()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("{} · every field the save holds", row.name)),
                    );
                for line in squad_view::profile_lines(&row.json) {
                    block = block.child(
                        div()
                            .text_xs()
                            .pl(px(12. * line.depth as f32))
                            .child(line.text),
                    );
                }
                block.into_any_element()
            }
            None => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Select a player above to inspect their full profile.")
                .into_any_element(),
        };
        if rows.len() > shown {
            list = list.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "the list holds the first {shown} of {} players",
                        rows.len()
                    )),
            );
        }
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(list)
            .child(profile)
            .into_any_element()
    }
}
