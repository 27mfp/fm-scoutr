//! Renders the Tables view: the season picker and the decoded table rows.

use super::super::*;
use super::ui::{Btn::*, *};
use Glyph as G;
use tables_view as tv;

fn pmsg(d: Div) -> AnyElement {
    div().p_3().child(d).into_any_element()
}
fn dsel(s: String, c: impl IntoElement) -> Div {
    div().debug_selector(move || s.clone()).child(c)
}
fn ds<E: gpui::InteractiveElement>(s: &'static str, e: E) -> E {
    e.debug_selector(move || s.into())
}
fn fx(d: Div, w: f32) -> Div {
    d.w(px(w)).flex_shrink_0()
}
fn h2() -> Div {
    h_flex().gap_2().items_center()
}
impl FmScoutr {
    pub(crate) fn render_tables(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::Selectable as _;
        let tbl = self.tables.table();
        let (rd, open) = (self.tables.is_reading(), self.tables.picker_open());
        let sum = match self.tables.state() {
            TableState::Ready { data } => Some(data.summary_text()).filter(|s| !s.is_empty()),
            _ => None,
        };
        let ic = [G::ChevronRight, G::ChevronDown][usize::from(open)];
        let ft = on!(cx, |t, cx| (t.tables.toggle_picker(), cx.notify()));
        let tgl = ibtn(
            "toggle-table-picker",
            ic,
            self.tr(tv::PICKER_LABEL),
            Outline,
            ft,
        );
        let tg = tagged("tables-picker-toggle", tgl.selected(open));
        let n_tbls = fm_core::tables::IMPLEMENTED.len();
        let cnt = match self.display_preferences.language {
            Language::English => format!("{n_tbls} tables available"),
            Language::Portuguese => format!("{n_tbls} tabelas disponíveis"),
        };
        let (t1, t2) = (title_sm(labels::label(tbl)), muted_xs(cnt, cx));
        let mut pkr = v_flex().w_full().min_w(px(0.)).gap_2();
        pkr = pkr.child(h2().flex_wrap().children([t1, t2, tg]));
        if open {
            let mut grid = h_flex().w_full().min_w(px(0.)).gap_1().flex_wrap();
            for (i, &n) in fm_core::tables::IMPLEMENTED.iter().enumerate() {
                let f = on!(cx, move |t, cx| t.pick_table(n, cx));
                let st = if n == tbl { Primary } else { Ghost };
                let b = btn(("pick-table", i), labels::label(n), st, f);
                grid = grid.child(dsel(format!("table-{n}"), b.disabled(rd)));
            }
            let bdr = cx.theme().border;
            let b = scroll_box("table-picker-grid", 180., grid);
            let b = b.w_full().min_w(px(0.)).rounded_md();
            pkr = pkr.child(b.border_1().border_color(bdr).p_2());
        }
        let ssn = (tbl == tv::SEASON_TABLE).then(|| self.render_season_picker(rd, cx));
        let lang = self.display_preferences.language;
        let body = match self.tables.state() {
            TableState::Idle => pmsg(muted_sm(
                match lang {
                    Language::English => format!("No {tbl} rows read from this save yet."),
                    Language::Portuguese => {
                        format!("Ainda não foram lidas linhas de {tbl} desta gravação.")
                    }
                },
                cx,
            )),
            TableState::Reading { table: t } => {
                let l = labels::label(t);
                pmsg(muted_sm(
                    match lang {
                        Language::English => format!("Reading {l} from the save file…"),
                        Language::Portuguese => format!("A ler {l} do ficheiro da gravação…"),
                    },
                    cx,
                ))
            }
            TableState::Failed { error: e, .. } => pmsg(
                danger_xs(
                    match lang {
                        Language::English => format!("Table read stopped: {e}"),
                        Language::Portuguese => format!("Leitura da tabela interrompida: {e}"),
                    },
                    cx,
                )
                .text_sm(),
            ),
            TableState::Ready { data } => self.render_table_rows(w, data.clone(), cx),
        };
        let sub = ellipsis(muted_xs(self.tr("Read directly from the save file"), cx))
            .flex_1()
            .min_w(px(0.));
        let hdr = h2().gap_3().children([title_lg(self.tr("Tables")), sub]);
        let sum_el = sum.map(|s| muted_xs(s, cx));
        let root = ds("tables-pane", v_flex().flex_1().min_h(px(0.)));
        let root = root.gap_2().children([hdr, ds("tables-picker", pkr)]);
        root.children(ssn)
            .children(sum_el)
            .child(body)
            .into_any_element()
    }
    pub(crate) fn render_season_picker(&self, rd: bool, cx: &mut Context<Self>) -> AnyElement {
        let (picked, own) = (self.tables.season(), self.tables.save_year());
        let mut cs: Vec<Option<u16>> = own.into_iter().map(Some).collect();
        for &y in self.tables.seasons().unwrap_or_default() {
            (Some(y) != own).then(|| cs.push(Some(y)));
        }
        cs.push(None);
        let mut row = h_flex().gap_1().items_center().flex_wrap();
        row = row.child(muted_xs(self.tr("Season"), cx));
        for (i, c) in cs.into_iter().enumerate() {
            let sel = c.map_or_else(|| "season-all".into(), |y| format!("season-{y}"));
            let lbl = c.map_or_else(|| self.tr(tv::ALL_SEASONS).into(), |y| y.to_string());
            let f = on!(cx, move |t, cx| t.pick_season(c, cx));
            let st = if c == picked { Primary } else { Ghost };
            let b = btn(("pick-season", i), lbl, st, f).disabled(rd);
            row = row.child(dsel(sel, b));
        }
        ds("season-picker", row).into_any_element()
    }
    pub(crate) fn render_table_rows(
        &self,
        _w: &mut Window,
        data: Rc<tv::TableData>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.display_preferences.language;
        if data.rows.is_empty() {
            let t = self.tables.table();
            let msg = match (lang, self.tables.season()) {
                (Language::English, Some(y)) => {
                    format!("{t} holds no rows for season {y}; the summary above is the read.")
                }
                (Language::English, None) => {
                    format!("{t} holds no rows in this save; the summary above is the whole read.")
                }
                (Language::Portuguese, Some(y)) => {
                    format!("{t} não tem linhas para a época {y}; o resumo acima mostra a leitura.")
                }
                (Language::Portuguese, None) => format!(
                    "{t} não tem linhas nesta gravação; o resumo acima é a leitura completa."
                ),
            };
            return pmsg(muted_sm(msg, cx));
        }
        let (sel, fields, sort) = (self.tables.selected(), data.headers(), self.tables.sort());
        let t = cx.theme();
        let (hov, act, warn, gb) = (t.list_hover, t.list_active, t.warning, t.group_box);
        let cw = |c: usize| data.widths.get(c).copied().unwrap_or(80.);
        let nt = |n: Option<&String>| n.map(|s| text_xs(s.clone()).text_color(warn));
        let mut hdrs = h2().px_2().py_1().child(fx(div(), 52.));
        for (c, f) in fields.iter().enumerate() {
            let lbl = sort.heading(c, &labels::label(f));
            let on_s = on!(cx, move |t, cx| t.sort_table_rows(c, cx));
            let el = ellipsis(fx(muted_xs(lbl, cx), cw(c))).id(("table-sort", c));
            let el = el.cursor_pointer().on_click(on_s);
            hdrs = hdrs.child(el.debug_selector(move || format!("table-sort-{c}")));
        }
        let mut list = v_flex().gap_0p5().p_1();
        for p in self.tables.order(&data) {
            let row = &data.rows[p];
            let ix = row.index;
            let mut cs = h2().child(fx(muted_xs((ix + 1).to_string(), cx), 52.));
            let ok = row.note.is_none() && !fields.is_empty();
            if let Some(vs) = ok.then(|| data.cells.get(p)).flatten() {
                for (c, v) in vs.iter().enumerate() {
                    // A null stays readable as null (it differs from a missing field) but recedes.
                    let t = if v == "null" {
                        muted_xs("null", cx)
                    } else {
                        text_xs(v.clone())
                    };
                    cs = cs.child(ellipsis(fx(t, cw(c))));
                }
            } else {
                let d = text_xs(row.line.clone()).flex_1().min_w(px(0.));
                cs = cs.child(ellipsis(d));
            }
            let r = v_flex().id(("table-row", ix)).gap_0p5().px_2().py_1();
            let r = r.rounded_md().cursor_pointer().hover(move |s| s.bg(hov));
            let f = on!(cx, move |t, cx| t.select_table_row(ix, cx));
            let r = r.when(sel == Some(ix), |d| d.bg(act)).on_click(f);
            list = list.child(r.child(cs).children(nt(row.note.as_ref())));
        }
        let cap = tv::cap_note_in(data.rows.len(), tv::ROW_CAP, data.counted(), lang);
        let detail = match sel.and_then(|i| data.row(i)) {
            None => {
                let m = muted_xs(self.tr("Click a row to see every field it holds."), cx);
                div().p_3().child(m)
            }
            Some(row) => {
                let h = bold_xs(match lang {
                    Language::English => format!("row {} of {}", row.index + 1, data.rows.len()),
                    Language::Portuguese => {
                        format!("linha {} de {}", row.index + 1, data.rows.len())
                    }
                })
                .pb_1();
                let mut d = v_flex().gap_0p5().p_2().child(h);
                d = d.children(nt(row.note.as_ref()));
                for f in &row.fields {
                    d = d.child(text_xs(f.text.clone()).pl(px(tv::INDENT * f.depth as f32)));
                }
                d.children(row.raw.as_ref().map(|r| muted_xs(r.clone(), cx)))
            }
        };
        let sc = &self.tables.rows_scroll;
        let ry = div().id("table-rows").flex_1().min_h(px(0.));
        let ry = ry.overflow_y_scroll().track_scroll(sc).child(list);
        let ho = (!fields.is_empty()).then_some(hdrs);
        let inn = v_flex().h_full().min_w_full().children(ho).child(ry);
        let rx = div().id("table-rows-x").flex_1().min_h(px(120.));
        let rx = ds("table-rows", rx.w_full().overflow_x_scroll().child(inn));
        let db = div().id("table-detail").flex_shrink_0().w_full();
        let db = db.max_h(relative(0.4)).rounded_md().bg(gb);
        let db = ds("table-detail", db.overflow_y_scroll().child(detail));
        let cap_el = cap.map(|n| muted_xs(n, cx));
        let root = v_flex().flex_1().min_h(px(0.)).gap_2();
        root.child(rx).children(cap_el).child(db).into_any_element()
    }
}
