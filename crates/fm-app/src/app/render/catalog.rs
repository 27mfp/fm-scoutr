//! Renders the Catalog view: the imported snapshots and the table they hold.

use super::super::*;
use super::ui::{self, Btn};

fn pad_muted(msg: impl Into<SharedString>, cx: &App) -> AnyElement {
    div().p_3().child(ui::muted_sm(msg, cx)).into_any_element()
}

impl FmScoutr {
    pub(crate) fn render_catalog_view(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cv = match self.view {
            View::Catalog(v) => v,
            _ => CatalogView::Clubs,
        };
        let input = self.inputs.catalog_search(cv).clone();
        let avail = table_available_width(w, self.sidebar_collapsed);
        let s = self.catalog(cv);
        let (total, vis, state) = (s.rows.len(), s.visible.len(), s.state.clone());
        let hint = matches!(&s.table, Some(t) if t.read(cx).delegate().overflows(avail));
        let ready = matches!(state, LoadState::Ready);
        let mut sum = catalog_table::count_label(vis, total, self.view.noun());
        hint.then(|| sum += " · Scroll sideways for more columns");
        sum += match self.view {
            View::Catalog(CatalogView::Clubs) if vis > 0 => " · Click a club for its profile",
            View::Catalog(CatalogView::Staff) if vis > 0 => " · Click a row for the profile",
            _ => "",
        };
        let status = match (&self.search_error, self.name_query_pending(), &self.export) {
            (Some(e), _, _) => ui::danger_xs(e.clone(), cx),
            (_, true, _) => ui::muted_xs("Searching names…", cx),
            (_, _, Some(Ok(m))) => ui::muted_xs(m.clone(), cx),
            (_, _, Some(Err(e))) => ui::danger_xs(e.clone(), cx),
            _ => div(),
        };
        let snap = self.selected_snapshot_id();
        let body = match state {
            LoadState::Empty if snap.is_some() => pad_muted("Reading the imported rows…", cx),
            LoadState::Empty => pad_muted("Import this save to browse its clubs and staff.", cx),
            LoadState::Loading => pad_muted("Loading records…", cx),
            LoadState::Failed(e) => {
                let d = ui::danger_xs(format!("Could not read the rows: {e}"), cx);
                d.text_sm().p_3().into_any_element()
            }
            LoadState::Ready => self.render_catalog_table(w, cx),
        };
        let s_ok = matches!(&self.staff_profile, Some(p) if snap == Some(p.save_id));
        let c_ok = matches!(&self.club_profile, Some(p) if snap == Some(p.save_id));
        let popup = match self.view {
            View::Catalog(CatalogView::Staff) if s_ok => Some(self.render_staff_profile(w, cx)),
            View::Catalog(CatalogView::Clubs) if c_ok => Some(self.render_club_profile(w, cx)),
            _ => None,
        };
        let title = v_flex().gap_1().child(ui::title_lg(self.view.label()));
        let title = title.when(ready && !sum.is_empty(), |h| h.child(ui::muted_xs(sum, cx)));
        let on_e = on!(cx, |t, cx| t.export_csv(cx));
        let exp = ui::btn("catalog-export", "Export CSV", Btn::Outline, on_e);
        let exp = exp.disabled(!ready || vis == 0);
        let hdr = h_flex().gap_3().items_center().flex_wrap();
        let hdr = hdr.justify_between().child(title).child(exp);
        let c = input.clone();
        let f = on_w!(cx, move |_, w, cx| c
            .update(cx, |s, cx| s.set_value("", w, cx)));
        let clr = ui::btn("clear-catalog-search", "Clear search", Btn::Ghost, f);
        let search = h_flex().gap_2().items_end().flex_wrap();
        let search = search.child(labeled_input("Search by name", &input, 260., cx));
        let search = search.child(clr.disabled(input.read(cx).value().is_empty()));
        let root = v_flex().relative().flex_1().min_h(px(0.));
        let root = root.overflow_hidden().gap_2().child(hdr).child(search);
        let root = root.child(status).child(body).children(popup);
        root.into_any_element()
    }

    pub(crate) fn render_catalog_table(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cv = match self.view {
            View::Catalog(v) => v,
            _ => CatalogView::Clubs,
        };
        let s = self.catalog(cv);
        let (re, ve, table) = (s.rows.is_empty(), s.visible.is_empty(), s.table.clone());
        if ve {
            let msg = match (re, self.search_error.is_some()) {
                (true, _) => "This snapshot contains no records.",
                (_, true) => "Check the search or filter error above.",
                _ => "No records match this name. Try a different name or clear the search.",
            };
            let empty = pad_muted(msg, cx);
            return div().flex_1().min_h(px(0.)).child(empty).into_any_element();
        }
        let table = table.unwrap_or_else(|| {
            use TableEvent as E;
            let s = self.catalog(cv);
            let (h, r, v) = (s.headers, s.rows.clone(), s.visible.clone());
            let (g, n) = (self.graphics.clone(), self.view.row_noun());
            let t = cx.new(|cx| catalog_table::state(h, r, v, g, n, self.sidebar_collapsed, w, cx));
            let sub = cx.subscribe(&t, |this, tbl, ev: &E, cx| match ev {
                E::ColumnWidthsChanged(_) => {
                    tbl.update(cx, |s, _| s.delegate_mut().resized_by_hand())
                }
                E::SelectRow(l) => {
                    if let Some(row) = tbl.read(cx).delegate().row_at(*l).cloned() {
                        tbl.update(cx, |s, _| s.delegate_mut().select_uid(row.uid));
                        this.catalog_row_clicked(row, cx);
                    }
                }
                _ => {}
            });
            let slot = self.catalog_mut(cv);
            (slot.table_subscription, slot.table) = (Some(sub), Some(t.clone()));
            t
        });
        let avail = table_available_width(w, self.sidebar_collapsed);
        table.update(cx, |s, cx| {
            s.delegate_mut().fit_to(avail).then(|| s.refresh(cx))
        });
        let cov = self.club_profile.is_some() || self.staff_profile.is_some();
        let tbl = Table::new(&table).large().stripe(false).bordered(false);
        let h = self.data_table_height(w, false);
        let box_el = div().h(h).w_full().child(tbl.scrollbar_visible(!cov, !cov));
        let wrap = v_flex().flex_1().min_h(px(0.)).w_full().child(box_el);
        wrap.into_any_element()
    }
}
