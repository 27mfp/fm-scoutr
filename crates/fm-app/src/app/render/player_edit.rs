//! The staged edit panel inside the player profile.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::player_edit::{EditField, EditStatus as ES, PlayerEdit};
use Glyph as G;

fn pick<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn dsel(s: String, c: impl IntoElement) -> Div {
    div().debug_selector(move || s.clone()).child(c)
}

impl FmScoutr {
    fn edit_mut(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut PlayerEdit)) {
        self.player_edit.as_mut().map(f);
        cx.notify();
    }

    pub(crate) fn render_player_edit(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = self.player_edit.clone() else {
            return div().into_any_element();
        };
        let prefs = self.display_preferences.clone();
        let lang = prefs.language;
        let t = cx.theme();
        let (warn, ok, mf, bg) = (t.warning, t.success, t.muted_foreground, t.group_box);
        let info = self.selected_entry().and_then(|e| e.info.as_ref());
        let borrowed = matches!(info, Some(i) if !i.known_build);
        let busy = matches!(edit.status, ES::Applying | ES::Undoing);
        let done = matches!(edit.status, ES::Applied { .. } | ES::Undone { .. });
        let chg = edit.changed_count();
        let mut groups: Vec<&'static str> = Vec::new();
        for f in &edit.fields {
            (!groups.contains(&f.group)).then(|| groups.push(f.group));
        }
        let intro = self.tr("Editing fixed-width values only. Apply writes a new save copy and a journal; names, contracts and transfers remain read-only.");
        let mut body = v_flex().gap_3().pb_3().child(muted_xs(intro, cx));
        for grp in groups {
            let mut c = border_card(cx).gap_1().child(title_sm(self.tr(grp)));
            for (i, f) in edit.fields.iter().enumerate() {
                if f.group == grp {
                    c = c.child(self.edit_field(!busy, i, f, cx));
                }
            }
            body = body.child(c);
        }
        if edit.preview {
            let ls = edit.changed_fields().into_iter().map(|f| {
                let (o, s) = (f.display(f.original, &prefs), f.display(f.staged, &prefs));
                text_xs(format!("{}: {o} → {s}", i18n::tr(lang, &f.label)))
            });
            let c = border_card(cx).gap_1().border_color(warn).bg(bg);
            let h = title_sm(match lang {
                Language::English => format!("Preview · {chg} change(s)"),
                Language::Portuguese => format!("Pré-visualização · {chg} alteração(ões)"),
            });
            body = body.child(c.child(h).children(ls));
        }
        let status = match &edit.status {
            ES::Editing => div(),
            ES::Applying => {
                let d = self.tr("Writing a verified copy and its journal…");
                let m = self.player_edit_phase_line().unwrap_or_else(|| d.into());
                muted_xs(m, cx)
            }
            ES::Applied {
                output: o,
                journal: j,
                edits: n,
            } => {
                let out = o.clone();
                let fu = on!(cx, |t, cx| t.start_player_edit_undo(cx));
                let fl = on_w!(cx, move |t, w, cx| t.open_load_path_in_game(&out, w, cx));
                let ub = btn("undo-player-edit", self.tr("Undo this edit"), Outline, fu);
                let l_txt = self.tr("Load edited copy in Live Game");
                let lb = btn("load-player-edit-live", l_txt, Outline, fl);
                let u = tagged("player-edit-undo", ub);
                let l = tagged("player-edit-load-live", lb);
                let m = text_xs(match lang {
                    Language::English => format!("Wrote {n} edit(s) to {}", o.display()),
                    Language::Portuguese => {
                        format!("Gravada(s) {n} edição(ões) em {}", o.display())
                    }
                })
                .text_color(ok);
                let jl = j.as_ref().map(|p| {
                    muted_xs(
                        match lang {
                            Language::English => format!("Journal: {}", p.display()),
                            Language::Portuguese => format!("Registo: {}", p.display()),
                        },
                        cx,
                    )
                });
                let row = h_flex().gap_2().flex_wrap().children([u, l]);
                v_flex().gap_1().child(m).children(jl).child(row)
            }
            ES::Undoing => muted_xs(self.tr("Reversing the edit through its journal…"), cx),
            ES::Undone { output: o } => text_xs(match lang {
                Language::English => format!("Restored values into {}", o.display()),
                Language::Portuguese => format!("Valores restaurados em {}", o.display()),
            })
            .text_color(ok),
            ES::Failed(err) => danger_xs(err.clone(), cx),
        };
        let b_warn = (borrowed && !done).then(|| {
            let cf = edit.confirm_borrowed;
            let lbl = self.tr(pick(cf, "Borrowed layout confirmed", "I understand"));
            let f = on!(cx, |t, cx| t.edit_mut(cx, |e| e.confirm_borrowed = true));
            let cb = btn("confirm-borrowed-layout", lbl, Btn::toggle(cf), f);
            let msg = self.tr("This build has no registered layout. The save would be written with a borrowed layout; confirm you have a backup before applying.");
            let t = tagged("player-edit-borrowed-confirm", cb);
            card(cx).border_color(warn).children([text_xs(msg).text_color(warn), t])
        });
        let fp = on!(cx, |t, cx| t.edit_mut(cx, |e| e.preview = !e.preview));
        let pl = self.tr(pick(edit.preview, "Hide preview", "Preview"));
        let pb = btn("toggle-edit-preview", pl, Outline, fp).disabled(chg == 0);
        let fa = on!(cx, |t, cx| t.start_player_edit_apply(cx));
        let no_a = chg == 0 || busy || (borrowed && !edit.confirm_borrowed) || done;
        let al = self.tr("Apply to a copy");
        let ab = ibtn("apply-player-edit", G::Shield, al, Primary, fa).disabled(no_a);
        let fd = on!(cx, |t, cx| {
            (t.player_edit, t.edit_error) = (None, None);
            cx.notify();
        });
        let db = btn("discard-player-edit", self.tr("Discard"), Ghost, fd).disabled(busy);
        let fr = on!(cx, |t, cx| t.edit_mut(cx, PlayerEdit::reset_all));
        let rb = btn("reset-all-player-edit", self.tr("Reset all"), Ghost, fr);
        let col = pick(chg > 0, warn, mf);
        let cnt = text_xs(match lang {
            Language::English => format!("{chg} change(s) staged"),
            Language::Portuguese => format!("{chg} alteração(ões) preparada(s)"),
        })
        .text_color(col);
        let pt = tagged("player-edit-preview", pb);
        let at = tagged("player-edit-apply", ab);
        let rb = rb.disabled(chg == 0 || busy);
        let ctrls = h_flex().gap_2().items_center().flex_wrap();
        let ctrls = ctrls.children([cnt, pt, at]).children([db, rb]);
        let sc = div().id("player-edit-scroll").flex_1().min_h(px(0.));
        let sc = sc.overflow_y_scroll().child(body);
        let root = v_flex().debug_selector(|| String::from("player-edit-panel"));
        let root = root.flex_1().min_h(px(0.)).gap_2().child(sc);
        let root = root.children(b_warn).children([status, ctrls]);
        root.into_any_element()
    }

    fn edit_field(&mut self, ed: bool, ix: usize, f: &EditField, cx: &mut Context<Self>) -> Div {
        let chg = f.changed();
        let prefs = &self.display_preferences;
        let lang = prefs.language;
        let t = cx.theme();
        let (lcol, bg, bdr) = (
            pick(chg, t.warning, t.muted_foreground),
            t.group_box,
            t.border,
        );
        let lbl = text_xs(i18n::tr(lang, &f.label).to_owned())
            .flex_1()
            .min_w(px(0.));
        let was_s = match lang {
            Language::English => format!("was {}", f.display(f.original, prefs)),
            Language::Portuguese => format!("era {}", f.display(f.original, prefs)),
        };
        let was = chg.then(|| muted_xs(was_s, cx));
        let val = title_sm(f.display(f.staged, prefs)).w(px(104.));
        let mut row = h_flex().debug_selector(move || format!("edit-field-{ix}"));
        row = row.gap_2().items_center().py_1().px_1().rounded_sm();
        row = row.border_b_1().border_color(bdr).when(chg, |r| r.bg(bg));
        let lbl = ellipsis(lbl).text_color(lcol);
        row = row.child(lbl).children(was).child(val.text_right());
        let acts = [
            ("edit-dec", "−", !ed, Some(-1)),
            ("edit-inc", "+", !ed, Some(1)),
            ("edit-reset", self.tr("Reset"), !chg || !ed, None),
        ];
        for (key, lbl, off, d) in acts {
            let fn_c = on!(cx, move |t, cx| t.edit_mut(cx, |e| match d {
                Some(v) => e.nudge(ix, v),
                None => e.reset(ix),
            }));
            let b = btn((key, ix), lbl, Ghost, fn_c).disabled(off);
            row = row.child(dsel(format!("{key}-{ix}"), b));
        }
        row
    }
}
