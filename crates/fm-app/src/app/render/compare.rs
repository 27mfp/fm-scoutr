//! Renders the Compare view: the two save pickers, the table list and the keyed differences.

use super::super::*;
use super::ui::{Btn::*, *};
use compare_view as cv;

fn ds<E: gpui::InteractiveElement>(s: &'static str, e: E) -> E {
    e.debug_selector(move || s.into())
}
fn pad_note(text: impl Into<SharedString>, color: gpui::Hsla) -> AnyElement {
    let d = div().flex_shrink_0().p_3().text_sm().text_color(color);
    d.child(text.into()).into_any_element()
}
fn sc(id: &'static str, y: bool, h: &gpui::ScrollHandle, c: Div) -> gpui::Stateful<Div> {
    let d = div()
        .id(id)
        .flex_1()
        .when(y, |d| d.min_h(px(0.)).overflow_y_scroll());
    d.when(!y, |d| d.min_w(px(0.)).overflow_x_scroll())
        .track_scroll(h)
        .child(c)
}
fn cells_row<S: Into<SharedString>>(it: impl IntoIterator<Item = S>) -> Div {
    let mut r = h_flex().gap_2().pr_2();
    for (i, v) in it.into_iter().enumerate() {
        r = r.child(compare_cell(v, i + 1));
    }
    r
}
impl FmScoutr {
    pub(crate) fn render_compare(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (err_c, mf) = (cx.theme().danger, cx.theme().muted_foreground);
        let (sum, counts, body) = match self.compare.state() {
            PairState::NeedsTwo => {
                let d = ds("compare-pane", div().p_3());
                return d
                    .child(muted_sm(self.tr(cv::NEEDS_TWO), cx))
                    .into_any_element();
            }
            PairState::Ready { diff } => {
                let s = cv::pair_line(diff, &self.display_preferences);
                let c = cv::summary_line_in(diff, self.display_preferences.language);
                (s, c, self.render_compare_tables(diff, cx))
            }
            PairState::Failed { error } => {
                let msg = match self.display_preferences.language {
                    Language::English => format!("Comparison stopped: {error}"),
                    Language::Portuguese => format!("Comparação interrompida: {error}"),
                };
                let b = pad_note(msg, err_c);
                (String::new(), String::new(), b)
            }
            PairState::Comparing { .. } => {
                let s = self.tr("reading the pair from the catalog…").to_owned();
                let b = pad_note(self.tr("Comparing the two snapshots…"), mf);
                (s, String::new(), b)
            }
        };
        let cnt_el = (!counts.is_empty()).then(|| muted_xs(counts, cx));
        let sum_el = match sum.contains("  ·  ") || sum.contains("  →  ") {
            true => sep_row(&sum, cx),
            false => muted_xs(sum, cx),
        };
        let hdr = h_flex().gap_x_3().gap_y_1().flex_wrap().items_center();
        let hdr = hdr
            .children([title_lg(self.tr("Compare")), sum_el])
            .children(cnt_el);
        let pks = self.render_compare_pickers(cx);
        let root = ds("compare-pane", v_flex().flex_1().min_h(px(0.)).gap_2());
        root.child(hdr).child(pks).child(body).into_any_element()
    }
    pub(crate) fn render_compare_pickers(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.display_preferences;
        let old = self.compare.picker_label(&self.snapshots, Picker::Old, p);
        let new = self.compare.picker_label(&self.snapshots, Picker::New, p);
        let a = self.render_compare_picker(self.tr("Older snapshot"), old, Picker::Old, cx);
        let b = self.render_compare_picker(self.tr("Newer snapshot"), new, Picker::New, cx);
        let row = h_flex()
            .gap_x_6()
            .gap_y_2()
            .items_start()
            .flex_wrap()
            .children([a, b]);
        row.into_any_element()
    }
    pub(crate) fn render_compare_picker(
        &self,
        label: &'static str,
        value: String,
        picker: Picker,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stuck = self.snapshots.len() < 3;
        let (older, newer) = match picker {
            Picker::Old => ("compare-old-older", "compare-old-newer"),
            Picker::New => ("compare-new-older", "compare-new-newer"),
        };
        let fo = on!(cx, move |t, cx| t.step_compare(picker, 1, cx));
        let fn_ = on!(cx, move |t, cx| t.step_compare(picker, -1, cx));
        let ob = btn(older, self.tr("‹ older"), Ghost, fo).disabled(stuck);
        let nb = btn(newer, self.tr("newer ›"), Ghost, fn_).disabled(stuck);
        let val = render_picker_value(value, cx);
        let row = h_flex().gap_2().items_center().w_full();
        let row = row.child(ob).child(val).child(nb);
        let col = v_flex().flex_1().min_w(px(220.)).gap_1();
        col.child(muted_xs(label, cx)).child(row).into_any_element()
    }
    pub(crate) fn render_compare_tables(
        &self,
        diff: &Rc<fm_store::SnapshotDiff>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cnt_hdr = cells_row(cv::TABLE_HEADERS[1..].iter().map(|&h| self.tr(h)));
        let (mut names, mut counts) = (v_flex(), v_flex().min_w(px(compare_counts_width())));
        let t = cx.theme();
        let (hov, act, mf, bdr) = (t.list_hover, t.list_active, t.muted_foreground, t.border);
        let (w0, mut i) = (px(COMPARE_WIDTHS[0] + 8.), 0usize);
        let lang = self.display_preferences.language;
        for tbl in diff
            .tables
            .iter()
            .filter(|t| t.old_imported || t.new_imported)
        {
            let (name, note, cells) = (
                tbl.table,
                cv::table_note_in(tbl, lang),
                cv::table_cells_in(tbl, lang),
            );
            let sel = self.compare.selected() == Some(name);
            let h = [1.75, 3.][usize::from(note.is_some())];
            let nums = cells_row(cells[1..].iter().cloned());
            let half = |id: (&'static str, usize)| {
                let f = on!(cx, move |t, cx| t.start_compare_keys(name, cx));
                let d = div().id(id).h(gpui::rems(h)).py_1().cursor_pointer();
                let d = d.hover(move |s| s.bg(hov)).when(sel, |r| r.bg(act));
                d.on_click(f)
            };
            let n_cell = half(("compare-table", i)).w(w0).px_2();
            names = names.child(n_cell.child(ellipsis(div()).child(cells[0].clone())));
            let n_el = note.map(|n| ellipsis(muted_xs(n, cx)));
            counts = counts.child(half(("compare-counts", i)).child(nums).children(n_el));
            i += 1;
        }
        let sh = &self.compare.counts_scroll;
        let lh = div().w(w0).flex_shrink_0().px_2();
        let lh = lh.child(self.tr(cv::TABLE_HEADERS[0]));
        let rh = sc("compare-header-x", false, sh, cnt_hdr);
        let rb = sc("compare-tables-x", false, sh, counts);
        let th = h_flex().py_1().text_xs().text_color(mf).child(lh).child(rh);
        let lb = names.flex_shrink_0().border_r_1().border_color(bdr);
        let body = h_flex().items_start().w_full().child(lb).child(rb);
        let ts = sc("compare-tables", true, &self.compare.tables_scroll, body);
        let top = ds("compare-tables", v_flex().flex_1().min_h(px(120.)));
        let top = top.w_full().text_sm().child(th).child(ts);
        let keys = self.render_compare_keys(diff, cx);
        let col = v_flex().flex_1().min_h(px(0.)).gap_3().child(top);
        col.child(keys).into_any_element()
    }
    pub(crate) fn render_compare_keys(
        &self,
        diff: &fm_store::SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.theme();
        let (mf, ok, err, warn) = (t.muted_foreground, t.success, t.danger, t.warning);
        let none_m =
            self.tr("Every row above is one table; select one to list the keys that differ.");
        let lang = self.display_preferences.language;
        match self.compare.keys() {
            KeysState::None => pad_note(none_m, mf),
            KeysState::Loading { table } => {
                let l = labels::label(table);
                let m = match lang {
                    Language::English => format!("Reading the differing {l} keys…"),
                    Language::Portuguese => format!("A ler as chaves diferentes de {l}…"),
                };
                pad_note(m, mf)
            }
            KeysState::Keyless { note } => {
                let shown = self
                    .compare
                    .selected()
                    .and_then(|sel| diff.tables.iter().find(|t| t.table == sel))
                    .map_or_else(|| note.clone(), |t| cv::keyless_note_in(t, lang));
                pad_note(shown, mf)
            }
            KeysState::Failed { table, error } => {
                let l = labels::label(table);
                let m = match lang {
                    Language::English => {
                        format!("The differing {l} keys could not be read: {error}")
                    }
                    Language::Portuguese => {
                        format!("Não foi possível ler as chaves diferentes de {l}: {error}")
                    }
                };
                pad_note(m, err)
            }
            KeysState::Ready { table, lines } => {
                let found = diff.tables.iter().find(|k| k.table == *table);
                let total = found.map_or(0, cv::listed_keys);
                let mut list = v_flex().gap_2().p_1();
                for (li, line) in lines.iter().enumerate() {
                    let col = match line.change {
                        "added" => ok,
                        "removed" => err,
                        _ => warn,
                    };
                    let tag = div().w(px(64.)).flex_shrink_0().text_color(col);
                    let ttl = medium_xs(line.title().to_owned());
                    let key = line.name.is_some().then(|| muted_xs(line.key.clone(), cx));
                    let rhs = h_flex().flex_1().min_w(px(0.)).flex_wrap();
                    let t = cx.theme();
                    let img = match line.art {
                        Some(cv::DiffArtwork::Person(id)) => self.graphics.face(id).map(|p| {
                            crate::graphics::picture(
                                Some(p),
                                line.title(),
                                22.,
                                t.muted,
                                t.muted_foreground,
                            )
                        }),
                        Some(cv::DiffArtwork::Club(id)) => {
                            self.graphics.club_by_database_id(id).map(|p| {
                                crate::graphics::crest(
                                    Some(p),
                                    line.title(),
                                    22.,
                                    t.muted,
                                    t.muted_foreground,
                                )
                            })
                        }
                        None => None,
                    };
                    let rhs = rhs
                        .gap_x_3()
                        .items_center()
                        .children(img)
                        .child(ttl)
                        .children(key);
                    let head = h_flex().gap_3().items_start().text_xs();
                    let head = head.children([tag.child(self.tr(line.change)), rhs]);
                    let fs = line.fields.iter().enumerate();
                    let fs = fs.map(|(fi, f)| self.cf((li, fi), f, cx));
                    list = list.child(v_flex().gap_0p5().child(head).children(fs));
                }
                let cap = cv::cap_line_in(lines.len(), total, lang).map(|c| muted_xs(c, cx));
                let l = labels::label(table);
                let ttl = title_sm(match lang {
                    Language::English => format!("Differing {l} keys"),
                    Language::Portuguese => format!("Chaves diferentes de {l}"),
                });
                let hdr = h_flex().gap_3().items_center().flex_wrap();
                let sl = sc("compare-keys", true, &self.compare.keys_scroll, list);
                let col = v_flex().flex_1().min_h(px(140.)).gap_2();
                let col = col.child(hdr.child(ttl).children(cap)).child(sl);
                col.into_any_element()
            }
        }
    }
    fn cf(&self, id: (usize, usize), f: &cv::FieldLine, cx: &mut Context<Self>) -> AnyElement {
        let Some(long) = &f.long else {
            let m = muted_xs(f.text.clone(), cx).pl(px(76.));
            return m.into_any_element();
        };
        let ((li, fi), full) = (id, long.full.clone());
        let (exp, id_n) = (self.compare.is_expanded(li, fi), li * 64 + fi);
        let (fg, mf) = (cx.theme().foreground, cx.theme().muted_foreground);
        let mk_ft = || {
            on!(cx, move |t, cx| (
                t.compare.toggle_expanded(li, fi),
                cx.notify()
            ))
        };
        let txt = if exp { &long.expanded } else { &f.text }.clone();
        let body = div().id(("compare-field", id_n));
        let body = body.debug_selector(move || format!("compare-field-{li}-{fi}"));
        let body = body.cursor_pointer().hover(move |s| s.text_color(fg));
        let lbl = self.tr(["Show more", "Show less"][usize::from(exp)]);
        let tgl = btn(("compare-field-toggle", id_n), lbl, CGhost, mk_ft());
        let cpy = btn(
            ("compare-field-copy", id_n),
            self.tr("Copy value"),
            CGhost,
            move |_: &ClickEvent, _, cx: &mut App| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(full.clone()))
            },
        );
        let cpy = cpy.tooltip(self.tr("Copy the whole old -> new value"));
        let bx = v_flex().pl(px(76.)).gap_1().text_xs().text_color(mf);
        let acts = h_flex().gap_2().children([tgl, cpy]);
        let bx = bx.child(body.child(txt).on_click(mk_ft())).child(acts);
        bx.into_any_element()
    }
}
fn sep_row(s: &str, cx: &App) -> Div {
    let mut r = h_flex().flex_wrap().items_center().gap_x_1p5();
    r = r.text_xs().text_color(cx.theme().muted_foreground);
    let nw = |t: &str| div().whitespace_nowrap().child(t.to_owned());
    for (si, side) in s.split("  →  ").enumerate() {
        r = r.when(si > 0, |d| d.child(nw("→")));
        for (pi, p) in side.split("  ·  ").enumerate() {
            r = r.when(pi > 0, |d| d.child(nw("·"))).child(nw(p));
        }
    }
    r
}
fn render_picker_value(value: String, cx: &App) -> AnyElement {
    let Some((first, rest)) = value.split_once("  ·  ") else {
        let d = div().text_sm().flex_1().min_w(px(0.)).whitespace_nowrap();
        return d.child(value).into_any_element();
    };
    let head = div().min_w(px(0.)).text_sm();
    let head = head.font_weight(gpui::FontWeight::MEDIUM);
    let row = h_flex().flex_1().min_w(px(0.)).flex_wrap().items_center();
    let kids = [head.child(first.to_owned()), sep_row(rest, cx)];
    row.gap_x_2().gap_y_0p5().children(kids).into_any_element()
}
fn compare_counts_width() -> f32 {
    COMPARE_WIDTHS[1..].iter().sum::<f32>() + 8. * (COMPARE_WIDTHS.len() as f32 - 2.) + 8.
}
