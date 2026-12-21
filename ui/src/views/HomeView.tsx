import * as React from "react";
import { toast } from "sonner";
import {
  AlertCircle,
  Bot,
  CalendarDays,
  FileWarning,
  FolderOpen,
  HeartPulse,
  Inbox,
  Radio,
  RefreshCw,
  Shield,
  Sliders,
  Sparkles,
  Star,
  Swords,
  Wallet,
} from "lucide-react";
import { PlayerProfileSheet } from "@/components/players/PlayerProfileSheet";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import { Skeleton } from "@/components/ui/skeleton";
import {
  clubBadgeUrl,
  ipc,
  playerPortraitUrl,
  type DashboardContractAlertDto,
  type DashboardDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  formatGameDate,
  formatMoney,
  initialsFor,
  wagePeriodSuffix,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

function ClubCrest({
  uniqueId,
  name,
  sizeClass = "size-12 text-sm",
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
          "shrink-0 rounded-xl border border-border/80 bg-[var(--bg-elevated)] object-contain p-1",
          sizeClass
        )}
      />
    );
  }
  return (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/10 font-bold tracking-tight text-emerald-400",
        sizeClass
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

function SmallAvatar({ uniqueId, name }: { uniqueId: number | null; name: string }) {
  const [failed, setFailed] = React.useState(false);
  const src = playerPortraitUrl(uniqueId);

  if (src && !failed) {
    return (
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className="size-8 shrink-0 rounded-lg border border-border/70 bg-[var(--bg-elevated)] object-cover"
      />
    );
  }
  return (
    <div className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-border/70 bg-[var(--bg-elevated)] text-[11px] font-semibold text-emerald-400">
      {initialsFor(name)}
    </div>
  );
}

function formPillClass(res: "W" | "D" | "L"): string {
  switch (res) {
    case "W":
      return "border-emerald-500/40 bg-emerald-500/15 text-emerald-300";
    case "D":
      return "border-amber-500/40 bg-amber-500/15 text-amber-300";
    case "L":
      return "border-rose-500/40 bg-rose-500/15 text-rose-300";
  }
}

function venueBadgeMeta(venue: "home" | "away" | "neutral") {
  switch (venue) {
    case "home":
      return { code: "H", cls: "border-emerald-500/40 bg-emerald-500/15 text-emerald-300" };
    case "away":
      return { code: "A", cls: "border-sky-500/40 bg-sky-500/15 text-sky-300" };
    case "neutral":
      return { code: "N", cls: "border-amber-500/40 bg-amber-500/15 text-amber-300" };
  }
}

export default function HomeView() {
  const t = useT();
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const liveStatus = useAppStore((s) => s.liveStatus);
  const preferences = useAppStore((s) => s.preferences);
  const activePlayerUid = useAppStore((s) => s.activePlayerUid);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const openManageProposal = useAppStore((s) => s.openManageProposal);
  const setView = useAppStore((s) => s.setView);
  const startImport = useAppStore((s) => s.startImport);
  const chooseSaveFolder = useAppStore((s) => s.chooseSaveFolder);
  const importProgress = useAppStore((s) => s.importProgress);

  const [dashboard, setDashboard] = React.useState<DashboardDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [reloadNonce, setReloadNonce] = React.useState(0);

  React.useEffect(() => {
    if (activeSnapshotId == null) {
      setDashboard(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    ipc
      .dashboardRead(activeSnapshotId, activeSavePath)
      .then((dto) => {
        if (!cancelled) setDashboard(dto);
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
  }, [activeSnapshotId, activeSavePath, reloadNonce]);

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const sendOpenCodeBriefing = async (
    prompt: string,
    pill?: { id: string; kind: "club" | "player" | "custom"; label: string },
    selectedPlayerUid?: number | null
  ) => {
    const chat = useChatStore.getState();
    const app = useAppStore.getState();
    chat.setOpen(true);
    if (pill) {
      chat.attachContext({ ...pill, removable: true });
    }
    await chat.ensureSession(activeSave?.careerKey ?? null);
    await chat.sendMessage(prompt, {
      savePath: app.activeSavePath,
      snapshotId: app.activeSnapshotId,
      clubName: dashboard?.clubName ?? activeSave?.clubName ?? null,
      gameDate: dashboard?.gameDate ?? activeSave?.gameDate ?? null,
      activeView: "home",
      selectedPlayerUid: selectedPlayerUid ?? null,
      attachedLabels: pill ? [pill.label] : undefined,
    });
  };

  const handleTacticalBriefing = () => {
    if (!dashboard?.nextMatch) return;
    const nm = dashboard.nextMatch;
    const prompt =
      lang === "pt"
        ? `Prepara um briefing tático pré-jogo para ${dashboard.clubName} vs ${nm.opponentName} (${nm.competition}, ${nm.venue === "home" ? "Casa" : nm.venue === "away" ? "Fora" : "Neutro"}, ${nm.date}). Recomenda o melhor XI, mentalidade, instruções contra o adversário e jogadores-chave a vigiar.`
        : `Prepare a pre-match tactical briefing for ${dashboard.clubName} vs ${nm.opponentName} (${nm.competition}, ${nm.venue}, ${nm.date}). Recommend our Best XI, tactical mentality, key opposition threats, and match adjustments.`;
    void sendOpenCodeBriefing(prompt, {
      id: `match-${nm.opponentName}`,
      kind: "club",
      label: `vs ${nm.opponentName}`,
    });
  };

  const handleContractOpenCode = (e: React.MouseEvent, alert: DashboardContractAlertDto) => {
    e.stopPropagation();
    const prompt =
      lang === "pt"
        ? `O contrato de ${alert.name} (${alert.position}, ${alert.age} anos) expira em ${alert.expiresOn}. Analisa o seu papel no plantel e recomenda se devemos renovar (e com que teto salarial) ou procurar um substituto no mercado.`
        : `${alert.name} (${alert.position}, age ${alert.age}) has a contract expiring on ${alert.expiresOn}. Evaluate whether we should renew (including wage ceiling) or identify younger replacement targets.`;
    void sendOpenCodeBriefing(
      prompt,
      { id: `player-${alert.playerUid}`, kind: "player", label: alert.name },
      alert.playerUid
    );
  };

  // Empty Onboarding State
  if (!activeSave || activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-xl flex-col items-center justify-center gap-5 p-8 text-center">
        <div className="flex size-14 items-center justify-center rounded-2xl border border-emerald-500/30 bg-emerald-500/10 text-emerald-400">
          <Shield className="size-7" />
        </div>
        <div className="space-y-1.5">
          <h1 className="text-xl font-semibold tracking-tight text-foreground">
            {tr("Manager Command Center", "Centro de Comando do Treinador")}
          </h1>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {activeSave
              ? tr(
                  `${activeSave.clubName} (${activeSave.fileName}) hasn't been imported into the catalog yet. Import it to unlock scouting, tactics, and OpenCode briefings.`,
                  `${activeSave.clubName} (${activeSave.fileName}) ainda não foi importada para o catálogo. Importa para desbloquear scouting, tática e briefings OpenCode.`
                )
              : tr(
                  "Choose your Football Manager saves folder to load your active career dashboard.",
                  "Escolhe a pasta de gravações do Football Manager para carregar o painel da tua carreira."
                )}
          </p>
        </div>
        <div className="flex flex-wrap items-center justify-center gap-2">
          {activeSave ? (
            <Button
              size="sm"
              disabled={Boolean(importProgress)}
              onClick={() => void startImport(activeSave.path)}
              className="gap-1.5"
            >
              <RefreshCw className={cn("size-3.5", importProgress && "animate-spin")} />
              {t("saves.import")}
            </Button>
          ) : (
            <Button size="sm" onClick={() => void chooseSaveFolder()} className="gap-1.5">
              <FolderOpen className="size-3.5" />
              {t("saves.chooseFolder")}
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={() => setView("saves")}>
            {t("view.saves")}
          </Button>
        </div>
      </div>
    );
  }

  // Loading Skeleton State
  if (loading && !dashboard) {
    return (
      <div className="mx-auto flex max-w-7xl flex-col gap-4 p-4 lg:p-6">
        <Skeleton className="h-24 w-full rounded-xl" />
        <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
          <div className="flex flex-col gap-4 xl:col-span-7">
            <Skeleton className="h-44 rounded-xl" />
            <Skeleton className="h-56 rounded-xl" />
          </div>
          <div className="flex flex-col gap-4 xl:col-span-5">
            <Skeleton className="h-48 rounded-xl" />
            <Skeleton className="h-52 rounded-xl" />
          </div>
        </div>
      </div>
    );
  }

  const hasBlockers = (liveStatus?.blockers?.length ?? 0) > 0;
  const inLiveMatch = Boolean(liveStatus?.inLiveMatch);
  const showLiveBanner = inLiveMatch || hasBlockers;

  const wagePct =
    dashboard?.wageBudget && dashboard.wageBudget > 0 && dashboard.wageSpend != null
      ? Math.round((dashboard.wageSpend / dashboard.wageBudget) * 100)
      : 0;
  const wageProgressTone =
    wagePct >= 100
      ? "[&_[data-slot=progress-indicator]]:bg-rose-500"
      : wagePct >= 85
        ? "[&_[data-slot=progress-indicator]]:bg-amber-400"
        : "[&_[data-slot=progress-indicator]]:bg-emerald-500";

  return (
    <div className="mx-auto flex max-w-7xl flex-col gap-4 p-4 lg:p-6">
      {/* Compact Club Hero Card */}
      {dashboard && (
        <Card className="border-border/80 bg-[var(--bg-surface)] py-3.5">
          <CardContent className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex min-w-0 items-center gap-3.5">
              <ClubCrest
                uniqueId={dashboard.clubUniqueId}
                name={dashboard.clubName}
                sizeClass="size-12 text-sm"
              />
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h1 className="truncate text-lg font-semibold tracking-tight text-foreground">
                    {dashboard.clubName}
                  </h1>
                  {dashboard.leaguePosition != null && (
                    <Badge
                      variant="secondary"
                      className="border border-emerald-500/30 bg-emerald-500/10 text-[11px] font-semibold tabular-nums text-emerald-300"
                    >
                      #{dashboard.leaguePosition}
                      {dashboard.leagueName ? ` · ${dashboard.leagueName}` : ""}
                      {dashboard.points != null ? ` · ${dashboard.points} pts` : ""}
                      {dashboard.goalDifference != null
                        ? ` · ${dashboard.goalDifference >= 0 ? "+" : ""}${dashboard.goalDifference} GD`
                        : ""}
                    </Badge>
                  )}
                </div>
                <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs text-muted-foreground">
                  <span>{dashboard.managerName}</span>
                  <span>·</span>
                  <span className="inline-flex items-center gap-1 tabular-nums">
                    <CalendarDays className="size-3" />
                    {formatGameDate(dashboard.gameDate, preferences.dateStyle)}
                  </span>
                  {dashboard.form.length > 0 && (
                    <>
                      <span>·</span>
                      <div className="inline-flex items-center gap-1">
                        {dashboard.form.slice(-5).map((res, idx) => (
                          <span
                            key={idx}
                            className={cn(
                              "inline-flex size-5 items-center justify-center rounded border text-[10px] font-bold",
                              formPillClass(res)
                            )}
                          >
                            {res}
                          </span>
                        ))}
                      </div>
                    </>
                  )}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-2">
              {activeSave.isStale ? (
                <Button
                  type="button"
                  size="sm"
                  disabled={Boolean(importProgress)}
                  onClick={() => void startImport(activeSave.path)}
                  className="gap-1.5 bg-amber-500 text-amber-950 hover:bg-amber-400"
                >
                  <RefreshCw className={cn("size-3.5", importProgress && "animate-spin")} />
                  {t("saves.updateData")}
                </Button>
              ) : (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={loading}
                  onClick={() => setReloadNonce((n) => n + 1)}
                  className="gap-1.5 text-xs"
                >
                  <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
                  {tr("Refresh", "Atualizar")}
                </Button>
              )}
            </div>
          </CardContent>
        </Card>
      )}

      {/* Live Blocker / Match Alert Banner */}
      {showLiveBanner && (
        <div
          className={cn(
            "flex flex-wrap items-center justify-between gap-3 rounded-xl border px-4 py-3 text-xs",
            inLiveMatch
              ? "border-emerald-500/45 bg-emerald-500/10 text-emerald-100"
              : "border-amber-500/45 bg-amber-500/10 text-amber-100"
          )}
        >
          <div className="flex min-w-0 items-center gap-3">
            {inLiveMatch ? (
              <Radio className="size-4 shrink-0 animate-pulse text-emerald-400" />
            ) : (
              <AlertCircle className="size-4 shrink-0 text-amber-400" />
            )}
            <div className="min-w-0">
              <div className="font-semibold">
                {inLiveMatch
                  ? t("live.match")
                  : t("live.blockers", { count: liveStatus?.blockers.length ?? 0 })}
                {liveStatus?.blockers[0] ? ` — ${liveStatus.blockers[0].title}` : ""}
              </div>
              {liveStatus?.blockers[0]?.detail && (
                <div className="truncate text-[11px] opacity-85">
                  {liveStatus.blockers[0].detail}
                </div>
              )}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              type="button"
              size="xs"
              variant="secondary"
              onClick={() => openManageProposal("game_inbox_read", {})}
              className="gap-1"
            >
              <Inbox className="size-3" />
              {tr("Manage Inbox", "Caixa de Entrada")}
            </Button>
            <Button
              type="button"
              size="xs"
              variant="secondary"
              onClick={() => openManageProposal("game_tactics_set", {})}
              className="gap-1"
            >
              <Sliders className="size-3" />
              {tr("Tactics", "Tática")}
            </Button>
            <Button
              type="button"
              size="xs"
              variant="secondary"
              onClick={() => openManageProposal("game_match_status", {})}
              className="gap-1"
            >
              <Swords className="size-3" />
              {tr("Match Day", "Dia de Jogo")}
            </Button>
          </div>
        </div>
      )}

      {/* 2-Column Bento Grid */}
      {dashboard && (
        <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
          {/* LEFT COLUMN (7 cols) */}
          <div className="flex flex-col gap-4 xl:col-span-7">
            {/* Next Match Card */}
            <Card className="border-border/80 bg-[var(--bg-surface)]">
              <CardHeader className="pb-2">
                <CardTitle className="flex items-center gap-2 text-sm font-semibold">
                  <Swords className="size-4 text-emerald-400" />
                  {tr("Next Match", "Próximo Jogo")}
                </CardTitle>
                <CardDescription className="text-xs">
                  {dashboard.nextMatch
                    ? dashboard.nextMatch.competition
                    : tr("No upcoming fixture scheduled.", "Sem próximo jogo agendado.")}
                </CardDescription>
                {dashboard.nextMatch && (
                  <CardAction>
                    <Badge
                      variant="outline"
                      className="border-emerald-500/35 bg-emerald-500/10 text-[11px] font-semibold tabular-nums text-emerald-300"
                    >
                      {dashboard.nextMatch.daysUntil <= 0
                        ? tr("Matchday", "Hoje")
                        : dashboard.nextMatch.daysUntil === 1
                          ? tr("Tomorrow", "Amanhã")
                          : tr(
                              `In ${dashboard.nextMatch.daysUntil}d`,
                              `Em ${dashboard.nextMatch.daysUntil}d`
                            )}
                    </Badge>
                  </CardAction>
                )}
              </CardHeader>
              <CardContent className="space-y-4">
                {dashboard.nextMatch ? (
                  <>
                    <div className="flex items-center justify-between gap-4 rounded-xl border border-border/70 bg-[var(--bg-elevated)]/55 p-3.5">
                      <div className="flex min-w-0 items-center gap-3">
                        <ClubCrest
                          uniqueId={dashboard.nextMatch.opponentClubUniqueId}
                          name={dashboard.nextMatch.opponentName}
                          sizeClass="size-11 text-xs"
                        />
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-base font-semibold text-foreground">
                              {dashboard.nextMatch.opponentName}
                            </span>
                            <span
                              className={cn(
                                "inline-flex size-5 items-center justify-center rounded border text-[10px] font-bold",
                                venueBadgeMeta(dashboard.nextMatch.venue).cls
                              )}
                            >
                              {venueBadgeMeta(dashboard.nextMatch.venue).code}
                            </span>
                          </div>
                          <div className="mt-0.5 text-xs tabular-nums text-muted-foreground">
                            {formatGameDate(dashboard.nextMatch.date, preferences.dateStyle)} ·{" "}
                            {dashboard.nextMatch.competition}
                          </div>
                        </div>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        type="button"
                        size="sm"
                        onClick={handleTacticalBriefing}
                        className="gap-1.5"
                      >
                        <Sparkles className="size-3.5" />
                        {tr("Tactical Briefing (OpenCode)", "Briefing Tático (OpenCode)")}
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          openManageProposal("game_opposition_report_read", {
                            opponent: dashboard.nextMatch?.opponentName,
                            club_uid: dashboard.nextMatch?.opponentClubUid,
                          })
                        }
                        className="gap-1.5 text-xs"
                      >
                        <Shield className="size-3.5" />
                        {tr("Opposition Report", "Relatório do Adversário")}
                      </Button>
                    </div>
                  </>
                ) : (
                  <div className="rounded-lg border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
                    {tr("Schedule clear for now.", "Calendário livre de momento.")}
                  </div>
                )}
              </CardContent>
            </Card>

            {/* Expiring Contracts & Actionable Signals Card */}
            <Card className="border-border/80 bg-[var(--bg-surface)]">
              <CardHeader className="pb-2">
                <CardTitle className="flex items-center gap-2 text-sm font-semibold">
                  <FileWarning className="size-4 text-amber-400" />
                  {tr("Expiring Contracts & Signals", "Contratos a Expirar & Alertas")}
                </CardTitle>
                <CardDescription className="text-xs">
                  {tr(
                    "Click a player to inspect full radar & contract options, or ask OpenCode.",
                    "Clica num jogador para ver o perfil completo ou pede conselho ao OpenCode."
                  )}
                </CardDescription>
                <CardAction>
                  <div className="flex items-center gap-1.5">
                    {dashboard.unreadInboxCount > 0 && (
                      <button
                        type="button"
                        onClick={() => openManageProposal("game_inbox_read", {})}
                        className="inline-flex items-center gap-1 rounded-full border border-sky-500/35 bg-sky-500/10 px-2 py-0.5 text-[11px] font-medium tabular-nums text-sky-300 hover:bg-sky-500/20"
                      >
                        <Inbox className="size-3" />
                        {dashboard.unreadInboxCount}
                      </button>
                    )}
                    <Badge variant="outline" className="tabular-nums text-[11px]">
                      {dashboard.expiringContracts.length}
                    </Badge>
                  </div>
                </CardAction>
              </CardHeader>
              <CardContent className="space-y-1.5">
                {dashboard.expiringContracts.length === 0 ? (
                  <div className="rounded-lg border border-dashed border-border/80 p-5 text-center text-xs text-muted-foreground">
                    {tr(
                      "No urgent contract expirations detected.",
                      "Sem contratos urgentes a expirar."
                    )}
                  </div>
                ) : (
                  dashboard.expiringContracts.map((alert) => (
                    <div
                      key={alert.playerUid}
                      onClick={() => openPlayerDrawer(alert.playerUid)}
                      className="flex cursor-pointer items-center justify-between gap-3 rounded-lg border border-border/60 bg-[var(--bg-elevated)]/45 px-3 py-2 transition-colors hover:border-emerald-500/35 hover:bg-[var(--bg-elevated)]"
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <SmallAvatar uniqueId={alert.uniqueId} name={alert.name} />
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span className="truncate text-xs font-semibold text-foreground">
                              {alert.name}
                            </span>
                            <Badge
                              variant="secondary"
                              className="h-4 bg-[var(--bg-surface)] px-1 text-[10px]"
                            >
                              {alert.position}
                            </Badge>
                            {alert.age != null && (
                              <span className="text-[11px] tabular-nums text-muted-foreground">
                                {alert.age}y
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 text-[11px] tabular-nums text-amber-300/90">
                            {tr("Expires", "Expira")}{" "}
                            {formatGameDate(alert.expiresOn, preferences.dateStyle)} ·{" "}
                            {formatMoney(alert.wage, {
                              ...moneyOpts,
                              suffix: wagePeriodSuffix(preferences.wagePeriod),
                            })}
                          </div>
                        </div>
                      </div>

                      <Button
                        type="button"
                        size="xs"
                        variant="ghost"
                        onClick={(e) => handleContractOpenCode(e, alert)}
                        className="shrink-0 gap-1 text-[11px] text-emerald-400 hover:bg-emerald-500/15 hover:text-emerald-300"
                      >
                        <Bot className="size-3" />
                        {tr("Ask OpenCode", "OpenCode")}
                      </Button>
                    </div>
                  ))
                )}
              </CardContent>
            </Card>
          </div>

          {/* RIGHT COLUMN (5 cols) */}
          <div className="flex flex-col gap-4 xl:col-span-5">
            {/* Finances Snapshot Card */}
            <Card className="border-border/80 bg-[var(--bg-surface)]">
              <CardHeader className="pb-2">
                <CardTitle className="flex items-center gap-2 text-sm font-semibold">
                  <Wallet className="size-4 text-emerald-400" />
                  {tr("Finances Snapshot", "Resumo Financeiro")}
                </CardTitle>
              </CardHeader>
              <CardContent className="space-y-4">
                <div className="grid grid-cols-2 gap-3">
                  <div className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/55 p-3">
                    <div className="text-[11px] text-muted-foreground">
                      {tr("Overall Balance", "Saldo Global")}
                    </div>
                    <div
                      className={cn(
                        "mt-1 text-base font-semibold tabular-nums",
                        (dashboard.balance ?? 0) >= 0 ? "text-emerald-400" : "text-rose-400"
                      )}
                    >
                      {formatMoney(dashboard.balance, moneyOpts)}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/55 p-3">
                    <div className="text-[11px] text-muted-foreground">
                      {tr("Transfer Budget", "Orç. Transferências")}
                    </div>
                    <div className="mt-1 text-base font-semibold tabular-nums text-sky-400">
                      {formatMoney(dashboard.transferBudget, moneyOpts)}
                    </div>
                  </div>
                </div>

                {/* Wage Spend vs Wage Budget */}
                <div className="space-y-2 rounded-lg border border-border/70 bg-[var(--bg-elevated)]/40 p-3">
                  <div className="flex items-center justify-between text-xs">
                    <span className="font-medium text-foreground">
                      {tr("Wage Spend vs Budget", "Folha Salarial vs Orçamento")}
                    </span>
                    <span
                      className={cn(
                        "font-semibold tabular-nums",
                        wagePct >= 100
                          ? "text-rose-400"
                          : wagePct >= 85
                            ? "text-amber-300"
                            : "text-emerald-400"
                      )}
                    >
                      {wagePct}%
                    </span>
                  </div>
                  <Progress
                    value={Math.min(100, wagePct)}
                    className={cn("gap-0", wageProgressTone)}
                  />
                  <div className="flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
                    <span>
                      {formatMoney(dashboard.wageSpend, {
                        ...moneyOpts,
                        suffix: wagePeriodSuffix(preferences.wagePeriod),
                      })}
                    </span>
                    <span>
                      {tr("Budget", "Limite")}{" "}
                      {formatMoney(dashboard.wageBudget, {
                        ...moneyOpts,
                        suffix: wagePeriodSuffix(preferences.wagePeriod),
                      })}
                    </span>
                  </div>
                </div>
              </CardContent>
            </Card>

            {/* Squad Health Card */}
            <Card className="border-border/80 bg-[var(--bg-surface)]">
              <CardHeader className="pb-2">
                <CardTitle className="flex items-center gap-2 text-sm font-semibold">
                  <HeartPulse className="size-4 text-rose-400" />
                  {tr("Squad Health", "Saúde do Plantel")}
                </CardTitle>
              </CardHeader>
              <CardContent className="space-y-3.5">
                <div className="grid grid-cols-4 gap-2 tabular-nums">
                  <div className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/50 p-2 text-center">
                    <div className="text-[10px] text-muted-foreground">
                      {tr("Squad", "Plantel")}
                    </div>
                    <div className="mt-0.5 text-sm font-semibold text-foreground">
                      {dashboard.squadCount}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/50 p-2 text-center">
                    <div className="text-[10px] text-muted-foreground">
                      {tr("Avg Age", "Idade")}
                    </div>
                    <div className="mt-0.5 text-sm font-semibold text-foreground">
                      {dashboard.averageAge.toFixed(1)}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/50 p-2 text-center">
                    <div className="text-[10px] text-muted-foreground">
                      {tr("Avg CA", "CA Méd.")}
                    </div>
                    <div
                      className={cn(
                        "mt-0.5 text-sm font-semibold",
                        abilityColorClass(dashboard.averageCa)
                      )}
                    >
                      {dashboard.averageCa ?? "—"}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => setView("players")}
                    className="rounded-lg border border-border/70 bg-[var(--bg-elevated)]/50 p-2 text-center transition-colors hover:border-amber-400/40"
                  >
                    <div className="flex items-center justify-center gap-0.5 text-[10px] text-muted-foreground">
                      <Star className="size-2.5 text-amber-400" />
                      {tr("Shortlist", "Lista")}
                    </div>
                    <div className="mt-0.5 text-sm font-semibold text-amber-300">
                      {dashboard.shortlistCount}
                    </div>
                  </button>
                </div>

                {/* Injured Players List */}
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                    <span>{tr("Injured Players", "Jogadores Lesionados")}</span>
                    <span className="tabular-nums">{dashboard.injuries.length}</span>
                  </div>
                  {dashboard.injuries.length === 0 ? (
                    <div className="rounded-lg border border-emerald-500/25 bg-emerald-500/[0.06] px-3 py-2.5 text-xs text-emerald-300">
                      {tr("Full first-team squad fit and available.", "Plantel principal totalmente apto.")}
                    </div>
                  ) : (
                    dashboard.injuries.map((inj) => (
                      <div
                        key={inj.playerUid}
                        onClick={() => openPlayerDrawer(inj.playerUid)}
                        className="flex cursor-pointer items-center justify-between gap-2.5 rounded-lg border border-rose-500/25 bg-rose-500/[0.05] px-3 py-2 transition-colors hover:border-rose-500/45 hover:bg-rose-500/[0.09]"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <SmallAvatar uniqueId={inj.uniqueId} name={inj.name} />
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              <span className="truncate text-xs font-semibold text-foreground">
                                {inj.name}
                              </span>
                              <Badge
                                variant="secondary"
                                className="h-4 bg-[var(--bg-surface)] px-1 text-[10px]"
                              >
                                {inj.position}
                              </Badge>
                            </div>
                            <div className="truncate text-[11px] text-rose-300/90">
                              {inj.injury}
                            </div>
                          </div>
                        </div>
                        <Badge
                          variant="outline"
                          className="shrink-0 border-rose-500/35 text-[10px] tabular-nums text-rose-300"
                        >
                          {inj.returnEstimate}
                        </Badge>
                      </div>
                    ))
                  )}
                </div>
              </CardContent>
            </Card>
          </div>
        </div>
      )}

      {/* Synced Player Profile Sheet for direct clicks from Home alerts & injuries */}
      <PlayerProfileSheet
        uid={activePlayerUid}
        open={activePlayerUid != null}
        onOpenChange={(open) => {
          if (!open) closeAllDrawers();
        }}
        onSavedEdit={() => setReloadNonce((n) => n + 1)}
      />
    </div>
  );
}
