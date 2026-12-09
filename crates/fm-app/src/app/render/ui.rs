//! Compact, composable GPUI UI primitives shared across `app/render/`.

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, Hsla, IntoElement,
    MouseButton, SharedString, Stateful, Window, div, prelude::*, px, relative,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{ActiveTheme, Icon, Selectable as _, Sizable, h_flex, v_flex};

use crate::app::FmScoutr;
use crate::icons::Glyph;

#[derive(Clone, Copy)]
pub(crate) enum Btn {
    Primary,
    Outline,
    Ghost,
    Danger,
    CPrimary,
    COutline,
    CGhost,
}

impl Btn {
    pub(crate) fn toggle(active: bool) -> Self {
        if active { Self::Primary } else { Self::Outline }
    }
    pub(crate) fn tab(active: bool) -> Self {
        if active { Self::CPrimary } else { Self::CGhost }
    }
    pub(crate) fn ctoggle(active: bool) -> Self {
        if active {
            Self::CPrimary
        } else {
            Self::COutline
        }
    }
    fn build(self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
        let b = Button::new(id).small().label(label.into());
        match self {
            Self::Primary => b.primary(),
            Self::Outline => b.outline(),
            Self::Ghost => b.ghost(),
            Self::Danger => b.danger(),
            Self::CPrimary => b.compact().primary(),
            Self::COutline => b.compact().outline(),
            Self::CGhost => b.compact().ghost(),
        }
    }
}

pub(crate) fn btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: Btn,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    style.build(id, label).on_click(on_click)
}

pub(crate) fn ibtn(
    id: impl Into<ElementId>,
    glyph: Glyph,
    label: impl Into<SharedString>,
    style: Btn,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    style.build(id, label).icon(glyph).on_click(on_click)
}

pub(crate) fn tbtn(
    selector: &'static str,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: Btn,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    tagged(selector, btn(id, label, style, on_click))
}

pub(crate) fn text_xs(s: impl Into<SharedString>) -> Div {
    div().text_xs().child(s.into())
}
/// Single-line truncation that renders an ellipsis cleanly in GPUI 0.2.2 (unlike `.truncate()`,
/// which sets `whitespace_nowrap()` and hits a layout-cache bug that clips mid-character).
pub(crate) fn ellipsis(d: Div) -> Div {
    d.overflow_hidden().line_clamp(1).text_ellipsis()
}
pub(crate) fn muted_xs(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
pub(crate) fn muted_sm(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(s.into())
}
pub(crate) fn danger_xs(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(s.into())
}
pub(crate) fn bold_xs(s: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
pub(crate) fn medium_xs(s: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(s.into())
}
pub(crate) fn title_sm(s: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
pub(crate) fn title_lg(s: impl Into<SharedString>) -> Div {
    div()
        .text_lg()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
pub(crate) fn h_rule(cx: &App) -> Div {
    div().h(px(1.)).w_full().bg(cx.theme().border)
}

pub(crate) fn pill(s: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(cx.theme().secondary)
        .text_xs()
        .child(s.into())
}

pub(crate) fn tinted_pill(s: impl Into<SharedString>, bg: Hsla, fg: Hsla) -> Div {
    div()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(bg)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(s.into())
}

pub(crate) fn card(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .p_3()
        .rounded_md()
        .bg(cx.theme().group_box)
        .border_1()
        .border_color(cx.theme().border)
}

pub(crate) fn card_lg(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .p_4()
        .rounded_lg()
        .bg(cx.theme().group_box)
        .border_1()
        .border_color(cx.theme().border)
}

pub(crate) fn border_card(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
}

pub(crate) fn row_box(cx: &App) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .px_2()
        .py_1()
        .rounded_sm()
        .bg(cx.theme().background)
}

pub(crate) fn scroll_box(
    id: impl Into<ElementId>,
    max_h: f32,
    child: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .child(child)
}

pub(crate) fn kv_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .justify_between()
        .py_0p5()
        .child(muted_xs(label, cx).flex_shrink_0())
        .child(medium_xs(value).truncate())
}

pub(crate) fn metric_chip(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    v_flex()
        .px_2()
        .py_1()
        .rounded_sm()
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .child(muted_xs(label, cx))
        .child(bold_xs(value))
}

pub(crate) fn bar_track(
    fraction: f32,
    width: Option<f32>,
    height: f32,
    fill: Hsla,
    cx: &App,
) -> Div {
    let track = div().h(px(height)).rounded_full().bg(cx.theme().muted);
    let track = match width {
        Some(w) => track.w(px(w)),
        None => track.flex_1(),
    };
    track.child(
        div()
            .h_full()
            .rounded_full()
            .w(relative(fraction.clamp(0.0, 1.0)))
            .bg(fill),
    )
}

pub(crate) fn small_icon(glyph: Glyph, color: Hsla) -> Icon {
    Icon::new(glyph)
        .with_size(gpui_component::Size::Small)
        .text_color(color)
}

/// The logo and colour that stand for a chat agent (`claude`, `codex`, `gemini`, anything else
/// is a custom command). The Chat's selector, its conversation list and Settings share it.
pub(crate) fn agent_mark(id: &str, cx: &App) -> (Glyph, Hsla) {
    let theme = cx.theme();
    match id {
        "claude" => (Glyph::BrandClaude, gpui::rgb(0xD97757).into()),
        "codex" => (Glyph::BrandOpenAi, theme.foreground),
        "gemini" => (Glyph::BrandGemini, gpui::rgb(0x8E75B2).into()),
        _ => (Glyph::Terminal, theme.muted_foreground),
    }
}

/// An agent's logo in its colour.
pub(crate) fn agent_logo(id: &str, size: gpui_component::Size, cx: &App) -> Icon {
    let (glyph, color) = agent_mark(id, cx);
    Icon::new(glyph).with_size(size).text_color(color)
}

pub(crate) fn status_dot(connected: bool, cx: &App) -> Div {
    let color = if connected {
        cx.theme().success
    } else {
        cx.theme().muted_foreground
    };
    div().w(px(8.)).h(px(8.)).rounded_full().bg(color)
}

pub(crate) fn tagged(selector: &'static str, child: impl IntoElement) -> Div {
    div()
        .debug_selector(move || String::from(selector))
        .child(child)
}

pub(crate) fn section_header(title: impl Into<SharedString>, right: Option<AnyElement>) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .justify_between()
        .flex_wrap()
        .child(bold_xs(title))
        .children(right)
}

pub(crate) fn drawer_width_for(main_width: f32, target: f32) -> (f32, bool) {
    let full = main_width - target < 240.;
    (if full { main_width.max(210.) } else { target }, full)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn drawer(
    backdrop_sel: &'static str,
    popup_sel: &'static str,
    width: f32,
    full_width: bool,
    bg_overlay: Hsla,
    children: impl IntoIterator<Item = AnyElement>,
    on_close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let panel = v_flex()
        .debug_selector(move || String::from(popup_sel))
        .occlude()
        .w(px(width))
        .when(full_width, |p| p.flex_1())
        .h_full()
        .gap_2()
        .p_4()
        .bg(cx.theme().background)
        .border_l_1()
        .border_color(cx.theme().border)
        .children(children);
    div()
        .debug_selector(move || String::from(backdrop_sel))
        .absolute()
        .inset_0()
        .flex()
        .justify_end()
        .child(
            div()
                .occlude()
                .flex_1()
                .h_full()
                .bg(bg_overlay)
                .on_mouse_down(MouseButton::Left, on_close),
        )
        .child(panel)
        .into_any_element()
}

impl FmScoutr {
    pub(crate) fn manage_select_btn(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        action: &'static str,
        args: serde_json::Value,
        primary: bool,
        ghost: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let style = if primary {
            Btn::Primary
        } else if ghost {
            Btn::Ghost
        } else {
            Btn::Outline
        };
        btn(
            id,
            label,
            style,
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select_manage_action(action, Some(&args), false, window, cx);
            }),
        )
        .into_any_element()
    }
}

/// An icon-only button; its tooltip says what the label would have.
pub(crate) fn icon_btn(
    id: impl Into<ElementId>,
    glyph: Glyph,
    tip: impl Into<SharedString>,
    on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let b = Button::new(id).small().ghost().icon(glyph);
    b.tooltip(tip.into()).selected(on).on_click(on_click)
}

/// A plain-text tooltip on an element that already has an id.
pub(crate) fn with_tip(el: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    el.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(w, cx))
}

/// A small tinted tag with a leading icon, such as the amber "Not imported yet".
pub(crate) fn tag_icon(glyph: Glyph, text: impl Into<SharedString>, color: Hsla) -> Div {
    let el = h_flex().gap_1().items_center().flex_shrink_0();
    let el = el.px_1p5().py_0p5().rounded_full().bg(color.opacity(0.14));
    let el = el
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color);
    el.child(small_icon(glyph, color)).child(text.into())
}

/// A left-aligned navigation row (icon, label, optional status dot) for the sidebar footer.
pub(crate) fn nav_row(
    id: impl Into<ElementId>,
    glyph: Glyph,
    label: impl Into<SharedString>,
    active: bool,
    dot: Option<Div>,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = cx.theme();
    let (hv, bg, fg) = (t.list_hover, t.list_active, t.foreground);
    let color = if active { fg } else { t.muted_foreground };
    let row = h_flex().id(id).w_full().gap_2().px_2().py_1p5();
    let row = row.items_center().rounded_md().cursor_pointer();
    let row = row
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color);
    let row = row
        .hover(move |s| s.bg(hv).text_color(fg))
        .on_click(on_click);
    let row = row.when(active, |r| r.bg(bg).text_color(fg));
    let lbl = div().flex_1().min_w(px(0.)).child(label.into());
    row.child(small_icon(glyph, color)).child(lbl).children(dot)
}
