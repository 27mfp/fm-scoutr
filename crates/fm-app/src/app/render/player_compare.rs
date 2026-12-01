//! The side-by-side player comparison overlay.
//!
//! Both profiles were already decoded for the drawer, so the pane is rendered from the catalog's
//! archived records: it never reopens the save and never writes anything.

use super::super::*;
use crate::player_compare::{ComparePlayer, Higher, PlayerComparison, higher};

impl FmScoutr {
    pub(crate) fn render_player_comparison(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(comparison) = self.player_comparison.clone() else {
            return div().into_any_element();
        };
        let width = f32::from(window.viewport_size().width)
            - sidebar_width(window, self.sidebar_collapsed)
            - 44.;
        let narrow = width < 720.;
        let groups = comparison.groups();

        let header = h_flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                v_flex().gap_1().child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Player comparison"),
                ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .debug_selector(|| String::from("swap-player-comparison"))
                            .child(
                                Button::new("swap-player-comparison")
                                    .small()
                                    .outline()
                                    .icon(Glyph::Compare)
                                    .label("Swap")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        if let Some(comparison) = this.player_comparison.as_mut() {
                                            comparison.swap();
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("player-comparison-close"))
                            .child(
                                Button::new("close-player-comparison")
                                    .small()
                                    .ghost()
                                    .icon(Glyph::ArrowLeft)
                                    .label("Close")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.player_comparison = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );

        let identities = if narrow {
            v_flex()
                .gap_2()
                .child(identity_card(&comparison.left, &self.graphics, cx))
                .child(identity_card(&comparison.right, &self.graphics, cx))
                .into_any_element()
        } else {
            h_flex()
                .gap_3()
                .items_start()
                .child(div().flex_1().min_w(px(0.)).child(identity_card(
                    &comparison.left,
                    &self.graphics,
                    cx,
                )))
                .child(div().flex_1().min_w(px(0.)).child(identity_card(
                    &comparison.right,
                    &self.graphics,
                    cx,
                )))
                .into_any_element()
        };

        let mut context = v_flex().gap_1();
        for (label, left, right) in context_rows(&comparison, &self.display_preferences) {
            // Age is a fact, not a merit: neither side is marked as the better one.
            let higher = if label == "Age" {
                Higher::Equal
            } else {
                higher_text(&left, &right)
            };
            context = context.child(value_row(&label, &left, &right, higher, cx));
        }

        let mut attributes = v_flex().gap_3();
        for group in &groups {
            attributes = attributes.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .pt_2()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(group.label.to_uppercase()),
                    )
                    .children(group.rows.iter().map(|row| {
                        value_row(
                            &row.label,
                            &display_rating(row.left),
                            &display_rating(row.right),
                            higher(row.left, row.right),
                            cx,
                        )
                    })),
            );
        }

        let body = v_flex()
            .id("player-comparison-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap_3()
            .child(identities)
            .child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Profile & contract"),
                    )
                    .child(context),
            )
            .child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(attributes),
            );

        v_flex()
            .debug_selector(|| String::from("player-comparison-popup"))
            .absolute()
            .inset_0()
            .occlude()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(header)
            // The players' names stay above the scrolling rows, so a row far down still says
            // which column is whose.
            .child(
                div()
                    .debug_selector(|| String::from("player-comparison-columns"))
                    .px_3()
                    .child(context_header(&comparison, cx)),
            )
            .child(body)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Read-only comparison from the selected imported snapshot. \
                         Missing values stay unavailable; they are not shown as zero.",
                    ),
            )
            .into_any_element()
    }
}

fn identity_card(
    player: &ComparePlayer,
    graphics: &crate::graphics::Graphics,
    cx: &App,
) -> AnyElement {
    let portrait = crate::graphics::picture(
        player.unique_id.and_then(|uid| graphics.face(uid)),
        &player.name,
        56.,
        cx.theme().muted,
        cx.theme().muted_foreground,
    );
    let mut club = v_flex().gap_1();
    if let Some(name) = &player.club {
        club = club.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(crate::graphics::crest(
                    player.club_uid.and_then(|uid| graphics.club(uid)),
                    name,
                    18.,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                ))
                .child(div().text_sm().truncate().child(name.clone())),
        );
    }
    h_flex()
        .gap_3()
        .items_center()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().group_box)
        .child(portrait)
        .child(
            v_flex()
                .gap_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .child(player.name.clone()),
                )
                .child(club),
        )
        .into_any_element()
}

fn context_header(comparison: &PlayerComparison, cx: &App) -> AnyElement {
    h_flex()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().w(px(132.)).flex_shrink_0())
        .children([&comparison.left.name, &comparison.right.name].map(|name| {
            // Right-aligned like the values under it.
            div()
                .flex_1()
                .min_w(px(0.))
                .text_xs()
                .text_right()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .truncate()
                .child(name.clone())
        }))
        .into_any_element()
}

fn context_rows(
    comparison: &PlayerComparison,
    preferences: &crate::preferences::Preferences,
) -> Vec<(String, String, String)> {
    let left = &comparison.left;
    let right = &comparison.right;
    let mut rows = Vec::new();
    rows.push((
        String::from("Age"),
        left.age.map_or_else(|| "—".into(), |age| age.to_string()),
        right.age.map_or_else(|| "—".into(), |age| age.to_string()),
    ));
    rows.push((
        String::from("Current ability"),
        left.current_ability.to_string(),
        right.current_ability.to_string(),
    ));
    rows.push((
        String::from("Potential ability"),
        left.potential_ability
            .map_or_else(|| "—".into(), |value| value.to_string()),
        right
            .potential_ability
            .map_or_else(|| "—".into(), |value| value.to_string()),
    ));
    rows.push((
        String::from("Position"),
        if left.position.is_empty() {
            "—".into()
        } else {
            left.position.clone()
        },
        if right.position.is_empty() {
            "—".into()
        } else {
            right.position.clone()
        },
    ));
    rows.push((
        String::from("Wage"),
        wage_or_unavailable(left.wage, preferences),
        wage_or_unavailable(right.wage, preferences),
    ));
    rows.push((
        String::from("Contract end"),
        date_or_unavailable(left.contract_end.as_deref(), preferences),
        date_or_unavailable(right.contract_end.as_deref(), preferences),
    ));
    rows.push((
        String::from("Transfer value"),
        money_or_unavailable(left.transfer_value, preferences),
        money_or_unavailable(right.transfer_value, preferences),
    ));
    rows.push((
        String::from("Height"),
        left.height_cm
            .map_or_else(|| "—".into(), |height| format!("{height} cm")),
        right
            .height_cm
            .map_or_else(|| "—".into(), |height| format!("{height} cm")),
    ));
    rows.push((
        String::from("Preferred foot"),
        left.preferred_foot.unwrap_or("—").into(),
        right.preferred_foot.unwrap_or("—").into(),
    ));
    rows
}

fn money_or_unavailable(
    value: Option<u64>,
    preferences: &crate::preferences::Preferences,
) -> String {
    value.map_or_else(|| "—".into(), |value| preferences.money(value as i64))
}

fn wage_or_unavailable(
    value: Option<u64>,
    preferences: &crate::preferences::Preferences,
) -> String {
    value.map_or_else(|| "—".into(), |value| preferences.wage(value as i64))
}

fn date_or_unavailable(
    date: Option<&str>,
    preferences: &crate::preferences::Preferences,
) -> String {
    date.map_or_else(|| "—".into(), |date| preferences.game_date_text(date))
}

fn display_rating(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |value| value.to_string())
}

fn higher_text(left: &str, right: &str) -> Higher {
    match (left.parse::<f64>(), right.parse::<f64>()) {
        (Ok(left), Ok(right)) if left > right => Higher::Left,
        (Ok(left), Ok(right)) if right > left => Higher::Right,
        (Ok(_), Ok(_)) => Higher::Equal,
        (Ok(_), Err(_)) => Higher::Left,
        (Err(_), Ok(_)) => Higher::Right,
        _ => Higher::Neither,
    }
}

fn value_row(label: &str, left: &str, right: &str, higher: Higher, cx: &App) -> AnyElement {
    let (left_color, right_color) = match higher {
        Higher::Left => (cx.theme().success, cx.theme().muted_foreground),
        Higher::Right => (cx.theme().muted_foreground, cx.theme().success),
        Higher::Equal => (cx.theme().foreground, cx.theme().foreground),
        Higher::Neither => (cx.theme().muted_foreground, cx.theme().muted_foreground),
    };
    let marker = |side: Higher, want: Higher| {
        if side == want { "▲" } else { "" }
    };
    h_flex()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .w(px(132.))
                .flex_shrink_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .truncate()
                .child(label.to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_sm()
                .text_right()
                .text_color(left_color)
                .child(format!("{} {}", marker(higher, Higher::Left), left)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_sm()
                .text_right()
                .text_color(right_color)
                .child(format!("{} {}", marker(higher, Higher::Right), right)),
        )
        .into_any_element()
}
