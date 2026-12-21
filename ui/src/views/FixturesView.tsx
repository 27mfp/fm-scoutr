import * as React from "react";
import { toast } from "sonner";
import {
  Bot,
  CalendarDays,
  RefreshCw,
  Search,
  Shield,
  Swords,
  Trophy,
  Users,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import {
  clubBadgeUrl,
  ipc,
  type FixtureRowDto,
  type FixturesDto,
} from "@/lib/ipc";
import { formatGameDate, initialsFor } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type FixtureFilter = "all" | "upcoming" | "played";

function MatchCrest({
  uniqueId,
  name,
  sizeClass = "size-8 text-[11px]",
}: {
  uniqueId: number | null;
  name: string;
  sizeClass?: string;
}) {
  const [failed, setFailed] = React.useState(false);
  const src = clubBadgeUrl(uniqueId);

  React.useEffect(() => {
    setFailed(false);
  }, [uniqueId]);

  if (src && !failed) {
    return (
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className={cn(
          "shrink-0 rounded-lg border border-border/70 bg-[var(--bg-elevated)] object-contain p-0.5",
          sizeClass
        )}
      />
    );
  }
  return (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center rounded-lg border border-border/70 bg-[var(--bg-elevated)] font-semibold text-emerald-400",
        sizeClass
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

function resultBadgeClass(res: "W" | "D" | "L" | null): string {
  switch (res) {
    case "W":
      return "border-emerald-500/45 bg-emerald-500/15 text-emerald-300";
    case "D":
      return "border-amber-500/45 bg-amber-500/15 text-amber-300";
    case "L":
      return "border-rose-500/45 bg-rose-500/15 text-rose-300";
    default:
      return "border-border bg-muted/40 text-muted-foreground";
  }
}

function daysBetween(targetIso: string, refIso: string | null): number | null {
  const tMs = Date.parse(targetIso);
  if (Number.isNaN(tMs)) return null;
  const rMs = refIso ? Date.parse(refIso) : Date.now();
  if (Number.isNaN(rMs)) return null;
  return Math.round((tMs - rMs) / (1000 * 60 * 60 * 24));
}

export default function FixturesView() {
  const t = useT();
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const openManageProposal = useAppStore((s) => s.openManageProposal);
  const filterPlayersByClub = useAppStore((s) => s.filterPlayersByClub);
  const setView = useAppStore((s) => s.setView);
  const startImport = useAppStore((s) => s.startImport);

  const [fixtures, setFixtures] = React.useState<FixturesDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [filter, setFilter] = React.useState<FixtureFilter>("all");
  const [search, setSearch] = React.useState("");
  const [selectedId, setSelectedId] = React.useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = React.useState(0);

  React.useEffect(() => {
    if (activeSnapshotId == null) {
      setFixtures(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    ipc
      .fixturesRead(activeSnapshotId, activeSave?.clubUid ?? null)
      .then((dto) => {
        if (cancelled) return;
        setFixtures(dto);
        setSelectedId((prev) => {
          const all = [...dto.upcoming, ...dto.recent];
          if (prev && all.some((f) => f.id === prev)) return prev;
          return dto.upcoming[0]?.id ?? dto.recent[0]?.id ?? null;
        });
      })
      .catch((err) => {
        if (!cancelled) toast.error(String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSnapshotId, activeSave?.clubUid, reloadNonce]);

  const summary = React.useMemo(() => {
    const played = fixtures?.recent ?? [];
    let w = 0;
    let d = 0;
    let l = 0;
    let gf = 0;
    let ga = 0;
    for (const fx of played) {
      if (fx.result === "W") w++;
      else if (fx.result === "D") d++;
      else if (fx.result === "L") l++;
      if (fx.homeGoals != null && fx.awayGoals != null) {
        gf += fx.isManagedHome ? fx.homeGoals : fx.awayGoals;
        ga += fx.isManagedHome ? fx.awayGoals : fx.homeGoals;
      }
    }
    return { w, d, l, gf, ga, gd: gf - ga, totalPlayed: played.length };
  }, [fixtures?.recent]);

  const visibleFixtures = React.useMemo<FixtureRowDto[]>(() => {
    if (!fixtures) return [];
    let list: FixtureRowDto[];
    if (filter === "upcoming") list = fixtures.upcoming;
    else if (filter === "played") list = fixtures.recent;
    else list = [...fixtures.upcoming, ...fixtures.recent];

    const q = search.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (f) =>
        f.homeClub.toLowerCase().includes(q) ||
        f.awayClub.toLowerCase().includes(q) ||
        f.competition.toLowerCase().includes(q) ||
        f.date.includes(q)
    );
  }, [fixtures, filter, search]);

  const selectedFixture = React.useMemo(() => {
    if (!fixtures) return null;
    const all = [...fixtures.upcoming, ...fixtures.recent];
    return all.find((f) => f.id === selectedId) ?? visibleFixtures[0] ?? null;
  }, [fixtures, selectedId, visibleFixtures]);

  const handleAskOpenCodeMatch = async (fx: FixtureRowDto) => {
    const chat = useChatStore.getState();
    const app = useAppStore.getState();
    const opponent = fx.isManagedHome ? fx.awayClub : fx.homeClub;
    const venueLabel = fx.isManagedHome
      ? tr("Home", "Casa")
      : tr("Away", "Fora");

    chat.setOpen(true);
    const pill = {
      id: `fixture-${fx.id}`,
      kind: "club" as const,
      label: `vs ${opponent} (${fx.date})`,
      removable: true,
    };
    chat.attachContext(pill);
    await chat.ensureSession(activeSave?.careerKey ?? null);

    const prompt = fx.played
      ? lang === "pt"
        ? `Faz uma análise pós-jogo do ${fx.homeClub} ${fx.homeGoals ?? 0}–${fx.awayGoals ?? 0} ${fx.awayClub} (${fx.competition}, ${fx.date}, resultado: ${fx.result ?? "?"}). Que lições táticas devemos tirar para os próximos jogos?`
        : `Give me a post-match tactical review of ${fx.homeClub} ${fx.homeGoals ?? 0}–${fx.awayGoals ?? 0} ${fx.awayClub} (${fx.competition}, ${fx.date}, result: ${fx.result ?? "?"}). What tactical lessons should we apply next?`
      : lang === "pt"
        ? `Prepara o plano tático para ${fixtures?.clubName ?? activeSave?.clubName} vs ${opponent} (${venueLabel}, ${fx.competition}, ${fx.date}). Recomenda o XI inicial, mentalidade e ajustes contra o adversário.`
        : `Prepare a matchday tactical plan for ${fixtures?.clubName ?? activeSave?.clubName} vs ${opponent} (${venueLabel}, ${fx.competition}, ${fx.date}). Recommend starting XI, mentality, and opposition instructions.`;

    await chat.sendMessage(prompt, {
      savePath: app.activeSavePath,
      snapshotId: app.activeSnapshotId,
      clubName: fixtures?.clubName ?? activeSave?.clubName ?? null,
      gameDate: activeSave?.gameDate ?? null,
      activeView: "fixtures",
      attachedLabels: [pill.label],
    });
  };

  if (!activeSave || activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-xl flex-col items-center justify-center gap-4 p-8 text-center">
        <div className="flex size-12 items-center justify-center rounded-2xl border border-border bg-[var(--bg-surface)] text-emerald-400">
          <CalendarDays className="size-6" />
        </div>
        <div>
          <h2 className="text-base font-semibold text-foreground">{t("saves.noCareer")}</h2>
          <p className="mt-1 text-xs text-muted-foreground">
            {tr(
              "Import a save snapshot to inspect your upcoming schedule and played match results.",
              "Importa um snapshot para consultar o calendário e os resultados dos jogos disputados."
            )}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {activeSave && (
            <Button size="sm" onClick={() => void startImport(activeSave.path)}>
              {t("saves.import")}
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={() => setView("saves")}>
            {t("view.saves")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto flex h-full min-h-0 max-w-7xl flex-col gap-4 p-4 lg:p-6">
      {/* Header & W-D-L Summary Strip */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold tracking-tight text-foreground">
            {t("view.fixtures")}
          </h1>
          <p className="text-xs text-muted-foreground">
            {fixtures?.clubName ?? activeSave.clubName} ·{" "}
            {tr(
              "Upcoming schedule & played match inspector",
              "Calendário de jogos e inspetor de resultados"
            )}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {/* W-D-L Summary Strip */}
          <div className="flex items-center gap-1.5 rounded-lg border border-border/80 bg-[var(--bg-surface)] px-2.5 py-1 text-xs tabular-nums">
            <span className="font-semibold text-emerald-400">{summary.w}W</span>
            <span className="text-muted-foreground">·</span>
            <span className="font-semibold text-amber-300">{summary.d}D</span>
            <span className="text-muted-foreground">·</span>
            <span className="font-semibold text-rose-400">{summary.l}L</span>
            <span className="mx-1 h-3 w-px bg-border" />
            <span className="text-muted-foreground">
              {summary.gf}:{summary.ga} ({summary.gd >= 0 ? `+${summary.gd}` : summary.gd})
            </span>
          </div>

          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={loading}
            onClick={() => setReloadNonce((n) => n + 1)}
            className="h-8 gap-1.5 text-xs"
          >
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {tr("Reload", "Recarregar")}
          </Button>
        </div>
      </div>

      {/* Filter Chips + Search Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              {
                key: "all",
                label: tr("All", "Todos"),
                count: (fixtures?.upcoming.length ?? 0) + (fixtures?.recent.length ?? 0),
              },
              {
                key: "upcoming",
                label: tr("Upcoming", "Próximos"),
                count: fixtures?.upcoming.length ?? 0,
              },
              {
                key: "played",
                label: tr("Played", "Jogados"),
                count: fixtures?.recent.length ?? 0,
              },
            ] as const
          ).map((chip) => (
            <button
              key={chip.key}
              type="button"
              onClick={() => setFilter(chip.key)}
              className={cn(
                "inline-flex h-7 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors",
                filter === chip.key
                  ? "border-emerald-500/45 bg-emerald-500/15 text-emerald-300"
                  : "border-border/80 bg-[var(--bg-canvas)] text-muted-foreground hover:text-foreground"
              )}
            >
              <span>{chip.label}</span>
              <span className="text-[10px] tabular-nums opacity-75">{chip.count}</span>
            </button>
          ))}
        </div>

        <div className="relative w-full sm:w-64">
          <Search className="pointer-events-none absolute top-2 left-2.5 size-3.5 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={tr("Filter opponent or competition...", "Filtrar adversário ou competição...")}
            className="h-7 bg-[var(--bg-canvas)] pl-8 text-xs"
          />
        </div>
      </div>

      {/* Split-Pane Schedule + Selected Match Detail */}
      {loading && !fixtures ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-12">
          <div className="space-y-2 lg:col-span-7">
            {Array.from({ length: 7 }).map((_, i) => (
              <Skeleton key={i} className="h-14 rounded-xl" />
            ))}
          </div>
          <Skeleton className="h-80 rounded-xl lg:col-span-5" />
        </div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-4 lg:grid-cols-12">
          {/* Left Pane: Fixture List (No backdrop-blur on scrollable list) */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border/80 bg-[var(--bg-surface)] lg:col-span-7">
            <div className="min-h-0 flex-1 divide-y divide-border/50 overflow-y-auto scrollbar-thin">
              {visibleFixtures.length === 0 ? (
                <div className="flex h-48 items-center justify-center p-6 text-xs text-muted-foreground">
                  {tr("No fixtures match this filter.", "Sem jogos para este filtro.")}
                </div>
              ) : (
                visibleFixtures.map((fx) => {
                  const opponentName = fx.isManagedHome ? fx.awayClub : fx.homeClub;
                  const opponentUniqueId = fx.isManagedHome
                    ? fx.awayClubUniqueId
                    : fx.homeClubUniqueId;
                  const isSelected = selectedFixture?.id === fx.id;
                  const days = !fx.played
                    ? daysBetween(fx.date, activeSave.gameDate)
                    : null;

                  return (
                    <button
                      key={fx.id}
                      type="button"
                      onClick={() => setSelectedId(fx.id)}
                      className={cn(
                        "flex w-full items-center justify-between gap-3 px-3.5 py-2.5 text-left text-xs transition-colors hover:bg-muted/45",
                        isSelected &&
                          "border-l-2 border-l-emerald-500 bg-emerald-500/[0.07]"
                      )}
                    >
                      <div className="flex min-w-0 items-center gap-3">
                        <div className="w-20 shrink-0 text-[11px] tabular-nums text-muted-foreground">
                          {formatGameDate(fx.date, preferences.dateStyle)}
                        </div>
                        <span
                          className={cn(
                            "inline-flex size-5 shrink-0 items-center justify-center rounded border text-[10px] font-bold",
                            fx.isManagedHome
                              ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                              : "border-sky-500/40 bg-sky-500/15 text-sky-300"
                          )}
                        >
                          {fx.isManagedHome ? "H" : "A"}
                        </span>
                        <MatchCrest uniqueId={opponentUniqueId} name={opponentName} />
                        <div className="min-w-0">
                          <div className="truncate font-semibold text-foreground">
                            {opponentName}
                          </div>
                          <div className="truncate text-[11px] text-muted-foreground">
                            {fx.competition}
                          </div>
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2 tabular-nums">
                        {fx.played ? (
                          <>
                            <span className="font-mono text-sm font-semibold text-foreground">
                              {fx.homeGoals ?? 0} – {fx.awayGoals ?? 0}
                            </span>
                            <span
                              className={cn(
                                "inline-flex size-6 items-center justify-center rounded border text-[11px] font-bold",
                                resultBadgeClass(fx.result)
                              )}
                            >
                              {fx.result ?? "—"}
                            </span>
                          </>
                        ) : (
                          <Badge
                            variant="outline"
                            className="border-border/80 bg-[var(--bg-elevated)] text-[10px] text-muted-foreground"
                          >
                            {days != null && days >= 0
                              ? days === 0
                                ? tr("Today", "Hoje")
                                : tr(`In ${days}d`, `Em ${days}d`)
                              : tr("Upcoming", "Próximo")}
                          </Badge>
                        )}
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Pane: Selected Match Inspector */}
          <div className="lg:col-span-5">
            {selectedFixture ? (
              <Card className="sticky top-4 border-border/80 bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <div className="flex items-center justify-between gap-2">
                    <Badge
                      variant="secondary"
                      className="gap-1 border border-border/70 bg-[var(--bg-elevated)] text-[11px]"
                    >
                      <Trophy className="size-3 text-amber-400" />
                      {selectedFixture.competition}
                    </Badge>
                    <Badge
                      variant="outline"
                      className={cn(
                        "text-[11px] tabular-nums",
                        selectedFixture.played
                          ? resultBadgeClass(selectedFixture.result)
                          : "border-emerald-500/35 bg-emerald-500/10 text-emerald-300"
                      )}
                    >
                      {selectedFixture.played
                        ? tr("Full Time", "Terminado")
                        : tr("Upcoming Fixture", "Próximo Jogo")}
                    </Badge>
                  </div>
                  <CardTitle className="mt-2 text-base font-semibold">
                    {selectedFixture.homeClub} vs {selectedFixture.awayClub}
                  </CardTitle>
                  <CardDescription className="flex items-center gap-1.5 text-xs tabular-nums">
                    <CalendarDays className="size-3.5" />
                    {formatGameDate(selectedFixture.date, preferences.dateStyle)} ·{" "}
                    {selectedFixture.isManagedHome
                      ? tr("Home Match", "Jogo em Casa")
                      : tr("Away Match", "Jogo Fora")}
                  </CardDescription>
                </CardHeader>

                <CardContent className="space-y-4">
                  {/* Scoreboard Box */}
                  <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 rounded-xl border border-border/70 bg-[var(--bg-elevated)]/60 p-4 text-center">
                    <div className="flex flex-col items-center gap-1.5">
                      <MatchCrest
                        uniqueId={selectedFixture.homeClubUniqueId}
                        name={selectedFixture.homeClub}
                        sizeClass="size-12 text-xs"
                      />
                      <span
                        className={cn(
                          "line-clamp-2 text-xs font-semibold",
                          selectedFixture.isManagedHome
                            ? "text-emerald-400"
                            : "text-foreground"
                        )}
                      >
                        {selectedFixture.homeClub}
                      </span>
                      <span className="text-[10px] uppercase tracking-wider text-muted-foreground">
                        {tr("Home", "Casa")}
                      </span>
                    </div>

                    <div className="flex flex-col items-center gap-1">
                      {selectedFixture.played ? (
                        <>
                          <div className="font-mono text-2xl font-bold tracking-tight tabular-nums text-foreground">
                            {selectedFixture.homeGoals ?? 0} – {selectedFixture.awayGoals ?? 0}
                          </div>
                          {selectedFixture.result && (
                            <span
                              className={cn(
                                "rounded border px-2 py-0.5 text-[11px] font-bold",
                                resultBadgeClass(selectedFixture.result)
                              )}
                            >
                              {selectedFixture.result === "W"
                                ? tr("Win", "Vitória")
                                : selectedFixture.result === "D"
                                  ? tr("Draw", "Empate")
                                  : tr("Loss", "Derrota")}
                            </span>
                          )}
                        </>
                      ) : (
                        <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] px-3 py-1.5 font-mono text-sm font-bold text-emerald-400">
                          VS
                        </div>
                      )}
                    </div>

                    <div className="flex flex-col items-center gap-1.5">
                      <MatchCrest
                        uniqueId={selectedFixture.awayClubUniqueId}
                        name={selectedFixture.awayClub}
                        sizeClass="size-12 text-xs"
                      />
                      <span
                        className={cn(
                          "line-clamp-2 text-xs font-semibold",
                          !selectedFixture.isManagedHome
                            ? "text-emerald-400"
                            : "text-foreground"
                        )}
                      >
                        {selectedFixture.awayClub}
                      </span>
                      <span className="text-[10px] uppercase tracking-wider text-muted-foreground">
                        {tr("Away", "Fora")}
                      </span>
                    </div>
                  </div>

                  {/* Quick Actions */}
                  <div className="flex flex-col gap-2">
                    <Button
                      type="button"
                      size="sm"
                      onClick={() => void handleAskOpenCodeMatch(selectedFixture)}
                      className="w-full justify-start gap-2"
                    >
                      <Bot className="size-4" />
                      {selectedFixture.played
                        ? tr(
                            "Ask OpenCode for Post-Match Review",
                            "Pedir Análise Pós-Jogo ao OpenCode"
                          )
                        : tr(
                            "Ask OpenCode for Match Prep Briefing",
                            "Pedir Preparação de Jogo ao OpenCode"
                          )}
                    </Button>

                    <div className="grid grid-cols-2 gap-2">
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          openManageProposal("game_match_status", {
                            fixture_id: selectedFixture.id,
                          })
                        }
                        className="gap-1.5 text-xs"
                      >
                        <Swords className="size-3.5" />
                        {tr("Manage → Match Day", "Gestão → Dia de Jogo")}
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          filterPlayersByClub(
                            selectedFixture.isManagedHome
                              ? selectedFixture.awayClub
                              : selectedFixture.homeClub
                          )
                        }
                        className="gap-1.5 text-xs"
                      >
                        <Users className="size-3.5" />
                        {tr("Scout Opponent", "Observar Adversário")}
                      </Button>
                    </div>

                    {!selectedFixture.played && (
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        onClick={() =>
                          openManageProposal("game_opposition_report_read", {
                            opponent: selectedFixture.isManagedHome
                              ? selectedFixture.awayClub
                              : selectedFixture.homeClub,
                            club_uid: selectedFixture.isManagedHome
                              ? selectedFixture.awayClubUid
                              : selectedFixture.homeClubUid,
                          })
                        }
                        className="w-full justify-start gap-2 text-xs text-muted-foreground hover:text-foreground"
                      >
                        <Shield className="size-3.5" />
                        {tr("Open Live Opposition Report", "Abrir Relatório do Adversário")}
                      </Button>
                    )}
                  </div>
                </CardContent>
              </Card>
            ) : (
              <Card className="border-border/80 bg-[var(--bg-surface)]">
                <CardContent className="flex h-64 items-center justify-center text-xs text-muted-foreground">
                  {tr(
                    "Select a fixture on the left to inspect match details.",
                    "Seleciona um jogo à esquerda para inspecionar os detalhes."
                  )}
                </CardContent>
              </Card>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
