//! The side-by-side player comparison overlay.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::graphics::{crest, picture};
use crate::player_compare::{ComparePlayer as CP, Higher, PlayerComparison as PC, higher};
use Glyph as G;

fn trim_end<'a>(s: &'a str, ps: &[&str]) -> Option<&'a str> {
    ps.iter().find_map(|x| s.strip_suffix(x)).map(str::trim_end)
}

impl FmScoutr {
    pub(crate) fn render_player_comparison(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(comp) = self.player_comparison.clone() else {
            return div().into_any_element();
        };
        let narrow = self.table_room(w, cx) < 720.;
        let groups = comp.groups();
        let fs = on!(cx, |t, cx| {
            t.player_comparison.as_mut().map(PC::swap);
            cx.notify();
        });
        let fc = on!(cx, |t, cx| {
            t.player_comparison = None;
            cx.notify();
        });
        let sw_b = ibtn(
            "swap-player-comparison",
            G::Compare,
            self.tr("Swap"),
            Outline,
            fs,
        );
        let cl_b = ibtn(
            "close-player-comparison",
            G::ArrowLeft,
            self.tr("Close"),
            Ghost,
            fc,
        );
        let a1 = tagged("swap-player-comparison", sw_b);
        let a2 = tagged("player-comparison-close", cl_b);
        let rh = h_flex().gap_2().items_center().children([a1, a2]);
        let hdr = h_flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_3();
        let hdr = hdr.children([title_lg(self.tr("Player comparison")), rh]);
        let lc = id_card(&comp.left, &self.graphics, cx);
        let rc = id_card(&comp.right, &self.graphics, cx);
        let ids = if narrow {
            v_flex().gap_2().children([lc, rc])
        } else {
            let wrap = |c| div().flex_1().min_w(px(0.)).child(c);
            let ks = [wrap(lc), wrap(rc)];
            h_flex().gap_3().items_start().children(ks)
        };
        let p = &self.display_preferences;
        let lang = p.language;
        let r = |key: &'static str, f: fn(&CP, &Preferences) -> Option<String>| {
            let a = f(&comp.left, p).unwrap_or_else(|| "—".into());
            let b = f(&comp.right, p).unwrap_or_else(|| "—".into());
            let h = if key == "Age" {
                Higher::Equal
            } else {
                higher_text(&a, &b)
            };
            value_row(i18n::tr(lang, key), &a, &b, h, cx)
        };
        let ctx_rows = [
            r("Age", |q, _| q.age.map(|v| v.to_string())),
            r("Current ability", |q, _| {
                Some(format!("{}", q.current_ability))
            }),
            r("Potential ability", |q, _| {
                q.potential_ability.map(|v| format!("{v}"))
            }),
            r("Position", |q, _| {
                (!q.position.is_empty()).then(|| q.position.clone())
            }),
            r("Wage", |q, p| q.wage.map(|v| p.wage(v as i64))),
            r("Contract end", |q, p| {
                q.contract_end.as_deref().map(|s| p.game_date_text(s))
            }),
            r("Transfer value", |q, p| {
                q.transfer_value.map(|v| p.money(v as i64))
            }),
            r("Height", |q, _| q.height_cm.map(|h| format!("{h} cm"))),
            r("Preferred foot", |q, p| {
                q.preferred_foot.map(|f| i18n::tr(p.language, f).to_owned())
            }),
        ];
        let mut attrs = v_flex().gap_3();
        let t = cx.theme();
        let (mf, bg, bdr) = (t.muted_foreground, t.background, t.border);
        let dr = |v: Option<u64>| v.map_or_else(|| "—".into(), |n| n.to_string());
        for g in &groups {
            let h = bold_xs(i18n::tr(lang, g.label).to_uppercase())
                .pt_2()
                .text_color(mf);
            let rs = g.rows.iter().map(|r| {
                let (a, b) = (dr(r.left), dr(r.right));
                let lbl = if r.label == "Balance" {
                    match lang {
                        Language::English => "Balance",
                        Language::Portuguese => "Equilíbrio",
                    }
                } else {
                    i18n::tr(lang, &r.label)
                };
                value_row(lbl, &a, &b, higher(r.left, r.right), cx)
            });
            attrs = attrs.child(v_flex().gap_1().child(h).children(rs));
        }
        let cl = v_flex().gap_1().children(ctx_rows);
        let ctx_c = border_card(cx)
            .gap_1()
            .child(title_sm(self.tr("Profile & contract")))
            .child(cl);
        let attr_c = border_card(cx).gap_1().child(attrs);
        let body = v_flex().id("player-comparison-scroll").flex_1();
        let body = body.min_h(px(0.)).overflow_y_scroll().gap_3();
        let body = body.children([ids, ctx_c, attr_c]);
        let col_hdrs = [&comp.left.name, &comp.right.name]
            .map(|n| ellipsis(bold_xs(n.clone()).flex_1().min_w(px(0.))).text_right());
        let pad = div().w(px(132.)).flex_shrink_0();
        let ch = h_flex().gap_2().py_1().border_b_1().border_color(bdr);
        let ch = ch.child(pad).children(col_hdrs);
        let cols = div().debug_selector(|| String::from("player-comparison-columns"));
        let note = self.tr("Read-only comparison from the selected imported snapshot. Missing values stay unavailable; they are not shown as zero.");
        let root = v_flex().debug_selector(|| String::from("player-comparison-popup"));
        let root = root.absolute().inset_0().occlude().gap_3().p_4();
        let root = root.bg(bg).border_l_1().border_color(bdr);
        let root = root.children([hdr, cols.px_3().child(ch)]).child(body);
        root.child(muted_xs(note, cx)).into_any_element()
    }
}

fn id_card(p: &CP, g: &crate::graphics::Graphics, cx: &App) -> Div {
    let t = cx.theme();
    let (m, mf, bdr, gb) = (t.muted, t.muted_foreground, t.border, t.group_box);
    let pic = picture(p.unique_id.and_then(|u| g.face(u)), &p.name, 56., m, mf);
    let club = p.club.as_ref().map(|n| {
        let cr = crest(p.club_uid.and_then(|u| g.club(u)), n, 18., m, mf);
        let nm = ellipsis(div().text_sm()).child(n.clone());
        h_flex().gap_2().items_center().child(cr).child(nm)
    });
    let nm = ellipsis(title_sm(p.name.clone()));
    let info = v_flex().gap_1().min_w(px(0.)).child(nm).children(club);
    let row = h_flex().gap_3().items_center().p_3().rounded_lg();
    let row = row.border_1().border_color(bdr).bg(gb);
    row.child(pic).child(info)
}

fn parse_num(raw: &str) -> Option<f64> {
    let mut s = raw.trim();
    s = trim_end(s, &["/wk", "/mo", "/yr"]).unwrap_or(s);
    if let Some(r) = trim_end(s, &["%", "cm", "kg", " raw"]) {
        s = r;
    } else if let Some((h, t)) = s.rsplit_once(' ')
        && (2..=4).contains(&t.len())
        && t.bytes().all(|b| b.is_ascii_uppercase())
    {
        s = h.trim_end();
    }
    for p in ["US$", "A$", "C$", "R$"] {
        if let Some(r) = s.strip_prefix(p) {
            s = r.trim_start();
            break;
        }
    }
    let cur = |c| "€£$¥₹₩₽₺₴₫₪₱₡฿₦₲₵₸₼₾¤¢".contains(c);
    s = s.strip_prefix(cur).unwrap_or(s).trim_start();
    let (mult, s) = match s.as_bytes() {
        [.., b'0'..=b'9', b'K' | b'k'] => (1e3, &s[..s.len() - 1]),
        [.., b'0'..=b'9', b'M' | b'm'] => (1e6, &s[..s.len() - 1]),
        [.., b'0'..=b'9', b'B' | b'b'] => (1e9, &s[..s.len() - 1]),
        _ => (1.0, s),
    };
    let (sign, rest) = s.strip_prefix(['+', '-']).map_or(("", s), |r| (&s[..1], r));
    let bs = rest.as_bytes();
    let ok = bs.iter().any(u8::is_ascii_digit)
        && bs.iter().all(|b| b.is_ascii_digit() || b",.".contains(b))
        && bs.iter().filter(|&&b| b == b'.').count() <= 1;
    let v = ok.then(|| {
        format!("{sign}{}", rest.replace(',', ""))
            .parse::<f64>()
            .ok()
    })?? * mult;
    f64::is_finite(v).then_some(v)
}

fn higher_text(l: &str, r: &str) -> Higher {
    use Higher::*;
    match (parse_num(l), parse_num(r)) {
        (Some(a), Some(b)) if a > b => Left,
        (Some(a), Some(b)) if b > a => Right,
        (Some(_), Some(_)) => Equal,
        (Some(_), None) => Left,
        (None, Some(_)) => Right,
        (None, None) => Neither,
    }
}

fn value_row(label: &str, left: &str, right: &str, h: Higher, cx: &App) -> Div {
    let t = cx.theme();
    let (ok, fg, mf, bdr) = (t.success, t.foreground, t.muted_foreground, t.border);
    let (lc, rc) = match h {
        Higher::Left => (ok, mf),
        Higher::Right => (mf, ok),
        Higher::Equal => (fg, fg),
        Higher::Neither => (mf, mf),
    };
    let cell = |w: Higher, v: &str, c| {
        let mk = if h == w { "▲" } else { "" };
        let d = div().flex_1().min_w(px(0.)).text_sm().text_right();
        d.text_color(c).child(format!("{mk} {v}"))
    };
    let lbl = muted_xs(label.to_owned(), cx).w(px(132.)).flex_shrink_0();
    let (c1, c2) = (cell(Higher::Left, left, lc), cell(Higher::Right, right, rc));
    let row = h_flex().gap_2().py_1().border_b_1().border_color(bdr);
    row.children([ellipsis(lbl), c1, c2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_text_compares_currency_wages_heights_percentages_and_raw_numbers() {
        assert_eq!(higher_text("€1,234,000", "€950,000"), Higher::Left);
        assert_eq!(higher_text("£95,000/wk", "£120,000/wk"), Higher::Right);
        assert_eq!(higher_text("1,234,567 EUR", "1,234,567 EUR"), Higher::Equal);
        assert_eq!(higher_text("12,345 raw", "9,999 raw"), Higher::Left);
        assert_eq!(higher_text("52,000 raw/yr", "60,000 raw/yr"), Higher::Right);
        assert_eq!(higher_text("€1.5M", "€900K"), Higher::Left);
        assert_eq!(higher_text("185 cm", "178 cm"), Higher::Left);
        assert_eq!(higher_text("178 cm", "178 cm"), Higher::Equal);
        assert_eq!(higher_text("92%", "88%"), Higher::Left);
        assert_eq!(higher_text("88.5%", "91.2%"), Higher::Right);
        assert_eq!(higher_text("155", "142"), Higher::Left);
    }

    #[test]
    fn higher_text_handles_missing_placeholders_and_non_numeric_fields() {
        assert_eq!(higher_text("€1,234,000", "—"), Higher::Left);
        assert_eq!(higher_text("—", "185 cm"), Higher::Right);
        assert_eq!(higher_text("—", "—"), Higher::Neither);
        assert_eq!(higher_text("unavailable", "£50,000/wk"), Higher::Right);
        assert_eq!(higher_text("30/06/2029", "30/06/2028"), Higher::Neither);
        assert_eq!(higher_text("2029-06-30", "2028-06-30"), Higher::Neither);
        assert_eq!(higher_text("30 Jun 2029", "30 Jun 2028"), Higher::Neither);
        assert_eq!(higher_text("DC, DM", "ST"), Higher::Neither);
        assert_eq!(higher_text("Left", "Right"), Higher::Neither);
    }
}
