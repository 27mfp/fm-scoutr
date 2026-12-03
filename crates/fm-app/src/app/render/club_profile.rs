//! The club drawer: a read-only panel over the Clubs table with the club's archived
//! fields under headings. The table stays mounted underneath, so closing keeps its scroll.
use super::super::*;
use crate::club_profile::Detail;

impl FmScoutr {
    pub(crate) fn render_club_profile(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(profile) = self.club_profile.clone() else {
            return div().into_any_element();
        };
        let main_width = f32::from(window.viewport_size().width)
            - sidebar_width(window, self.sidebar_collapsed)
            - 36.;
        let width = main_width.clamp(210., 470.);

        let details: AnyElement = match &profile.detail {
            Detail::Loading => div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading this club's fields…")
                .into_any_element(),
            Detail::Failed(error) => div()
                .debug_selector(|| String::from("club-profile-error"))
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the profile: {error}"))
                .into_any_element(),
            Detail::Ready(groups) => {
                let mut list = v_flex()
                    .debug_selector(|| String::from("club-profile-fields"))
                    .gap_3();
                for (group_ix, group) in groups.iter().enumerate() {
                    let mut section = v_flex().gap_1().child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(group.title.to_uppercase()),
                    );
                    for (field_ix, field) in group.fields.iter().enumerate() {
                        let mut value = div()
                            .id(SharedString::from(format!(
                                "club-field-{group_ix}-{field_ix}"
                            )))
                            .min_w(px(0.))
                            .flex_1()
                            .text_right()
                            .child(field.value.clone());
                        if let Some(note) = field.note {
                            value = value.tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(note).build(window, cx)
                            });
                        }
                        section = section.child(
                            h_flex()
                                .gap_3()
                                .justify_between()
                                .text_sm()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(field.label.clone()),
                                )
                                .child(value),
                        );
                    }
                    list = list.child(section);
                }
                list.into_any_element()
            }
        };

        let panel = v_flex()
            .debug_selector(|| String::from("club-profile-popup"))
            .occlude()
            .w(px(width))
            .h_full()
            .gap_3()
            .p_4()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("CLUB PROFILE · READ-ONLY"),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("club-profile-close"))
                            .child(
                                Button::new("close-club-profile")
                                    .ghost()
                                    .small()
                                    .icon(Glyph::ArrowLeft)
                                    .label("Back")
                                    .tooltip("Return to the club table")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.close_club_profile(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(profile.name.clone()),
            )
            .child(
                div()
                    .debug_selector(|| String::from("club-profile-squad"))
                    .child(
                        Button::new("club-profile-squad")
                            .outline()
                            .small()
                            .label("View squad")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(profile) = this.club_profile.take()
                                    && let Ok(uid) = u32::try_from(profile.uid)
                                {
                                    this.show_club_squad(uid, profile.name, cx);
                                }
                            })),
                    ),
            )
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(
                div()
                    .id("club-profile-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(details),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("From the selected imported snapshot"),
            );

        div()
            .debug_selector(|| String::from("club-profile-backdrop"))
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
                        cx.listener(|this, _, _, cx| this.close_club_profile(cx)),
                    ),
            )
            .child(panel)
            .into_any_element()
    }
}
