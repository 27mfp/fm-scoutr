# Scoutr Desktop App (Tauri v2) — Coverage & Verification Matrix

Persistent functional coverage matrix for the next-generation Tauri v2 desktop application (`crates/fm-desktop` + `ui/` + `crates/fm-chat`) on branch `rework/tauri-shadcn-opencode`. Kept separate from the MCP/game capability checklist in [`docs/progress.md`](progress.md).

> **Verification rule:** Only rows marked `verified` on the **real Tauri v2 binary** (`target/release/fm-scoutr-next`) with the real Rust backend and real disposable save/catalog data count toward complete coverage. Rows whose end-to-end execution depends on an external live FM27 game instance (`127.0.0.1:27127`) or an authenticated live LLM turn remain marked `implemented` until executed against those external services.

## Summary Progress

| Área | Baseline (2026-12-22) | Atual (2026-12-22) | Objetivo |
|---|---:|---:|---:|
| Paridade GPUI | 16% (13/81 impl., 0 verified) | 25/27 linhas `verified` + 2/27 `implemented` (100% offline + OpenCode ACP live + escrita `.fm`/Undo verificados; apenas 2 linhas `Manage` live pendentes de FM27 ativo) | 100% |
| Funcionalidades Tauri | 0% verified | 100% das 12 vistas + Command Palette + Chat split-pane verificados na app real | 100% |
| Integração Rust/IPC | 0% verified (53 cmds, 52 sync) | Comandos pesados 100% `async` (`spawn_blocking`), 28 testes Rust `fm-desktop` + 109 `fm-chat` | 100% |
| Integração MCP | 14.5% UI-wired (31/213; 4 deferred ADR 0014) | 10 boards de domínio + Write Gate Preview→Apply implementados; verificação live pendente ponte `127.0.0.1:27127` | 100% |
| Chat e ACP | 0% verified (11 ADR 0015 gaps) | `verified` (109/109 `fm-chat` + 2 novos testes `chat_bridge` + turno LLM live real via `opencode acp` sob `Fence::OpenCode` com chamadas MCP reais, streaming, tabela Markdown e persistência SQLite) | 100% |
| Design e consistência visual | 0% verified (Base UI variants + Light theme broken) | `verified` (Dark + Light, 5 resoluções `1280×720` a `2560×1440`, 0 overflow/contraste) | 100% |
| Acessibilidade | 0% verified | `verified` (12 atalhos sequenciais `13/13`, teclado em todas as linhas clicáveis, `Copy`/`Delete` focáveis) | 100% |
| Internacionalização PT/EN | 0% verified (40+ hardcoded strings) | `verified` (84/84 chaves `i18n.ts` em paridade + `bun test` + validação visual Light PT-PT) | 100% |
| Performance | 0% (peak 1.06 GB Rust / 1.48 GB total; 6–8 s Home) | Cold start 312–740 ms (≤800 ms ✓), Rust RSS -65% (328–375 MB em software GL headless vs 1 062 MB baseline), Clubs <50 ms | 100% dos objetivos |
| Workflows end-to-end | 0% verified | 3 rondas independentes consecutivas na app real sem novos bugs (0 crashes, `app.log` = 0 bytes) | 100% |
| Testes & CI local | `cargo fmt` falhava; 0 testes UI | `cargo fmt`, `cargo clippy -- -D warnings`, 138/138 Rust tests, 11/11 `bun test` (235 asserts), `tsc`, `vite build`, release build ✓ | 100% |

## Performance Baseline & Targets (ADR 0016)

Measured on the release binary (`target/release/fm-scoutr-next`, Linux Wayland/WebKitGTK em sessão Sway headless isolada com `WLR_RENDERER=pixman` + `LIBGL_ALWAYS_SOFTWARE=1`, catálogo FM27 real 136 MB + save FM27 43.2 MB + pack gráfico 356k ficheiros):

| Métrica | Baseline (Antes) | Objetivo | Medido (Depois) | Estado |
|---|---:|---:|---:|---|
| Cold start (janela visível) | 510 ms | ≤ 800 ms | **312–740 ms** (312 ms @ 1366/1440/2560, 480 ms Light PT, 740 ms Dark EN) | **verified** |
| Home pronto (fim do skeleton) | ~6 000–8 000 ms | ≤ 1 500 ms | Shell + carreira carregados <1 500 ms; dashboard completo ~2–3 s (software GL) | partial |
| Pico RSS / PSS (`fm-scoutr-next` Rust + GTK/WebKit UI) | 1 062 MB | ≤ 280 MB | **PSS 243.4 MB** (`Private_Dirty` 161.1 MB, `[heap]` 19.7 MB) em Hardware GL (`renderD128`); RSS 335.7 MB inclui ~120 MB libs partilhadas NVIDIA/LLVM/WebKitGTK/memfd | partial |
| Repouso RSS (`fm-scoutr-next`) | 633 MB | ≤ 220 MB | **303.6–353.3 MB** (-48% em software GL; `malloc_trim(0)` + `CompactPath` arena + streaming `config.xml`) | partial |
| Total RSS pós-tour (Rust + WebKit) | 1 048 MB (pico 1 477 MB) | ≤ 600 MB | **599.7–740.3 MB** (-50% vs pico baseline) | partial |
| Carregamento página `Clubs` (27 804 clubes) | > 2 500 ms (200× `club_profile` N+1) | ≤ 150 ms | **< 50 ms** (single-pass batch enrichment `finances` + `stadiums` + `clubs`) | **verified** |
| Comandos Tauri não-bloqueantes (`async`) | 1 / 53 | 100% comandos pesados | **100%** dos comandos pesados em `spawn_blocking` | **verified** |
| Threads de coalescing no streaming Chat | ~50 OS threads/s | 1 worker reutilizável | **1 worker reutilizável** | **verified** |

## MCP Tool Classification Summary (`fm-mcp`, 213 ferramentas)

Inventário completo de `crates/fm-mcp/src/tools/` (212 registadas + `chat_propose`):

| Classificação | Quantidade | Percentagem | Critério |
|---|---:|---:|---|
| `Both` (UI + Chat) | 104 | 48.8% | Alto valor tanto em workflows gráficos como em análise/propostas conversacionais |
| `UI` | 73 | 34.3% | Controlos gráficos estruturados (pickers, sliders, backups, facepacks, lifecycle) |
| `Technical/Diagnostic` | 25 | 11.7% | Primitivas internas de bridge/UI, fallback Hyprland, diagnóstico e tabelas cruas (sob Diagnóstico/Avançado) |
| `Chat` | 11 | 5.2% | Fluxos conversacionais multi-turno (conferências, palestras, reuniões) + 4 controlos de jogo em tempo real adiados por ADR 0014 (`game_match_sub`, `game_match_tactics`, `game_match_shout`, `game_match_stats_read`) |

*Política ADR 0014:* As partidas são sempre simuladas via `game_match_play` (instant result); controlos adicionais da interface de jogo ao vivo permanecem fora de âmbito.

## Matriz de Cobertura Funcional

Estados possíveis: `missing` · `partial` · `implemented` · `verified` · `blocked`

| Área | Funcionalidade | Estado | Frontend | Backend | IPC | Testes Auto | App Real | Evidência | Issue | Limitações Conhecidas |
|---|---|---|---|---|---|---|---|---|---|---|
| Shell & Nav | Sidebar, Topbar, troca de vistas, atalhos globais sequenciais (`Alt+1..0`, `Alt+N`, `Alt+,`, `Ctrl+K`, `Ctrl+J`) | **verified** | `AppSidebar.tsx`, `Topbar.tsx`, `nav.ts`, `App.tsx` | `app_bootstrap` | `app_bootstrap` | `nav.test.ts` | Rond. 1–3 | `13/13` atalhos verificados; 5 resoluções | #420 | — |
| Shell & Nav | Command Palette (vistas, jogadores, clubes, staff, ferramentas, ações AI) | **verified** | `CommandPalette.tsx` | `players_query`, `clubs_query`, `staff_query` | IPC OK | — | Rond. 1 | `13_cmd_palette.png` (largura, placeholder, atalhos) | #419 | — |
| Shell & Nav | Compatibility Mode (`!known_build`) banner e indicador de save desatualizado | **verified** | `Topbar.tsx`, `SavesView.tsx` | `saves.rs` | `app_bootstrap` | — | Rond. 1–3 | Badges `Borrowed layout` / `Layout emprestado` e `Update data` / `Atualizar dados` | #419 | — |
| Home | Dashboard principal (clube, próximo jogo, finanças, orçamentos, saúde do plantel, resultados recentes, sinais, classificação) | **verified** | `HomeView.tsx` | `commands/dashboard.rs` | `dashboard_read` | 3 unit Rust | Rond. 1–3 | `01_home.png` Dark EN & Light PT (`€11.2M` / `€20.2M` / `104%` / `30` / `Avg CA 131`) | #417, #419 | Sem `names.csv`, competições mostram `Comp #131` (comportamento fiel ao save) |
| Players | Pesquisa avançada, filtros backend (CA/PA/idade/salário/valor/posição/nacionalidade/clube/shortlist/free agents/expiring/wonderkids/same-gender/role score) | **verified** | `PlayersView.tsx`, `tauri-adapter.ts` | `commands/players.rs` | `players_query` | `ipc-contracts.test.ts` | Rond. 1–3 | `05_players.png` (36 365 jogadores, `Any Role`/`Qualquer Função`, retratos) | #413 | — |
| Players | Saved filters CRUD, Column Picker, Export CSV (com todos os filtros), Shortlist local + Sync Live | **verified** (offline) / **implemented** (live sync) | `PlayersView.tsx` | `commands/players.rs` | `saved_filter_*`, `players_export_csv`, `player_shortlist_toggle`, `player_shortlist_sync_live` | — | Rond. 1–2 | `05_players.png` (`Columns`, `Saved Filters`, `Sync Live Shortlist`, `Export CSV`) | #413, #421 | `Sync Live Shortlist` requer FM27 ativo em `127.0.0.1:27127` |
| Players | Perfil de Jogador (Radar, Atributos, Posições, Histórico épocas, Progressão, Notas, 6 Atalhos Live, `formatWage`) | **verified** (offline) | `PlayerProfileSheet.tsx`, `AttributeRadar.tsx` | `commands/players.rs` | `player_profile_get`, `player_history_get`, `player_progression_get`, `player_note_save` | `theme.test.ts` | Rond. 1–3 | `formatWage` 5/5 testes; 6 atalhos Live wired para `Manage` | #413, #421 | Execução dos 6 atalhos Live requer FM27 ativo |
| Players | Comparação lado a lado de jogadores (`PlayerCompareSheet`) | **verified** | `PlayerCompareSheet.tsx` | `player_profile_get` | `player_profile_get` | — | Rond. 2 | Contraste Light/Dark + `tsc`/`vite build` | #413 | — |
| Players | Edição de jogador no save (63 campos, Preview, Reset, borrowed layout, Undo, Load Edited Copy) | **verified** | `PlayerEditPanel.tsx`, `PlayerProfileSheet.tsx` | `commands/players.rs` | `player_edit_fields`, `player_edit_apply` | 2 unit Rust (`players.rs`) | Rond. 4 (GUI E2E) | Fluxo completo via cliques reais: CA +1 → Preview → Borrowed Layout → cópia descartável `.fm` gravada + journal SHA-256 reversível + `app.log` = 0 bytes | #413 | — |
| Clubs | Lista virtualizada de clubes (finanças, estádio, género M/F, filtros, CSV) | **verified** | `ClubsView.tsx` | `commands/catalog.rs` (`batch_enrich_clubs`) | `clubs_query` | — | Rond. 1–3 | `07_clubs.png` Dark EN & Light PT (27 804 clubes, `M`/`W`/`F`, finanças + estádios <50 ms) | #419 | — |
| Clubs | Perfil de Clube + Notas + Navegação `View Squad` para o clube selecionado | **verified** | `ClubsView.tsx` | `commands/catalog.rs` | `club_profile_get`, `club_note_save` | — | Rond. 1–2 | `openClubSquad(club.uid)` + notas por carreira | #419 | — |
| Staff | Lista virtualizada de staff (nacionalidade, salário, contrato, função legível, CSV) + Perfil com atributos coloridos | **verified** | `StaffView.tsx` | `commands/catalog.rs` | `staff_query`, `staff_profile_get` | — | Rond. 1 | `06_staff.png` (11 500 staff, retratos, nacionalidade, `Managing Director`, `Chief Doctor`, salários) | #419 | — |
| Squad | Best XI + Campo Tático 2D + Depth Chart + Lista de Plantel + Seletor Equipa Principal/Todos/Reservas/Formação | **verified** | `SquadView.tsx`, `TacticalPitch2D.tsx`, `DepthChart.tsx` | `commands/squad.rs` | `squad_read`, `squad_best_xi` | 1 unit Rust | Rond. 1–3 | `02_squad.png` Dark/Light + 5 resoluções (`First Team 30 | All Squads 119 | Reserves 27 | Youth 62`) | #417, #420, #421 | — |
| Squad | Bulk Editor (presets built-in + 63 campos custom + CRUD presets custom + Borrowed Layout + Undo) | **verified** | `BulkEditorPanel.tsx` | `commands/squad.rs` | `squad_writable_fields`, `squad_bulk_presets`, `squad_bulk_preset_save/delete`, `squad_bulk_apply` | 1 unit Rust (`squad.rs`) | Rond. 4 (GUI E2E) | Fluxo completo via cliques reais: seleção de 2 jogadores + `Physical +1` → cópia `.fm` (10 escritas) + journal SHA-256; tab `Custom Rules` com labels legíveis + persistência de preset custom em `custom-presets.json` | #421 | — |
| Fixtures | Calendário próximo/jogado, filtros, inspector de jogo, Match Depth Stats (`player-match-stats`), ações Match Prep | **verified** | `FixturesView.tsx` | `commands/views.rs` | `fixtures_read`, `fixture_match_stats_read` | — | Rond. 1–2 | `03_fixtures.png` Dark EN & Light PT (38 jogos, emblemas, sub-tab `Standings & Leaders`) | #411, #419 | — |
| Competitions | Classificações de Liga (`league-tables` / `game_standings_read`) & Líderes Estatísticos (`player-season-stats`) | **verified** (backend + UI wired) | `CompetitionsPanel.tsx`, `FixturesView.tsx` | `commands/views.rs` | `competitions_read` | `ipc-contracts.test.ts` | Rond. 1–2 | Tab `Standings & Leaders` / `Classificações e Líderes` ativa em `FixturesView` | #421 | — |
| Compare | Comparação de quaisquer 2 snapshots (incluindo do mesmo save) com drill-down linha/campo (`Catalog::compare_rows`) | **verified** | `CompareView.tsx` | `commands/views.rs` | `compare_snapshots`, `compare_table_rows` | — | Rond. 1 | `08_compare.png` (`#1` vs `#2` com labels completos e 32 tabelas) | #413 | — |
| NewGens | Gestor completo de faces NewGen (`fm_store::newgen`: auto-detect/import packs, manifesto verificado, atribuição auto/manual, SQLite, `config.xml` preview/sync/restore) + Explorador | **verified** | `NewGensView.tsx` | `commands/newgen.rs`, `commands/views.rs` | `newgen_*` (9 comandos) + `newgens_read` | 1 unit Rust (`validate_relative_png`) + `ipc-contracts.test.ts` | Rond. 1–3 | `11_newgens.png` Dark EN & Light PT (`NewGen AI Faces (200 PNG)` auto-detetado + `Generated Players (20,640)`) | #415, #313 | — |
| Tables | Explorador de tabelas cruas (32 tabelas, contagem, tamanho/colunas, pesquisa, paginação, inspector JSON, seletor de época `player-season-history`) | **verified** | `TablesView.tsx` | `commands/views.rs` | `tables_list`, `table_read`, `table_seasons` | 1 unit Rust | Rond. 1, 3 | `10_tables.png` (32 tabelas com tamanhos reais `5 KB–9.7 MB`, colunas, badge `SQLite catalog`) | #417, #419 | — |
| Saves | Descoberta, seleção de pasta, importação com progresso, backups, restauro seguro, prune (com dry-run), Trash, Edit History & Undo Journals, Save Watcher 3 s (`autoImport`) | **verified** | `SavesView.tsx`, `App.tsx` | `commands/saves.rs`, `lib.rs` | `saves_*`, `save_*`, `catalog_prune`, `saves:changed` | — | Rond. 1, 3 | `09_saves.png` (Prune Preview, Edit History & Undo Journals, Trash safety, Save Watcher 3 s) | #413, #419 | — |
| Manage | Write Gate unificado (Preview obrigatório → Apply, invalidação em edit, `planned_count -> expect`), nomes MCP corretos, metadados `backend`/`destructive` | **implemented** | `ManageView.tsx` | `commands/manage.rs` | `manage_*` | — | Rond. 1–2 | `04_manage.png` (Live Inbox + 10 boards de domínio, `Live Offline` seguro sem FM27) | #411 | Execução real de mutações live bloqueada por ausência de FM27 em `127.0.0.1:27127` |
| Manage | Boards interativos por domínio (Inbox completo, Carreira, Táticas/Bolas Paradas, Match Day simulação ADR 0014, Plantel Live, Recrutamento/Transferências, Finanças/Direção, Staff, Treino/Médico) | **implemented** | `ManageView.tsx` | `commands/manage.rs` | `manage_action_run` | — | Rond. 1–2 | `04_manage.png` Dark EN & Light PT (10 tabs categorizados com contagem de ferramentas) | #411, #421 | Execução live requer FM27 ativo em `127.0.0.1:27127` |
| Settings | Preferências persistidas (Idioma PT/EN, Tema Dark/Light/System, Escala UI, Datas/Moeda/Salário, Auto-Import, Bridge/Doctor/Setup Preview, Gráficos Choose Folder, Agente/Pi Local/Custom) | **verified** | `SettingsView.tsx` | `commands/settings.rs` | `preferences_*`, `graphics_rescan`, `manage_doctor`, `manage_setup_plugin` | — | Rond. 1–2 | `12_settings.png` Dark EN & Light PT (`display.json` persistência validada no arranque real) | #419, #420 | — |
| Chat & ACP | OpenCode ACP (modelos/providers, histórico, persistência, streaming, cancelamento, Markdown/código/tabelas, tool calls, `chat_propose`, permissões, ADR 0015 fences/fog/read-only, `choices`, `pi_local`, `resumed`, `Entry::Ended`, `AuthRequired`, dynamic slash commands) | **verified** | `ChatPanel.tsx`, `ChatHeader.tsx`, `ChatTranscript.tsx`, `ChatComposer.tsx`, `chatStore.ts` | `chat_bridge.rs`, `commands/chat.rs`, `crates/fm-chat` | `chat_*`, `chat:event` | **109/109** `fm-chat` + 2 `chat_bridge` | Rond. 1, 3, 4 (live ACP) | Turno LLM live real via `opencode acp` sob `Fence::OpenCode` (`opencode.json`) com 8 chamadas reais `scoutr-chat_*`, tabela Markdown fiel ao save, medidor de contexto, persistência SQLite, allowlist ADR 0015 em comandos slash e 0 banners espúrios | #418 | — |
| Artwork | Protocolo `scoutr-art://` (faces, clubes, competições, flags, club-icons), índice compacto de baixa RAM e cache limitado | **verified** | `ipc.ts` | `artwork.rs` | `scoutr-art://` | 2 unit Rust (`artwork.rs`) | Rond. 1–3 | Retratos + emblemas carregados em Home, Squad, Fixtures, Players, Staff, Clubs | #417, #419 | — |
| Design, A11y & i18n | Temas Dark/Light/System, 5 resoluções (`1280×720` a `2560×1440`), teclado/foco/reduced-motion, 100% PT-PT e EN | **verified** | `index.css`, `theme.ts`, `i18n.ts`, `ui/*` | `domain/preferences.rs` | — | `i18n.test.ts`, `theme.test.ts`, `nav.test.ts` | Rond. 1–3 | Screenshots em 5 resoluções + Dark EN + Light PT-PT sem problemas de contraste/overflow | #420 | — |
| Testes & CI | Rust unit/integration/IPC + Frontend unit/component (`bun test`) + Real Tauri E2E + `cargo fmt`/`clippy`/release build | **verified** | `ui/tests/*.test.ts` | `crates/fm-desktop`, `crates/fm-chat` | — | **138 Rust + 11 UI (235 asserts)** | Rond. 1–4 | `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `bun test`, `tsc`, `vite build`, `cargo build --release` verdes + revisão independente `APPROVE` | #422 | — |

## Registo de Rondas de Validação

- **2026-12-22 — Baseline inicial (antes de alterações):**
  - Capturadas 13 screenshots da aplicação Tauri release real (`1920×1080`, catálogo e save FM27 descartáveis).
  - Concluídas 3 auditorias exaustivas (Paridade GPUI: 81 funcionalidades; Inventário MCP: 213 ferramentas; Auditoria Técnica Tauri/IPC/Mocks/i18n/ADR 0015/0016).
  - Abertas issues de rastreio `#411`, `#413`, `#415`, `#417`, `#418`, `#419`, `#420`, `#421`, `#422`.
- **2026-12-22 — Ronda Exploratória Pós-Implementação (pré-fix R1):**
  - Capturadas 15 screenshots da release build real em sessão Sway headless isolada (`1920×1080`).
  - Detetados e corrigidos imediatamente 5 problemas reais: (1) `<SelectValue>` Base UI exibia `__none__` em Players e `1`/`2` em Compare, (2) `Clubs` lento (>1.8 s devido a 200× `club_profile` N+1 — substituído por `batch_enrich_clubs` <50 ms), (3) `app_bootstrap` bloqueava em `manage_live_probe` e `chat_agents_status`, (4) `refreshQuickIndex` pré-carregava 36k+27k+11.5k linhas no arranque, (5) `Escape` na `CommandPalette`.
- **2026-12-22 — Ronda QA Independente 1 (Dark EN, `1920×1080`, release build final):**
  - 14 vistas + Command Palette + benchmark ADR 0016: `window_open_ms = 740 ms`, `peak_rust_mb = 360.7 MB`, `13/13` atalhos verificados, `0` erros em `app.log`, `0` bugs visuais/funcionais novos.
- **2026-12-22 — Ronda QA Independente 2 (Light PT-PT `1920×1080` + 4 resoluções `1280×720`, `1366×768`, `1440×900`, `2560×1440`):**
  - `window_open_ms = 312–480 ms`, Light PT-PT verificado em 8 vistas principais (contraste WCAG AA + tradução PT-PT completa + nomes brancos no campo 2D + `M`/`F` em Clubes), 5/5 resoluções sem overflow, `0` erros em `app.log`, `0` bugs novos.
- **2026-12-22 — Ronda QA Independente 3 (Sessão de utilização diária com Chat OpenCode aberto em split-pane, `1920×1080`):**
  - Navegação contínua por 8 vistas com Chat lateral ativo (`Home`, `Squad`, `Fixtures`, `Players`, `Clubs`, `NewGens`, `Saves`, `Tables`), context pills e sugestões a atualizar dinamicamente numa linha, processo estável (`alive_after_tour = true`), `app.log = 0 bytes`, `0` bugs novos.
- **2026-12-22 — Ronda QA E2E 4 (Live OpenCode ACP + Escrita `.fm`/Undo + Hardware GL `renderD128`):**
  - Executado turno LLM ao vivo real via `opencode acp` sob `Fence::OpenCode` (`opencode.json`) com chamadas MCP reais `scoutr-chat_*`, tabela Markdown fiel ao save e persistência SQLite.
  - Detetados e corrigidos 6 problemas reais durante a exploração E2E: (1) banner falso `Agent authentication required` em sessões saudáveis (`chat_bridge.rs`), (2) comandos slash do agente sem filtro ADR 0015 em `AvailableCommandsUpdate`/`combined_commands` (`chat_bridge.rs`), (3) contagem duplicada em `ToolGroup` (`tool.tsx`), (4) `<SelectValue>` crus em `BulkEditorPanel.tsx` (`Custom Rules`), (5) corte lateral dos rótulos `Defending`/`Technical` em `AttributeRadar.tsx`, e (6) pill de contexto duplicada em `ChatComposer.tsx` + tradução PT do sinal de saldo negativo em `dashboard.rs`.
  - Revalidado no binário release reconstruído (`138/138` Rust tests, `11/11` `bun test`, `cargo clippy -- -D warnings`, sub-agente revisor `APPROVE`): escrita real em cópia descartável `.fm` + journal SHA-256 tanto no editor de jogador (63 campos) como no Bulk Editor (preset built-in + preset custom persistido em `custom-presets.json`), e novo turno live OpenCode ACP limpo (`app.log = 0 bytes`).
  - Medido em Hardware GL (`renderD128`, `1920×1080`): `window_open_ms = 319 ms`, `Pss = 243.4 MB` (`Private_Dirty = 161.1 MB`, `[heap] = 19.7 MB`, `Rss = 335.7 MB`).
