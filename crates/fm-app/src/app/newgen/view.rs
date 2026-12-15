//! The NewGens catalog view, with local-only previews and an explicit write review.
use super::*;
use crate::app::render::ui::{self, Btn};

#[derive(Clone, Copy)]
pub(super) enum Pick {
    Manifest,
    Pack,
    Face(u32, bool),
}

impl FmScoutr {
    pub(super) fn ng(&self, en: &'static str, pt: &'static str) -> &'static str {
        match self.display_preferences.language {
            Language::English => en,
            Language::Portuguese => pt,
        }
    }

    pub(in crate::app) fn render_newgens(&self, cx: &mut Cx<'_>) -> AnyElement {
        let some_snapshot = self.selected_snapshot();
        let scope = self.newgen_scope();
        let ng = &self.newgens;
        let busy = ng.running || ng.picking || self.import_running();
        let disabled = busy || scope.is_none();
        let tr = |en, pt| self.ng(en, pt);

        let button = |id, label, style, pick| {
            ui::btn(
                id,
                label,
                style,
                cx.listener(move |this, _, _, cx| this.choose_newgen(pick, cx)),
            )
            .disabled(busy)
        };
        let open = ui::btn(
            "newgen-open-folder",
            tr("Open graphics folder", "Abrir pasta de gráficos"),
            Btn::Ghost,
            cx.listener(|this, _, _, cx| this.start_newgen(Job::Reveal, false, cx)),
        )
        .disabled(disabled);
        let mut setup = ui::card(cx)
            .child(ui::title_lg(tr("NewGen portraits", "Retratos de NewGens")))
            .child(ui::muted_sm(tr(
                "Assign faces from a verified roster. Scoutr never edits your save or other graphics packs.",
                "Atribui caras a partir de uma lista verificada. O Scoutr não altera o save nem os outros packs de gráficos.",
            ), cx))
            .child(ui::muted_xs(some_snapshot.map_or_else(
                || tr("Select and import a save first.", "Seleciona e importa primeiro um save.").to_owned(),
                |s| format!("{} · #{} · {}", s.save_name, s.id, s.build),
            ), cx))
            .child(h_flex().flex_wrap().gap_2()
                .child(button("newgen-manifest", tr("Load verified manifest", "Carregar manifesto verificado"), Btn::Outline, Pick::Manifest))
                .child(button("newgen-pack", tr("Choose NewGen pack", "Escolher pack de NewGens"), Btn::Outline, Pick::Pack))
                .child(ui::btn("newgen-discover", tr("Find local NewGen pack", "Encontrar pack local de NewGens"), Btn::Primary,
                    cx.listener(|this, _, _, cx| this.discover_newgen(cx))).disabled(busy))
                .child(open));
        if let Some(pack) = &ng.discovered {
            setup = setup.child(ui::muted_xs(
                format!(
                    "{} · {} PNG",
                    tr(
                        "Found a local pack; review before importing",
                        "Pack local encontrado; revê antes de importar"
                    ),
                    pack.images
                ),
                cx,
            ));
        }
        for (label, selected) in [
            (tr("Manifest", "Manifesto"), &ng.manifest),
            (tr("Pack folder", "Pasta do pack"), &ng.pack),
        ] {
            if let Some(path) = selected {
                setup = setup.child(ui::muted_xs(format!("{label}: {}", path.display()), cx));
            }
        }
        let mut body = v_flex().w_full().gap_3().child(setup);
        if let Some(error) = &ng.picker_error {
            body = body.child(ui::danger_xs(error.clone(), cx));
        }
        if ng.running {
            body = body.child(ui::pill(
                tr("Checking NewGens…", "A verificar os NewGens…"),
                cx,
            ));
        }
        let current = ng
            .report
            .as_ref()
            .filter(|(loaded, _)| Some(loaded) == scope.as_ref());
        let auto = some_snapshot
            .zip(scope.as_ref())
            .is_some_and(|(snap, scope)| {
                ng.auto_preview
                    .as_ref()
                    .is_some_and(|a| a.matches(snap, scope))
            });
        let preview_toggle = ui::btn(
            "newgen-auto-preview",
            if auto {
                tr(
                    "Automatic preview: on",
                    "Pré-visualização automática: ativa",
                )
            } else {
                tr(
                    "Automatic preview: off",
                    "Pré-visualização automática: inativa",
                )
            },
            Btn::toggle(auto),
            cx.listener(|this, _, _, cx| this.toggle_newgen_auto(cx)),
        )
        .disabled(busy || current.is_none());
        let controls = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                ui::btn(
                    "newgen-scan",
                    tr("Scan verified roster", "Verificar lista"),
                    Btn::Outline,
                    cx.listener(|this, _, _, cx| this.start_newgen(Job::Scan(0), false, cx)),
                )
                .disabled(disabled),
            )
            .child(
                ui::btn(
                    "newgen-import",
                    tr("Review pack import", "Rever importação do pack"),
                    Btn::Outline,
                    cx.listener(|this, _, _, cx| this.review_newgen_import(cx)),
                )
                .disabled(disabled),
            )
            .child(
                ui::btn(
                    "newgen-stage",
                    tr(
                        "Review automatic assignments",
                        "Rever atribuições automáticas",
                    ),
                    Btn::Outline,
                    cx.listener(|this, _, _, cx| {
                        this.start_newgen(Job::Plan(Mutation::Stage), false, cx)
                    }),
                )
                .disabled(disabled),
            )
            .child(
                ui::btn(
                    "newgen-sync",
                    tr("Preview sync", "Pré-visualizar sincronização"),
                    Btn::Primary,
                    cx.listener(|this, _, _, cx| {
                        this.start_newgen(Job::Plan(Mutation::Sync), false, cx)
                    }),
                )
                .disabled(disabled),
            )
            .child(
                ui::btn(
                    "newgen-restore",
                    tr("Review XML restore", "Rever restauro do XML"),
                    Btn::Outline,
                    cx.listener(|this, _, _, cx| {
                        this.start_newgen(Job::Plan(Mutation::Restore), false, cx)
                    }),
                )
                .disabled(disabled),
            )
            .child(preview_toggle);
        body = body.child(ui::card(cx).child(ui::title_sm(tr("Pack and sync", "Pack e sincronização")))
            .child(controls)
            .child(ui::muted_xs(tr(
                "Optional after import, for this career and folder in this window only. Requires a new verified manifest for each snapshot; publishing always needs your confirmation.",
                "Opcional após importar, só para esta carreira e pasta nesta janela. Precisa de um manifesto verificado para cada snapshot; publicar exige sempre a tua confirmação.",
            ), cx)));
        if let Some((_, feedback)) = ng
            .feedback
            .as_ref()
            .filter(|(shown, _)| Some(shown) == scope.as_ref())
        {
            body = body.child(match feedback {
                Ok(Notice::Applied { graphics_changed: true, restored: true, .. }) =>
                    ui::pill(tr("XML backup restored", "Cópia de segurança do XML restaurada"), cx),
                Ok(Notice::Applied { graphics_changed: true, .. }) =>
                    ui::pill(tr("Graphics synchronized", "Gráficos sincronizados"), cx),
                Ok(Notice::Applied { restored: true, .. }) =>
                    ui::pill(tr("XML already matches the backup", "O XML já corresponde à cópia de segurança"), cx),
                Ok(Notice::Applied { changed, .. }) => ui::pill(format!(
                    "{} · {changed} {}", tr("Plan applied", "Plano aplicado"), tr("assignments changed", "atribuições alteradas")
                ), cx),
                Ok(Notice::AutoPreviewReady) =>
                    ui::pill(tr("Import preview ready · no files written", "Pré-visualização pronta · nenhum ficheiro alterado"), cx),
                Ok(Notice::Revealed) => ui::pill(tr("Graphics folder opened", "Pasta de gráficos aberta"), cx),
                Ok(Notice::None) => div(),
                Err(error) if error == "stale roster snapshot" => ui::danger_xs(tr(
                    "This manifest is from a different snapshot. Load the verified manifest for this import. No changes were made.",
                    "Este manifesto é de outro snapshot. Carrega o manifesto verificado desta importação. Não foram feitas alterações.",
                ), cx),
                Err(error) => ui::danger_xs(error.clone(), cx),
            });
        }
        if let Some((_, plan)) = ng
            .proposed
            .as_ref()
            .filter(|(shown, _)| Some(shown) == scope.as_ref())
        {
            body = body.child(self.newgen_plan_card(plan, disabled, cx));
        }
        if let Some((_, report)) = current {
            body = body.child(self.newgen_report_card(report, disabled, cx));
        }
        ui::tagged(
            "newgens-view",
            div()
                .id("newgen-scroll")
                .h_full()
                .min_h(px(0.))
                .w_full()
                .overflow_y_scroll()
                .child(body),
        )
        .flex_1()
        .min_h(px(0.))
        .into_any_element()
    }

    fn newgen_plan_card(&self, plan: &Plan, disabled: bool, cx: &mut Cx<'_>) -> Div {
        let tr = |en, pt| self.ng(en, pt);
        let title = match &plan.mutation {
            Mutation::Import | Mutation::ImportDiscovered => {
                tr("Index this facepack", "Indexar este pack")
            }
            Mutation::Stage => tr(
                "Stage automatic assignments",
                "Preparar atribuições automáticas",
            ),
            Mutation::Assign { replace: true, .. } => tr(
                "Replace the assigned portrait",
                "Substituir o retrato atribuído",
            ),
            Mutation::Assign { .. } => tr(
                "Set an individual portrait",
                "Atribuir um retrato individual",
            ),
            Mutation::Sync if plan.switch_career() => tr(
                "Switch active career and publish XML",
                "Mudar carreira ativa e publicar XML",
            ),
            Mutation::Sync => tr(
                "Publish validated portrait XML",
                "Publicar XML de retratos validado",
            ),
            Mutation::Restore => tr("Restore previous XML", "Restaurar o XML anterior"),
        };
        let metrics = ["images", "assigned", "changed", "unassigned"]
            .map(|key| plan.result[key].as_u64().unwrap_or_default());
        let mut card = ui::card(cx)
            .border_color(cx.theme().warning)
            .child(ui::title_sm(title))
            .child(ui::muted_xs(
                format!(
                    "{}: {} · {}: {} · {}: {} · {}: {}",
                    tr("Images", "Imagens"),
                    metrics[0],
                    tr("Assigned", "Atribuídos"),
                    metrics[1],
                    tr("Changes", "Alterações"),
                    metrics[2],
                    tr("Unassigned", "Sem retrato"),
                    metrics[3],
                ),
                cx,
            ));
        if let Mutation::Assign { id, face, .. } = &plan.mutation {
            let annotation = ui::muted_xs(format!("r-{id} → {face}"), cx);
            let mut portrait = h_flex().flex_wrap().gap_3().items_center();
            if let Some(path) = &plan.candidate {
                portrait = portrait.child(
                    gpui::img(path.clone())
                        .size(px(80.))
                        .rounded_md()
                        .object_fit(gpui::ObjectFit::Cover),
                );
            }
            card = card.child(portrait.child(annotation));
        }
        if plan.result["exhausted"].as_bool() == Some(true) {
            card = card.child(ui::danger_xs(tr(
                "Not enough distinct faces in the matching pool. More can be added later; none are reused.",
                "Não há caras distintas suficientes no conjunto correto. Podes adicionar mais depois; nenhuma é reutilizada.",
            ), cx));
        }
        match plan.mutation {
            Mutation::Restore => {
                card = card.child(ui::muted_xs(
                    tr(
                        "Only config.xml is restored. Staged assignments are kept.",
                        "Só o config.xml é restaurado. As atribuições preparadas são mantidas.",
                    ),
                    cx,
                ))
            }
            Mutation::Sync => {
                let text = if plan.switch_career() {
                    tr(
                        "This replaces the active career in this NewGen folder only. The previous XML is backed up.",
                        "Isto substitui a carreira ativa apenas nesta pasta de NewGens. O XML anterior fica em cópia de segurança.",
                    )
                } else if plan.result["disk"]["adopt_empty_template"].as_bool() == Some(true) {
                    tr(
                        "This replaces the empty config.xml and saves an exact backup.",
                        "Isto substitui o config.xml vazio e guarda uma cópia exata.",
                    )
                } else if plan.result["disk"]["would_change"].as_bool() == Some(false) {
                    tr(
                        "Graphics already match this plan.",
                        "Os gráficos já correspondem a este plano.",
                    )
                } else {
                    tr(
                        "This can update config.xml in the selected NewGen folder only.",
                        "Isto pode atualizar o config.xml apenas na pasta de NewGens selecionada.",
                    )
                };
                card = card.child(ui::muted_xs(text, cx));
            }
            _ => {
                card = card.child(ui::muted_xs(
                    tr(
                        "Updates the catalog only. No graphics files are published.",
                        "Atualiza apenas o catálogo. Não publica ficheiros de gráficos.",
                    ),
                    cx,
                ))
            }
        }
        let actions = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                ui::btn(
                    "newgen-apply",
                    tr("Confirm change", "Confirmar alteração"),
                    Btn::Primary,
                    cx.listener(|this, _, _, cx| this.confirm_newgen(cx)),
                )
                .disabled(disabled),
            )
            .child(ui::btn(
                "newgen-cancel",
                self.tr("Cancel"),
                Btn::Ghost,
                cx.listener(|this, _, _, cx| {
                    this.newgens.proposed = None;
                    cx.notify();
                }),
            ));
        ui::tagged("newgen-confirmation", card.child(actions))
    }

    fn newgen_report_card(&self, report: &Report, disabled: bool, cx: &mut Cx<'_>) -> Div {
        let tr = |en, pt| self.ng(en, pt);
        let summary = &report.summary;
        let metrics = h_flex().flex_wrap().gap_2().children(
            [
                (
                    tr("Catalog players", "Jogadores no catálogo"),
                    summary.total_players,
                ),
                (
                    tr("Verified NewGens", "NewGens verificados"),
                    summary.verified,
                ),
                (tr("Unclassified", "Por classificar"), summary.unknown),
                (tr("Assigned", "Atribuídos"), summary.assigned),
                (tr("Manual", "Manuais"), summary.manual),
                (tr("Unassigned", "Sem retrato"), summary.unassigned),
                (tr("Pack images", "Imagens no pack"), summary.images),
            ]
            .into_iter()
            .map(|(label, number)| ui::pill(format!("{label} · {number}"), cx)),
        );
        let mut people =
            ui::card(cx).child(ui::title_sm(tr("Verified roster", "Lista verificada")));
        for row in &report.rows {
            let uid = row.unique_id;
            let has_face = row.face.is_some();
            let name = if row.name.is_empty() {
                format!("r-{uid}")
            } else {
                row.name.clone()
            };
            let club = row
                .club_uid
                .and_then(|id| {
                    report
                        .clubs
                        .iter()
                        .find(|(k, _)| *k == Some(id))
                        .map(|(_, c)| c.name.as_str())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or(tr("Club not available", "Clube indisponível"));
            let pool = if row.sex == "female" {
                tr("Women", "Feminino")
            } else {
                tr("Men", "Masculino")
            };
            let face = row
                .face
                .as_deref()
                .unwrap_or(tr("No portrait", "Sem retrato"));
            let mut item = ui::row_box(cx).w_full().gap_3().flex_wrap();
            if let Some(path) = &row.picture {
                item = item.child(
                    gpui::img(path.clone())
                        .size(px(44.))
                        .rounded_md()
                        .object_fit(gpui::ObjectFit::Cover),
                );
            } else {
                item = item.child(
                    div()
                        .flex_shrink_0()
                        .size(px(44.))
                        .rounded_md()
                        .items_center()
                        .justify_center()
                        .flex()
                        .bg(cx.theme().secondary)
                        .child(ui::small_icon(Glyph::Person, cx.theme().muted_foreground)),
                );
            }
            let desc = v_flex()
                .flex_1()
                .min_w(px(130.))
                .child(ui::title_sm(name))
                .child(ui::muted_xs(format!("{club} · {pool} · r-{uid}"), cx))
                .child(ui::muted_xs(face.to_owned(), cx));
            let btn = ui::btn(
                ("newgen-face", uid as usize),
                if has_face {
                    tr("Replace", "Substituir")
                } else {
                    tr("Assign", "Atribuir")
                },
                Btn::Outline,
                cx.listener(move |this, _, _, cx| {
                    this.choose_newgen(Pick::Face(uid, has_face), cx)
                }),
            )
            .disabled(disabled);
            item = item
                .child(desc)
                .when(row.manual, |row| {
                    row.child(ui::pill(tr("Manual", "Manual"), cx))
                })
                .child(btn);
            people = people.child(item);
        }
        if report.rows.is_empty() {
            people = people.child(ui::muted_sm(
                tr(
                    "No verified NewGens in this manifest.",
                    "Não há NewGens verificados neste manifesto.",
                ),
                cx,
            ));
        }
        let offset = report.offset;
        if summary.verified > PAGE {
            let prev = ui::btn(
                "newgen-prev",
                tr("Previous", "Anterior"),
                Btn::Outline,
                cx.listener(move |this, _, _, cx| {
                    this.start_newgen(Job::Scan(offset.saturating_sub(PAGE)), false, cx)
                }),
            )
            .disabled(disabled || offset == 0);
            let next = ui::btn(
                "newgen-next",
                tr("Next", "Seguinte"),
                Btn::Outline,
                cx.listener(move |this, _, _, cx| {
                    this.start_newgen(Job::Scan(offset.saturating_add(PAGE)), false, cx)
                }),
            )
            .disabled(disabled || offset.saturating_add(PAGE) >= summary.verified);
            people = people.child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(prev)
                    .child(ui::muted_xs(
                        format!(
                            "{}–{} / {}",
                            offset + 1,
                            (offset + PAGE).min(summary.verified),
                            summary.verified
                        ),
                        cx,
                    ))
                    .child(next),
            );
        }
        let mut coverage = ui::card(cx).child(ui::title_sm(tr("Coverage by club", "Cobertura por clube")))
            .child(ui::muted_xs(tr(
                "Unclassified includes real players and players not verified by this manifest.",
                "Por classificar inclui jogadores reais e jogadores não verificados neste manifesto.",
            ), cx));
        let base = self
            .newgens
            .club_page
            .saturating_mul(CLUBS_PAGE)
            .min(report.clubs.len().saturating_sub(1));
        let current_scope = self.newgen_scope();
        for (index, (id, club)) in report.clubs.iter().enumerate().skip(base).take(CLUBS_PAGE) {
            let title = if !club.name.is_empty() {
                club.name.clone()
            } else if let Some(id) = id {
                format!("{} #{id}", tr("Club", "Clube"))
            } else {
                tr("No club / unknown", "Sem clube / desconhecido").to_owned()
            };
            let club_id = *id;
            let details = ui::btn(
                ("newgen-team-detail", index),
                tr("Teams", "Equipas"),
                Btn::Ghost,
                cx.listener(move |this, _, _, cx| {
                    this.start_newgen(Job::Teams(club_id), false, cx)
                }),
            )
            .disabled(disabled);
            coverage = coverage.child(
                ui::row_box(cx)
                    .w_full()
                    .flex_wrap()
                    .gap_2()
                    .child(ui::title_sm(title).flex_1().min_w(px(130.)))
                    .child(ui::muted_xs(
                        format!(
                            "{}/{} {} · {} {}",
                            club.assigned,
                            club.verified,
                            tr("verified assigned", "verificados com retrato"),
                            club.unknown(),
                            tr("unclassified", "por classificar")
                        ),
                        cx,
                    ))
                    .child(details),
            );
            if let Some((_, teams)) = self.newgens.teams.as_ref().filter(|(loaded, teams)| {
                Some(loaded) == current_scope.as_ref() && teams.club == club_id
            }) {
                let mut detail = v_flex().gap_1().pl_3().child(ui::muted_xs(
                    tr("Registered teams", "Equipas inscritas"),
                    cx,
                ));
                for (id, team) in &teams.entries {
                    let title = id.map_or_else(
                        || tr("Team unknown", "Equipa desconhecida").to_owned(),
                        |id| format!("{} #{id}", tr("Team", "Equipa")),
                    );
                    detail = detail.child(
                        ui::row_box(cx)
                            .w_full()
                            .flex_wrap()
                            .child(ui::title_sm(title).flex_1().min_w(px(130.)))
                            .child(ui::muted_xs(
                                format!(
                                    "{}/{} {} · {} {}",
                                    team.assigned,
                                    team.verified,
                                    tr("verified assigned", "verificados com retrato"),
                                    team.unknown(),
                                    tr("unclassified", "por classificar")
                                ),
                                cx,
                            )),
                    );
                }
                coverage = coverage.child(detail);
            }
        }
        if report.clubs.len() > CLUBS_PAGE {
            coverage = coverage.child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        ui::btn(
                            "newgen-club-prev",
                            tr("Previous clubs", "Clubes anteriores"),
                            Btn::Outline,
                            cx.listener(|this, _, _, cx| {
                                this.newgens.club_page = this.newgens.club_page.saturating_sub(1);
                                cx.notify();
                            }),
                        )
                        .disabled(base == 0),
                    )
                    .child(ui::muted_xs(
                        format!(
                            "{}–{} / {}",
                            base + 1,
                            (base + CLUBS_PAGE).min(report.clubs.len()),
                            report.clubs.len()
                        ),
                        cx,
                    ))
                    .child(
                        ui::btn(
                            "newgen-club-next",
                            tr("Next clubs", "Clubes seguintes"),
                            Btn::Outline,
                            cx.listener(|this, _, _, cx| {
                                this.newgens.club_page = this.newgens.club_page.saturating_add(1);
                                cx.notify();
                            }),
                        )
                        .disabled(base + CLUBS_PAGE >= report.clubs.len()),
                    ),
            );
        }
        let sync = match &report.sync {
            Some(Ok((_, true))) => ui::muted_sm(
                tr(
                    "Another career is active in this folder. Review the switch before publishing.",
                    "Outra carreira está ativa nesta pasta. Revê a mudança antes de publicar.",
                ),
                cx,
            ),
            Some(Ok((true, false))) => ui::muted_sm(
                tr(
                    "Graphics update ready to review",
                    "Atualização de gráficos por rever",
                ),
                cx,
            ),
            Some(Ok((false, false))) => ui::muted_sm(
                tr(
                    "Graphics are synchronized",
                    "Os gráficos estão sincronizados",
                ),
                cx,
            ),
            Some(Err(error)) => ui::danger_xs(error.clone(), cx),
            None => ui::muted_sm(
                tr(
                    "No indexed pack or verified portraits to sync yet",
                    "Ainda não há pack indexado ou retratos verificados para sincronizar",
                ),
                cx,
            ),
        };
        v_flex()
            .gap_3()
            .child(metrics)
            .child(sync)
            .child(coverage)
            .child(people)
    }
}
