//! The staged edit panel inside the player profile.
//!
//! The arrows change only the local `PlayerEdit`; nothing is written until Apply, and Apply
//! writes a new save copy plus a journal through `fm_core::patch::apply`.

use super::super::*;
use crate::player_edit::{EditStatus, PlayerEdit};

impl FmScoutr {
    pub(crate) fn render_player_edit(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(edit) = self.player_edit.clone() else {
            return div().into_any_element();
        };
        let preferences = self.display_preferences.clone();
        let borrowed = self
            .selected_entry()
            .and_then(|entry| entry.info.as_ref())
            .is_some_and(|info| !info.known_build);
        let busy = matches!(edit.status, EditStatus::Applying | EditStatus::Undoing);
        let changed = edit.changed_count();

        let mut groups: Vec<&'static str> = Vec::new();
        for field in &edit.fields {
            if !groups.contains(&field.group) {
                groups.push(field.group);
            }
        }
        let mut body = v_flex().gap_3().pb_3().child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(
                    "Editing fixed-width values only. Apply writes a new save copy and a journal; \
                     names, contracts and transfers remain read-only.",
                ),
        );
        for group in groups {
            let mut card = v_flex()
                .gap_1()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(group),
                );
            for (index, field) in edit.fields.iter().enumerate() {
                if field.group != group {
                    continue;
                }
                card = card.child(self.render_edit_field(&edit, index, field, &preferences, cx));
            }
            body = body.child(card);
        }

        if edit.preview {
            let mut preview = v_flex()
                .gap_1()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().warning)
                .bg(cx.theme().group_box)
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("Preview · {changed} change(s)")),
                );
            for field in edit.changed_fields() {
                preview = preview.child(div().text_xs().child(format!(
                    "{}: {} → {}",
                    field.label,
                    field.display(field.original, &preferences),
                    field.display(field.staged, &preferences),
                )));
            }
            body = body.child(preview);
        }

        let status: AnyElement = match &edit.status {
            EditStatus::Editing => div().into_any_element(),
            EditStatus::Applying => div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(
                    self.player_edit_phase_line()
                        .unwrap_or_else(|| "Writing a verified copy and its journal…".into()),
                )
                .into_any_element(),
            EditStatus::Applied {
                output,
                journal,
                edits,
            } => {
                let load_output = output.clone();
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().success)
                            .child(format!("Wrote {edits} edit(s) to {}", output.display())),
                    )
                    .when_some(journal.as_ref(), |status, journal| {
                        status.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("Journal: {}", journal.display())),
                        )
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                div()
                                    .debug_selector(|| String::from("player-edit-undo"))
                                    .child(
                                        Button::new("undo-player-edit")
                                            .small()
                                            .outline()
                                            .label("Undo this edit")
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.start_player_edit_undo(cx);
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| String::from("player-edit-load-live"))
                                    .child(
                                        Button::new("load-player-edit-live")
                                            .small()
                                            .outline()
                                            .label("Load edited copy in Live Game")
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, window, cx| {
                                                    this.open_load_path_in_game(
                                                        &load_output,
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            EditStatus::Undoing => div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Reversing the edit through its journal…")
                .into_any_element(),
            EditStatus::Undone { output } => div()
                .text_xs()
                .text_color(cx.theme().success)
                .child(format!("Restored values into {}", output.display()))
                .into_any_element(),
            EditStatus::Failed(error) => div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element(),
        };

        let borrowed_warning: AnyElement = if borrowed
            && !matches!(
                edit.status,
                EditStatus::Applied { .. } | EditStatus::Undone { .. }
            ) {
            v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().warning)
                .bg(cx.theme().group_box)
                .child(div().text_xs().text_color(cx.theme().warning).child(
                    "This build has no registered layout. The save would be written with a \
                             borrowed layout; confirm you have a backup before applying.",
                ))
                .child(
                    div()
                        .debug_selector(|| String::from("player-edit-borrowed-confirm"))
                        .child({
                            let button = Button::new("confirm-borrowed-layout").small().label(
                                if edit.confirm_borrowed {
                                    "Borrowed layout confirmed"
                                } else {
                                    "I understand"
                                },
                            );
                            let button = if edit.confirm_borrowed {
                                button.primary()
                            } else {
                                button.outline()
                            };
                            button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(edit) = this.player_edit.as_mut() {
                                    edit.confirm_borrowed = true;
                                }
                                cx.notify();
                            }))
                        }),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let apply_disabled = changed == 0
            || busy
            || (borrowed && !edit.confirm_borrowed)
            || matches!(
                edit.status,
                EditStatus::Applied { .. } | EditStatus::Undone { .. }
            );
        let controls = h_flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .text_xs()
                    .text_color(if changed > 0 {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(format!("{changed} change(s) staged")),
            )
            .child(
                div()
                    .debug_selector(|| String::from("player-edit-preview"))
                    .child(
                        Button::new("toggle-edit-preview")
                            .small()
                            .outline()
                            .label(if edit.preview {
                                "Hide preview"
                            } else {
                                "Preview"
                            })
                            .disabled(changed == 0)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if let Some(edit) = this.player_edit.as_mut() {
                                    edit.preview = !edit.preview;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| String::from("player-edit-apply"))
                    .child(
                        Button::new("apply-player-edit")
                            .small()
                            .primary()
                            .icon(Glyph::Shield)
                            .label("Apply to a copy")
                            .disabled(apply_disabled)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.start_player_edit_apply(cx);
                            })),
                    ),
            )
            .child(
                Button::new("discard-player-edit")
                    .small()
                    .ghost()
                    .label("Discard")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.player_edit = None;
                        this.edit_error = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("reset-all-player-edit")
                    .small()
                    .ghost()
                    .label("Reset all")
                    .disabled(changed == 0 || busy)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(edit) = this.player_edit.as_mut() {
                            edit.reset_all();
                        }
                        cx.notify();
                    })),
            );

        v_flex()
            .debug_selector(|| String::from("player-edit-panel"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                div()
                    .id("player-edit-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(borrowed_warning)
            .child(status)
            .child(controls)
            .into_any_element()
    }

    fn render_edit_field(
        &mut self,
        edit: &PlayerEdit,
        index: usize,
        field: &crate::player_edit::EditField,
        preferences: &crate::preferences::Preferences,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let changed = field.changed();
        let decrement = i64::from(-1);
        let increment = 1_i64;
        h_flex()
            .debug_selector(move || format!("edit-field-{index}"))
            .gap_2()
            .items_center()
            .py_1()
            .px_1()
            .rounded_sm()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(changed, |row| row.bg(cx.theme().group_box))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_xs()
                    .truncate()
                    .text_color(if changed {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(field.label.clone()),
            )
            .when(changed, |row| {
                row.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "was {}",
                            field.display(field.original, preferences)
                        )),
                )
            })
            .child(
                div()
                    .w(px(104.))
                    .text_right()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(field.display(field.staged, preferences)),
            )
            .child(
                div()
                    .debug_selector(move || format!("edit-dec-{index}"))
                    .child(
                        Button::new(("edit-dec", index))
                            .small()
                            .ghost()
                            .label("−")
                            .disabled(!busy_free(edit))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(edit) = this.player_edit.as_mut() {
                                    edit.nudge(index, decrement);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("edit-inc-{index}"))
                    .child(
                        Button::new(("edit-inc", index))
                            .small()
                            .ghost()
                            .label("+")
                            .disabled(!busy_free(edit))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(edit) = this.player_edit.as_mut() {
                                    edit.nudge(index, increment);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("edit-reset-{index}"))
                    .child(
                        Button::new(("edit-reset", index))
                            .small()
                            .ghost()
                            .label("Reset")
                            .disabled(!changed || !busy_free(edit))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(edit) = this.player_edit.as_mut() {
                                    edit.reset(index);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn busy_free(edit: &PlayerEdit) -> bool {
    !matches!(edit.status, EditStatus::Applying | EditStatus::Undoing)
}
