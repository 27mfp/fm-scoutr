//! Renders the Saves view, and the empty state shown when no save is found.

use super::super::*;

impl FmScoutr {
    pub(crate) fn render_empty_saves(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("No saves found"),
            )
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Scoutr looks for .fm files in Football Manager’s usual save folders, \
                         including Steam/Proton and Documents. Choose a folder to search for this session.",
                    ),
            )
            .child(
                div().debug_selector(|| String::from("choose-save-folder")).child(
                    Button::new("choose-save-folder")
                        .outline()
                        .label("Choose save folder")
                        .disabled(self.save_folder_pending)
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.choose_save_folder(cx);
                        })),
                ),
            )
            .when_some(self.save_folder_error.clone(), |pane, error| {
                pane.child(div().text_sm().text_color(cx.theme().danger).child(error))
            })
            .into_any_element()
    }

    /// The Saves pane: this save's backup folder, the copy a click takes, the copies it already
    /// holds, and the catalog's prune. Every action here runs on a worker thread, so the pane
    /// starts one, disables its own buttons while it runs, and reports what came back.
    pub(crate) fn render_saves(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let copies = self.saves_pane.copies_label();
        let folder = self.saves_pane.folder_label();
        let shows_paths = self.saves_pane.shows_paths();
        let folder_error = self.saves_pane.folder_error().map(String::from);
        let backups = self.saves_pane.backups().to_vec();
        let backup_action = self.saves_pane.backup_action().clone();
        let restore_action = self.saves_pane.restore_action().clone();
        let prune_action = self.saves_pane.prune_action().clone();
        let confirm = self.saves_pane.confirm().cloned();
        let prunable = self.saves_pane.prunable().to_vec();
        let prunable_error = self.saves_pane.prunable_error().map(String::from);
        // The catalog file's size, a metadata read: what a prune shrinks.
        let catalog_bytes = std::fs::metadata(&self.catalog_path)
            .ok()
            .map(|meta| meta.len());
        let catalog_heading =
            saves_view::catalog_heading(self.snapshots.len(), catalog_bytes, prunable.len());
        let restoring = restore_action.running();

        let mut rows = v_flex().gap_1();
        for (index, backup) in backups.iter().enumerate() {
            let path = backup.path.clone();
            rows = rows.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .child(
                        div()
                            .text_sm()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(saves_view::backup_row(backup, &self.display_preferences)),
                    )
                    .child(
                        Button::new(("restore", index))
                            .small()
                            .outline()
                            .label("Restore")
                            .disabled(restoring)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.restore_backup(path.clone(), cx);
                            })),
                    ),
            );
            // The question hangs under the row it is about, so the two dates and the copy they
            // name are read together.
            let Some(asked) = confirm.as_ref().filter(|asked| asked.backup == backup.path) else {
                continue;
            };
            let path = backup.path.clone();
            rows = rows.child(
                v_flex()
                    .gap_1()
                    .px_2()
                    .pb_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(asked.question(&self.display_preferences)),
                    )
                    .child(
                        Button::new(("restore-anyway", index))
                            .small()
                            .danger()
                            .label("Restore anyway")
                            .disabled(restoring)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.start_restore(path.clone(), true, cx);
                            })),
                    ),
            );
        }
        let list: AnyElement = if backups.is_empty() {
            div()
                .px_2()
                .py_1()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No copies of this save yet; Back up writes the first one.")
                .into_any_element()
        } else {
            div()
                .id("backup-rows")
                .max_h(px(260.))
                .overflow_y_scroll()
                .child(rows)
                .into_any_element()
        };

        let backups_section = v_flex()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Archive)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Backups"),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("backup-copies"))
                            .text_xs()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child(copies),
                    )
                    .child(
                        Button::new("backup-paths")
                            .small()
                            .ghost()
                            .icon(Glyph::Info)
                            .label(if shows_paths {
                                "Hide technical details"
                            } else {
                                "Show technical details"
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.saves_pane.toggle_paths();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("backup")
                            .outline()
                            .small()
                            .label("Back up")
                            .disabled(backup_action.running())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_backup(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_view::backup_effect(backup::DEFAULT_KEEP)),
            )
            .when(shows_paths, |section| {
                section.child(
                    div()
                        .debug_selector(|| String::from("backup-folder"))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(folder),
                )
            })
            .when_some(folder_error, |section, error| {
                section.child(div().text_xs().text_color(cx.theme().danger).child(error))
            })
            .child(action_line(
                &backup_action,
                "Backing up: copying the save into its backup folder…",
                "Backup stopped",
                cx,
            ))
            .child(list)
            // There is nothing to restore before the first copy, so the hint waits for one.
            .when(!backups.is_empty(), |section| {
                section.child(
                    div()
                        .debug_selector(|| String::from("restore-hint"))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(saves_view::RESTORE_EFFECT),
                )
            })
            .child(action_line(
                &restore_action,
                "Restoring: replacing the save with the copy…",
                "Restore stopped",
                cx,
            ));

        let mut doomed = v_flex().gap_0p5();
        for line in saves_view::snapshot_lines_formatted(&prunable, &self.display_preferences) {
            doomed = doomed.child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(line),
            );
        }
        let prune_section = v_flex()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Database)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Prune catalog"),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("prune-heading"))
                            .text_xs()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child(catalog_heading),
                    )
                    .child(
                        Button::new("prune")
                            .small()
                            .outline()
                            .label("Prune")
                            .disabled(prune_action.running() || prunable.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_prune(cx);
                            })),
                    )
                    .child(
                        Button::new("prune-dry-run")
                            .small()
                            .ghost()
                            .label("Dry run")
                            .disabled(prune_action.running())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_prune_dry_run(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_view::prune_effect(
                        saves_view::PRUNE_KEEP,
                        prunable.len(),
                    )),
            )
            .when_some(prunable_error, |section, error| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(format!("The catalog could not be counted: {error}")),
                )
            })
            .child(action_line(
                &prune_action,
                "Pruning: deleting the snapshots and vacuuming the catalog…",
                "Prune stopped",
                cx,
            ))
            .when(!prunable.is_empty(), |section| {
                section.child(
                    div()
                        .id("prunable")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .child(doomed),
                )
            });

        let journals_section = self.render_edit_journals(cx);

        v_flex()
            .id("saves-pane")
            .debug_selector(|| String::from("saves-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Archive)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Saves"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("copies of the selected save, catalog retention and edit undo history"),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| String::from("saves-load-live"))
                            .child(
                                Button::new("saves-load-live")
                                    .small()
                                    .outline()
                                    .icon(Glyph::Sparkles)
                                    .label("Load in Live Game")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.open_load_selected_save_in_game(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(backups_section)
            .child(prune_section)
            .child(journals_section)
            .into_any_element()
    }

    /// Persisted JSONL edit journals under `<catalog_dir>/edits/`, so any past save patch can be
    /// undone even across app restarts.
    fn render_edit_journals(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let journals = self.edit_journals.clone();
        let undoing = self.journal_undo_running.clone();
        let outcome = self.journal_undo_outcome.as_ref().map(|(path, res)| {
            (
                path.clone(),
                match res {
                    Ok(report) => Ok(format!(
                        "Restored {} field(s) into {} in {:.0} ms",
                        report.edits,
                        report.output.display(),
                        report.ms
                    )),
                    Err(err) => Err(err.clone()),
                },
            )
        });

        let mut rows = v_flex().gap_1();
        for (idx, item) in journals.iter().enumerate() {
            let j_path = item.path.clone();
            let out_path = item.output_path.clone();
            let is_running = undoing.as_ref() == Some(&item.path);
            let fields = if item.sample_fields.is_empty() {
                String::new()
            } else {
                format!(" · {}", item.sample_fields.join(", "))
            };
            rows = rows.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(format!(
                                        "{} ({} edit(s){fields})",
                                        item.output_name, item.edit_count
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(format!(
                                        "From {} · {} · {}",
                                        item.source_name,
                                        item.timestamp,
                                        if item.output_exists {
                                            "copy on disk"
                                        } else {
                                            "edited copy missing"
                                        }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("journal-undo-{idx}"))
                            .child(
                                Button::new(("journal-undo", idx))
                                    .small()
                                    .outline()
                                    .label(if is_running { "Undoing…" } else { "Undo" })
                                    .disabled(undoing.is_some() || !item.output_exists)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.start_journal_undo(
                                            j_path.clone(),
                                            out_path.clone(),
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            );
        }

        let body: AnyElement = if journals.is_empty() {
            div()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("No edit journals yet. Player edits and squad presets record journals here for undo.")
                .into_any_element()
        } else {
            div()
                .id("edit-journals-scroll")
                .max_h(px(220.))
                .overflow_y_scroll()
                .child(rows)
                .into_any_element()
        };

        v_flex()
            .debug_selector(|| String::from("saves-edit-journals"))
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(Glyph::Clock)
                                    .with_size(gpui_component::Size::Small)
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Edit history & undo"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} journal(s)", journals.len())),
                            ),
                    )
                    .child(
                        Button::new("refresh-journals")
                            .small()
                            .ghost()
                            .icon(Glyph::Refresh)
                            .label("Refresh")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.start_journals_scan();
                                cx.notify();
                            })),
                    ),
            )
            .when_some(outcome, |section, (_, res)| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(if res.is_ok() {
                            cx.theme().success
                        } else {
                            cx.theme().danger
                        })
                        .child(match res {
                            Ok(msg) | Err(msg) => msg,
                        }),
                )
            })
            .child(body)
            .into_any_element()
    }
}
