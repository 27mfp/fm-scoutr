//! Renders the Saves view, and the empty state shown when no save is found.

use super::super::*;
use super::ui::{Btn::*, *};
use Glyph as G;
use saves_view as sv;

fn pick<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn shdr(g: G, t: &'static str, sub: Div, r: Vec<Button>, cx: &App) -> Div {
    let ic = small_icon(g, cx.theme().primary);
    let left = h_flex().gap_1p5().items_center().child(ic);
    let left = left.child(title_sm(t));
    let sub = sub.flex_1().min_w(px(120.));
    h_flex()
        .gap_x_3()
        .gap_y_1p5()
        .items_center()
        .flex_wrap()
        .children([left, sub])
        .children(r)
}
fn pad_row(msg: &'static str, xs: bool, cx: &App) -> AnyElement {
    let m = if xs {
        muted_xs(msg, cx)
    } else {
        muted_sm(msg, cx)
    };
    div().px_2().py_1().child(m).into_any_element()
}
fn rrow() -> Div {
    h_flex().gap_2().items_center().px_2().py_1().rounded_md()
}
fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}

impl FmScoutr {
    pub(crate) fn render_empty_saves(&self, cx: &mut Context<Self>) -> AnyElement {
        let f = on!(cx, |t, cx| t.choose_save_folder(cx));
        let b = Button::new("choose-save-folder").outline();
        let b = b.label(self.tr("Choose save folder")).on_click(f);
        let b = tagged("choose-save-folder", b.disabled(self.save_folder_pending));
        let msg = self.tr("Scoutr looks for .fm files in Football Manager’s usual save folders, including Steam/Proton and Documents. Choose a folder to search for this session.");
        let hint = muted_sm(msg, cx).max_w(px(420.)).text_center();
        let err = self
            .save_folder_error
            .as_ref()
            .map(|e| danger_xs(e.clone(), cx).text_sm());
        let root = v_flex().size_full().items_center().justify_center().gap_3();
        let root = root.children([title_lg(self.tr("No saves found")), hint, b]);
        root.children(err).into_any_element()
    }

    pub(crate) fn render_saves(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.display_preferences.language;
        let sp = &self.saves_pane;
        let (shows, backups, prunable) = (sp.shows_paths(), sp.backups(), sp.prunable());
        let (b_act, r_act, p_act) = (sp.backup_action(), sp.restore_action(), sp.prune_action());
        let cat_bytes = std::fs::metadata(&self.catalog_path).ok().map(|m| m.len());
        let cat_hdr = sv::catalog_heading_in(self.snapshots.len(), cat_bytes, prunable.len(), lang);
        let (restoring, warn) = (r_act.running(), cx.theme().warning);
        let mut rows = v_flex().gap_1();
        for (i, b) in backups.iter().enumerate() {
            let p = b.path.clone();
            let fr = on!(cx, move |t, cx| t.restore_backup(p.clone(), cx));
            let rb = btn(("restore", i), self.tr("Restore"), Outline, fr).disabled(restoring);
            let txt = ellipsis(div().text_sm().flex_1().min_w(px(0.)));
            let row_s = sv::backup_row(b, &self.display_preferences);
            rows = rows.child(rrow().gap_3().child(txt.child(row_s)).child(rb));
            if let Some(asked) = sp.confirm().filter(|a| a.backup == b.path) {
                let p = b.path.clone();
                let fa = on!(cx, move |t, cx| t.start_restore(p.clone(), true, cx));
                let ab = btn(("restore-anyway", i), self.tr("Restore anyway"), Danger, fa);
                let q = text_xs(asked.question(&self.display_preferences)).text_color(warn);
                let c = v_flex().gap_1().px_2().pb_2().child(q);
                rows = rows.child(c.child(ab.disabled(restoring)));
            }
        }
        let list = if backups.is_empty() {
            pad_row(
                self.tr("No copies of this save yet; Back up writes the first one."),
                false,
                cx,
            )
        } else {
            scroll_box("backup-rows", 260., rows).into_any_element()
        };
        let dl = self.tr(pick(
            shows,
            "Hide technical details",
            "Show technical details",
        ));
        let fp = on!(cx, |t, cx| {
            t.saves_pane.toggle_paths();
            cx.notify();
        });
        let pb = ibtn("backup-paths", G::Info, dl, Ghost, fp);
        let fb = on!(cx, |t, cx| t.start_backup(cx));
        let bb = btn("backup", self.tr("Back up"), Outline, fb).disabled(b_act.running());
        let bsub = tagged("backup-copies", muted_xs(sp.copies_label_in(lang), cx));
        let bh = shdr(G::Archive, self.tr("Backups"), bsub, vec![pb, bb], cx);
        let beff = muted_xs(sv::backup_effect_in(backup::DEFAULT_KEEP, lang), cx);
        let fel = shows.then(|| tagged("backup-folder", muted_xs(sp.folder_label(), cx)));
        let ferr = sp.folder_error().map(|e| danger_xs(e.to_owned(), cx));
        let rh =
            (!backups.is_empty()).then(|| tagged("restore-hint", muted_xs(sv::RESTORE_EFFECT, cx)));
        let bm = self.tr("Backing up: copying the save into its backup folder…");
        let rm = self.tr("Restoring: replacing the save with the copy…");
        let a1 = action_line(b_act, bm, self.tr("Backup stopped"), cx);
        let a2 = action_line(r_act, rm, self.tr("Restore stopped"), cx);
        let b_sec = card(cx).rounded_lg().children([bh, beff]).children(fel);
        let b_sec = b_sec.children(ferr).child(a1).child(list);
        let b_sec = b_sec.children(rh).child(a2);

        let ls = sv::snapshot_lines_formatted(prunable, &self.display_preferences);
        let d_els = ls.into_iter().map(|l| ellipsis(muted_xs(l, cx)));
        let doomed = v_flex().gap_0p5().children(d_els);
        let fpr = on!(cx, |t, cx| t.start_prune(cx));
        let fdr = on!(cx, |t, cx| t.start_prune_dry_run(cx));
        let no_p = p_act.running() || prunable.is_empty();
        let prb = btn("prune", self.tr("Prune"), Outline, fpr).disabled(no_p);
        let drb = btn("prune-dry-run", self.tr("Dry run"), Ghost, fdr).disabled(p_act.running());
        let psub = tagged("prune-heading", muted_xs(cat_hdr, cx));
        let ph = shdr(
            G::Database,
            self.tr("Prune catalog"),
            psub,
            vec![prb, drb],
            cx,
        );
        let peff = muted_xs(
            sv::prune_effect_in(sv::PRUNE_KEEP, prunable.len(), lang),
            cx,
        );
        let perr = sp
            .prunable_error()
            .map(|e| danger_xs(format!("The catalog could not be counted: {e}"), cx));
        let pm = self.tr("Pruning: deleting the snapshots and vacuuming the catalog…");
        let a3 = action_line(p_act, pm, self.tr("Prune stopped"), cx);
        let pbox = (!prunable.is_empty()).then(|| scroll_box("prunable", 180., doomed));
        let p_sec = card(cx).rounded_lg().children([ph, peff]);
        let p_sec = p_sec.children(perr).child(a3).children(pbox);

        let fl = on_w!(cx, |t, w, cx| t.open_load_selected_save_in_game(w, cx));
        let lbl = self.tr("Load in Live Game");
        let lb = ibtn("saves-load-live", G::Sparkles, lbl, Outline, fl);
        let sub = self.tr("copies of the selected save, catalog retention and edit undo history");
        let ic = small_icon(G::Archive, cx.theme().primary);
        let ttl_row = h_flex()
            .gap_2()
            .items_center()
            .child(ic)
            .child(title_lg(self.tr("Saves")));
        let title = v_flex()
            .flex_1()
            .min_w(px(180.))
            .gap_0p5()
            .child(ttl_row)
            .child(muted_xs(sub, cx));
        let top = h_flex().w_full().gap_3().items_center().justify_between();
        let top = top
            .flex_wrap()
            .children([title, tagged("saves-load-live", lb)]);
        let root = v_flex().id("saves-pane").flex_1().min_h(px(0.)).gap_3();
        let root = root.overflow_y_scroll().children([top, b_sec, p_sec]);
        let root = root.debug_selector(|| String::from("saves-pane"));
        root.child(self.render_edit_journals(cx)).into_any_element()
    }

    fn render_edit_journals(&self, cx: &mut Context<Self>) -> AnyElement {
        let (js, undoing) = (&self.edit_journals, &self.journal_undo_running);
        let ok = cx.theme().success;
        let outcome = self
            .journal_undo_outcome
            .as_ref()
            .map(|(_, res)| match res {
                Ok(r) => {
                    let (n, p, ms) = (r.edits, r.output.display(), r.ms);
                    text_xs(format!("Restored {n} field(s) into {p} in {ms:.0} ms")).text_color(ok)
                }
                Err(e) => danger_xs(e.clone(), cx),
            });
        let body = if js.is_empty() {
            let m = self.tr(
                "No edit journals yet. Player edits and squad presets record journals here for undo.",
            );
            pad_row(m, true, cx)
        } else {
            let mut rows = v_flex().gap_1();
            for (i, it) in js.iter().enumerate() {
                let (jp, op) = (it.path.clone(), it.output_path.clone());
                let jn = format!(" · {}", it.sample_fields.join(", "));
                let fs = pick(it.sample_fields.is_empty(), String::new(), jn);
                let disk = self.tr(pick(
                    it.output_exists,
                    "copy on disk",
                    "edited copy missing",
                ));
                let lbl = self.tr(pick(undoing.as_ref() == Some(&it.path), "Undoing…", "Undo"));
                let fu = on!(cx, move |t, cx| {
                    t.start_journal_undo(jp.clone(), op.clone(), cx);
                });
                let off = undoing.is_some() || !it.output_exists;
                let b = btn(("journal-undo", i), lbl, Outline, fu).disabled(off);
                let ts = format!("{} ({} edit(s){fs})", it.output_name, it.edit_count);
                let ss = format!("From {} · {} · {disk}", it.source_name, it.timestamp);
                let (t_el, s_el) = (ellipsis(medium_xs(ts)), ellipsis(muted_xs(ss, cx)));
                let col = v_flex().flex_1().min_w(px(0.)).gap_0p5();
                let tag = div().debug_selector(move || format!("journal-undo-{i}"));
                rows = rows.child(rrow().children([col.children([t_el, s_el]), tag.child(b)]));
            }
            scroll_box("edit-journals-scroll", 220., rows).into_any_element()
        };
        let fr = on!(cx, |t, cx| {
            t.start_journals_scan();
            cx.notify();
        });
        let rb = ibtn(
            "refresh-journals",
            G::Refresh,
            self.tr("Refresh"),
            Ghost,
            fr,
        );
        let jsub = muted_xs(
            match self.display_preferences.language {
                Language::English => format!("{} journal(s)", js.len()),
                Language::Portuguese => {
                    if js.len() == 1 {
                        String::from("1 registo")
                    } else {
                        format!("{} registos", js.len())
                    }
                }
            },
            cx,
        );
        let h = shdr(G::Clock, self.tr("Edit history & undo"), jsub, vec![rb], cx);
        let c = ds("saves-edit-journals", card(cx).rounded_lg());
        c.child(h).children(outcome).child(body).into_any_element()
    }
}
