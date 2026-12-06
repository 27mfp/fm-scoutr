//! The staff drawer: a read-only panel over the Staff table with the staff member's portrait,
//! summary metrics, live shortcuts and archived fields under headings.
//! The table stays mounted underneath, so closing keeps its scroll.
use super::super::*;
use super::player_profile_sections::readable;
use crate::staff_profile::{Detail, Group};

impl FmScoutr {
    pub(crate) fn render_staff_profile(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(profile) = self.staff_profile.clone() else {
            return div().into_any_element();
        };
        let main_width = f32::from(window.viewport_size().width)
            - sidebar_width(window, self.sidebar_collapsed)
            - 36.;
        let target_width = 500.;
        let full_width = main_width - target_width < 240.;
        let width = if full_width {
            main_width.max(210.)
        } else {
            target_width
        };

        // --- Fixed Compact Top Bar ---
        let top_bar = h_flex()
            .gap_2()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .debug_selector(|| String::from("staff-profile-close"))
                            .flex_shrink_0()
                            .child(
                                Button::new("close-staff-profile")
                                    .ghost()
                                    .small()
                                    .compact()
                                    .icon(Glyph::ArrowLeft)
                                    .label("Back")
                                    .tooltip("Return to the staff table")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.close_staff_profile(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(profile.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("STAFF"),
            );

        // --- Rich Visual Hero Header (inside scroll so fields are never starved) ---
        let portrait = crate::graphics::picture(
            profile.unique_id.and_then(|id| self.graphics.face(id)),
            &profile.name,
            64.,
            cx.theme().muted,
            cx.theme().muted_foreground,
        );

        let mut hero_info = v_flex().flex_1().min_w(px(0.)).gap_1().child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .child(profile.name.clone()),
                )
                .when_some(profile.job.clone(), |row, job| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(cx.theme().primary.opacity(0.14))
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(readable(cx.theme().primary, cx))
                            .child(job),
                    )
                }),
        );

        if let Some(club) = &profile.club_name {
            hero_info = hero_info.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Icon::new(Glyph::Building)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_sm()
                            .truncate()
                            .child(club.clone()),
                    ),
            );
        }

        let mut meta = h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .text_xs()
            .text_color(cx.theme().muted_foreground);
        if let Some(nation) = &profile.nation {
            meta = meta.child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Icon::new(Glyph::Globe)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(nation.clone()),
            );
        }
        if let Some(age) = profile.age {
            meta = meta.child(format!("Age {age}"));
        }
        meta = meta.child(format!("ID · {}", profile.uid));
        hero_info = hero_info.child(meta);

        let hero_header = h_flex()
            .gap_3()
            .items_center()
            .child(portrait)
            .child(hero_info);

        // --- KPI Pills Strip (CA / PA / Wage / Contract End) ---
        let has_kpis = profile.ca.is_some()
            || profile.pa.is_some()
            || profile.wage.is_some()
            || profile.contract_end.is_some();
        let kpi_strip = has_kpis.then(|| {
            let ca_color = profile.ca.and_then(|ca| {
                if ca >= 150 {
                    Some(readable(cx.theme().warning, cx))
                } else if ca >= 125 {
                    Some(readable(cx.theme().success, cx))
                } else if ca >= 100 {
                    Some(readable(cx.theme().primary, cx))
                } else {
                    None
                }
            });
            let pa_color = profile.pa.and_then(|pa| {
                if pa >= 160 {
                    Some(readable(cx.theme().warning, cx))
                } else if pa >= 135 {
                    Some(readable(cx.theme().success, cx))
                } else {
                    None
                }
            });
            h_flex()
                .gap_1p5()
                .flex_wrap()
                .child(staff_kpi_tile(
                    None,
                    "CA",
                    profile
                        .ca
                        .map_or_else(|| String::from("—"), |v| v.to_string()),
                    ca_color,
                    cx,
                ))
                .child(staff_kpi_tile(
                    None,
                    "PA",
                    profile
                        .pa
                        .map_or_else(|| String::from("—"), |v| v.to_string()),
                    pa_color,
                    cx,
                ))
                .child(staff_kpi_tile(
                    Some(Glyph::Money),
                    "Wage",
                    profile.wage.clone().unwrap_or_else(|| String::from("—")),
                    None,
                    cx,
                ))
                .child(staff_kpi_tile(
                    Some(Glyph::CalendarClock),
                    "Contract end",
                    profile
                        .contract_end
                        .clone()
                        .unwrap_or_else(|| String::from("—")),
                    None,
                    cx,
                ))
                .into_any_element()
        });

        // --- Live Shortcuts ---
        let live_actions = {
            let staff_name = profile.name.clone();
            let mut row = h_flex()
                .debug_selector(|| String::from("staff-live-actions"))
                .gap_1()
                .items_center()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Live:"),
                );
            for (idx, (label, action)) in [
                ("Offer Contract", "game_staff_hire"),
                ("Dismiss Staff", "game_staff_dismiss"),
                ("Responsibilities", "game_staff_responsibility_assign"),
            ]
            .into_iter()
            .enumerate()
            {
                let name = staff_name.clone();
                row = row.child(
                    Button::new(("staff-live-action", idx))
                        .small()
                        .compact()
                        .ghost()
                        .label(label)
                        .tooltip(format!("Open {label} for {name} in Manage"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open_player_live_action(action, &name, window, cx);
                        })),
                );
            }
            row
        };

        // --- Grouped Fields ---
        let details: AnyElement = match &profile.detail {
            Detail::Loading => div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading this staff member's fields…")
                .into_any_element(),
            Detail::Failed(error) => div()
                .debug_selector(|| String::from("staff-profile-error"))
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the profile: {error}"))
                .into_any_element(),
            Detail::Ready(groups) => {
                let mut list = v_flex()
                    .debug_selector(|| String::from("staff-profile-fields"))
                    .gap_3();
                for (group_ix, group) in groups.iter().enumerate() {
                    list = list.child(render_staff_group_card(group, group_ix, cx));
                }
                list.into_any_element()
            }
        };

        let panel = v_flex()
            .debug_selector(|| String::from("staff-profile-popup"))
            .occlude()
            .w(px(width))
            .when(full_width, |panel| panel.flex_1())
            .h_full()
            .gap_2()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(top_bar)
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(
                div()
                    .id("staff-profile-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .pr_1()
                    .child(
                        v_flex()
                            .gap_3()
                            .pb_3()
                            .child(hero_header)
                            .children(kpi_strip)
                            .child(live_actions)
                            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
                            .child(details),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("From the selected imported snapshot"),
            );

        div()
            .debug_selector(|| String::from("staff-profile-backdrop"))
            .absolute()
            .inset_0()
            .flex()
            .justify_end()
            // The backdrop is the panel's sibling, not its ancestor, so the panel's buttons still
            // receive their mouse-down.
            .child(
                div()
                    .occlude()
                    .flex_1()
                    .h_full()
                    .bg(cx.theme().overlay)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.close_staff_profile(cx)),
                    ),
            )
            .child(panel)
            .into_any_element()
    }
}

fn staff_kpi_tile(
    icon: Option<Glyph>,
    label: &str,
    value: String,
    accent: Option<gpui::Hsla>,
    cx: &App,
) -> AnyElement {
    v_flex()
        .min_w(px(74.))
        .flex_1()
        .gap_0p5()
        .px_2()
        .py_1p5()
        .rounded_md()
        .bg(cx.theme().group_box)
        .border_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .when_some(icon, |row, glyph| {
                    row.child(
                        Icon::new(glyph)
                            .with_size(gpui_component::Size::Small)
                            .text_color(cx.theme().muted_foreground),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(label.to_owned()),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .truncate()
                .when_some(accent, |d, c| d.text_color(c))
                .child(value),
        )
        .into_any_element()
}

fn render_staff_group_card(group: &Group, group_ix: usize, cx: &App) -> AnyElement {
    let lower_title = group.title.to_ascii_lowercase();
    let is_rated_group = lower_title.contains("attribute") || lower_title.contains("personality");
    let graded = lower_title.contains("attribute");

    let mut card = v_flex()
        .gap_1p5()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(group.title.clone()),
                )
                .when(is_rated_group, |row| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} ratings", group.fields.len())),
                    )
                }),
        );

    for (field_ix, field) in group.fields.iter().enumerate() {
        if is_rated_group
            && let Ok(rating) = field.value.trim().parse::<u64>()
            && rating <= 20
        {
            let fraction = (rating as f32) / 20.0;
            let (fg, bg, bar) = if !graded {
                (
                    cx.theme().foreground,
                    cx.theme().secondary,
                    cx.theme().primary.opacity(0.6),
                )
            } else if rating >= 18 {
                let c = readable(cx.theme().warning, cx);
                (c, cx.theme().warning.opacity(0.20), c)
            } else if rating >= 15 {
                let c = readable(cx.theme().success, cx);
                (c, cx.theme().success.opacity(0.16), c)
            } else if rating >= 11 {
                let c = readable(cx.theme().primary, cx);
                (c, cx.theme().primary.opacity(0.14), c)
            } else if rating >= 6 {
                (
                    cx.theme().foreground,
                    cx.theme().secondary,
                    cx.theme().muted_foreground.opacity(0.65),
                )
            } else {
                (
                    cx.theme().muted_foreground,
                    cx.theme().muted,
                    cx.theme().muted_foreground.opacity(0.35),
                )
            };
            card = card.child(
                h_flex()
                    .id(("staff-field", group_ix * 1000 + field_ix))
                    .gap_2()
                    .items_center()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_xs()
                            .truncate()
                            .text_color(if graded && rating >= 15 {
                                cx.theme().foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(field.label.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .w(px(64.))
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(cx.theme().muted)
                                    .child(
                                        div().h_full().rounded_full().w(relative(fraction)).bg(bar),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(26.))
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(bg)
                                    .text_center()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(rating.to_string()),
                            ),
                    ),
            );
            continue;
        }

        let mut value = div()
            .id(("staff-field", group_ix * 1000 + field_ix))
            .flex_1()
            .min_w(px(0.))
            .text_right()
            .text_sm()
            .child(field.value.clone());
        if let Some(note) = field.note {
            value = value.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(note).build(window, cx)
            });
        }
        card = card.child(
            h_flex()
                .gap_2()
                .items_start()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .w(px(136.))
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(field.label.clone()),
                )
                .child(value),
        );
    }

    card.into_any_element()
}
