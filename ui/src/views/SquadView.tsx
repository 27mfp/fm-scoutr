import * as React from "react";
import { toast } from "sonner";
import {
  ArrowLeft,
  FileWarning,
  HeartPulse,
  Layers,
  ListChecks,
  RefreshCw,
  Shield,
  Users,
  Wallet,
} from "lucide-react";
import { PlayerProfileSheet } from "@/components/players/PlayerProfileSheet";
import { BulkEditorPanel } from "@/components/squad/BulkEditorPanel";
import { DepthChart } from "@/components/squad/DepthChart";
import {
  SUPPORTED_FORMATIONS,
  TacticalPitch2D,
} from "@/components/squad/TacticalPitch2D";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  clubBadgeUrl,
  ipc,
  type SquadBestXiDto,
  type SquadDto,
} from "@/lib/ipc";
import { abilityColorClass, formatWage, initialsFor } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type SquadUnitFilter = "senior" | "all" | "reserve" | "youth";

function normalizeFormation(raw: string | null | undefined): string {
  if (!raw) return SUPPORTED_FORMATIONS[0];
  const exact = SUPPORTED_FORMATIONS.find(
    (f) => f.toLowerCase() === raw.trim().toLowerCase()
  );
  if (exact) return exact;
  const prefix = SUPPORTED_FORMATIONS.find((f) =>
    raw.trim().toLowerCase().startsWith(f.toLowerCase())
  );
  return prefix ?? SUPPORTED_FORMATIONS[0];
}

function isExpiringWithinSixMonths(contractEnd: string | null, refDate: string | null): boolean {
  if (!contractEnd) return false;
  const endMs = Date.parse(contractEnd);
  if (Number.isNaN(endMs)) return false;
  const refMs = refDate ? Date.parse(refDate) : Date.now();
  const baseMs = Number.isNaN(refMs) ? Date.now() : refMs;
  return (endMs - baseMs) / (1000 * 60 * 60 * 24) <= 185;
}

function SquadCrest({ uniqueId, name }: { uniqueId: number | null; name: string }) {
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
        className="size-10 shrink-0 rounded-xl border border-border/80 bg-[var(--bg-elevated)] object-contain p-1"
      />
    );
  }
  return (
    <div className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/10 text-xs font-bold text-emerald-700 dark:text-emerald-400">
      {initialsFor(name)}
    </div>
  );
}

export default function SquadView() {
  const t = useT();
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const activeSquadClubUid = useAppStore((s) => s.activeSquadClubUid);
  const openClubSquad = useAppStore((s) => s.openClubSquad);
  const preferences = useAppStore((s) => s.preferences);
  const activePlayerUid = useAppStore((s) => s.activePlayerUid);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const openManageProposal = useAppStore((s) => s.openManageProposal);
  const setView = useAppStore((s) => s.setView);
  const startImport = useAppStore((s) => s.startImport);

  const [tab, setTab] = React.useState("pitch");
  const [unit, setUnit] = React.useState<SquadUnitFilter>("senior");
  const [squad, setSquad] = React.useState<SquadDto | null>(null);
  const [formation, setFormation] = React.useState<string>(SUPPORTED_FORMATIONS[0]);
  const [bestXi, setBestXi] = React.useState<SquadBestXiDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [bestXiLoading, setBestXiLoading] = React.useState(false);
  const [reloadNonce, setReloadNonce] = React.useState(0);

  const targetClubUid = activeSquadClubUid ?? activeSave?.clubUid ?? null;
  const isViewingExternalClub = activeSquadClubUid != null;

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  // Load Squad (works whenever activeSavePath is set, even if activeSnapshotId == null)
  React.useEffect(() => {
    if (!activeSavePath && activeSnapshotId == null) {
      setSquad(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    ipc
      .squadRead(activeSnapshotId ?? 0, targetClubUid)
      .then((dto) => {
        if (cancelled) return;
        setSquad(dto);
        setFormation(normalizeFormation(dto.formation));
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
  }, [activeSavePath, activeSnapshotId, targetClubUid, reloadNonce]);

  // Load Best XI whenever snapshot / club / formation / unit changes
  React.useEffect(() => {
    if ((!activeSavePath && activeSnapshotId == null) || !squad) return;
    let cancelled = false;
    setBestXiLoading(true);
    ipc
      .squadBestXi(
        activeSnapshotId ?? 0,
        formation,
        activeSquadClubUid ?? squad.clubUid ?? activeSave?.clubUid ?? null,
        unit === "senior"
      )
      .then((dto) => {
        if (!cancelled) setBestXi(dto);
      })
      .catch(() => {
        if (!cancelled) setBestXi(null);
      })
      .finally(() => {
        if (!cancelled) setBestXiLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSavePath, activeSnapshotId, activeSquadClubUid, activeSave?.clubUid, squad, formation, unit]);

  const unitCounts = React.useMemo(() => {
    const all = squad?.players ?? [];
    let senior = 0;
    let reserve = 0;
    let youth = 0;
    for (const p of all) {
      if (p.squadUnit === "senior") senior++;
      else if (p.squadUnit === "reserve") reserve++;
      else if (p.squadUnit === "youth") youth++;
    }
    return { all: all.length, senior, reserve, youth };
  }, [squad?.players]);

  const unitPlayers = React.useMemo(() => {
    const list = squad?.players ?? [];
    if (unit === "all") return list;
    return list.filter((p) => p.squadUnit === unit);
  }, [squad?.players, unit]);

  const kpis = React.useMemo(() => {
    const list = unitPlayers;
    const count = list.length;
    const avgAge = count > 0 ? list.reduce((s, p) => s + p.age, 0) / count : 0;
    const caPlayers = list.filter((p) => p.ca != null);
    const avgCa =
      caPlayers.length > 0
        ? Math.round(caPlayers.reduce((s, p) => s + (p.ca ?? 0), 0) / caPlayers.length)
        : null;
    const injured = list.filter((p) => Boolean(p.injury)).length;
    const expiring = list.filter((p) =>
      isExpiringWithinSixMonths(p.contractEnd, activeSave?.gameDate ?? null)
    ).length;
    const wagePlayers = list.filter((p) => p.wage != null);
    const totalWage =
      wagePlayers.length > 0
        ? wagePlayers.reduce((s, p) => s + (p.wage ?? 0), 0)
        : null;
    return { count, avgAge, avgCa, injured, expiring, totalWage };
  }, [unitPlayers, activeSave?.gameDate]);

  const handleAskTacticalAdvice = async () => {
    if (!squad) return;
    const chat = useChatStore.getState();
    const app = useAppStore.getState();
    chat.setOpen(true);
    const pill = {
      id: `squad-${squad.clubUid}`,
      kind: "club" as const,
      label: `${squad.clubName} (${formation})`,
      removable: true,
    };
    chat.attachContext(pill);
    await chat.ensureSession(activeSave?.careerKey ?? null);
    const prompt =
      lang === "pt"
        ? `Analisa o plantel do ${squad.clubName} na formação ${formation}. Indica o melhor XI inicial com funções/tarefas, onde temos falta de profundidade e que ajustes táticos recomendas.`
        : `Analyze ${squad.clubName}'s squad in a ${formation} formation. Suggest the optimal starting XI with roles/duties, highlight our weakest depth positions, and recommend tactical instructions.`;
    await chat.sendMessage(prompt, {
      savePath: app.activeSavePath,
      snapshotId: app.activeSnapshotId,
      clubName: squad.clubName,
      gameDate: activeSave?.gameDate ?? null,
      activeView: "squad",
      selectedClubUid: squad.clubUid,
      attachedLabels: [pill.label],
    });
  };

  if (!activeSavePath && activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-xl flex-col items-center justify-center gap-4 p-8 text-center">
        <div className="flex size-12 items-center justify-center rounded-2xl border border-border bg-[var(--bg-surface)] text-emerald-600 dark:text-emerald-400">
          <Users className="size-6" />
        </div>
        <div>
          <h2 className="text-base font-semibold text-foreground">{t("saves.noCareer")}</h2>
          <p className="mt-1 text-xs text-muted-foreground">
            {tr(
              "Select a Football Manager save to view your 2D tactical pitch, depth chart, and squad editor.",
              "Seleciona uma gravação do Football Manager para ver o campo tático 2D, profundidade do plantel e editor em massa."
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
    <div className="mx-auto flex max-w-7xl flex-col gap-4 p-4 lg:p-6">
      {/* External Club Banner Pill */}
      {isViewingExternalClub && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-sky-500/35 bg-sky-500/10 px-3.5 py-2 text-xs text-sky-900 dark:text-sky-200">
          <span className="font-medium">
            {tr("Viewing external club", "A ver clube externo")}
            {squad?.clubName ? ` — ${squad.clubName}` : ""}
          </span>
          <Button
            type="button"
            size="xs"
            variant="secondary"
            onClick={() => openClubSquad(null)}
            className="gap-1.5"
          >
            <ArrowLeft className="size-3" />
            {tr("Back to My Club", "Voltar ao Meu Clube")}
          </Button>
        </div>
      )}

      {/* Club Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <SquadCrest
            uniqueId={squad?.clubUniqueId ?? (isViewingExternalClub ? null : activeSave?.clubUniqueId ?? null)}
            name={squad?.clubName ?? activeSave?.clubName ?? "Club"}
          />
          <div>
            <div className="flex flex-wrap items-center gap-2">
              <h1 className="text-lg font-semibold tracking-tight text-foreground">
                {squad?.clubName ?? activeSave?.clubName ?? t("view.squad")}
              </h1>
              <Badge
                variant="outline"
                className="border-emerald-500/35 bg-emerald-500/10 font-mono text-[11px] text-emerald-700 dark:text-emerald-300"
              >
                {formation}
              </Badge>
            </div>
            <p className="text-xs text-muted-foreground">
              {tr(
                "2D tactical Best XI, 10-position depth matrix, and bulk save presets.",
                "Melhor XI tático 2D, matriz de profundidade em 10 posições e edição em massa."
              )}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {/* Squad Unit Filter */}
          <div
            role="group"
            aria-label={tr("Squad unit filter", "Filtro de unidade do plantel")}
            className="inline-flex items-center rounded-lg border border-border/80 bg-[var(--bg-surface)] p-0.5 text-xs"
          >
            {(
              [
                { key: "senior", label: tr("First Team", "Equipa Principal"), count: unitCounts.senior },
                { key: "all", label: tr("All Squads", "Todos"), count: unitCounts.all },
                { key: "reserve", label: tr("Reserves", "Reservas"), count: unitCounts.reserve },
                { key: "youth", label: tr("Youth", "Formação"), count: unitCounts.youth },
              ] as const
            ).map((opt) => (
              <button
                key={opt.key}
                type="button"
                onClick={() => setUnit(opt.key)}
                className={cn(
                  "inline-flex h-7 items-center gap-1 rounded-md px-2.5 text-xs font-medium transition-colors",
                  unit === opt.key
                    ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                    : "text-muted-foreground hover:text-foreground"
                )}
              >
                <span>{opt.label}</span>
                <span className="text-[10px] tabular-nums opacity-75">{opt.count}</span>
              </button>
            ))}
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

      {/* Compact KPI Strip */}
      {loading && !squad ? (
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
          {Array.from({ length: 6 }).map((_, i) => (
            <Skeleton key={i} className="h-16 rounded-xl" />
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3 tabular-nums sm:grid-cols-3 lg:grid-cols-6">
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="text-[11px] text-muted-foreground">
              {tr("Squad Size", "Plantel")}
            </div>
            <div className="mt-0.5 text-lg font-semibold text-foreground">{kpis.count}</div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="text-[11px] text-muted-foreground">
              {tr("Avg Age", "Idade Média")}
            </div>
            <div className="mt-0.5 text-lg font-semibold text-foreground">
              {kpis.count > 0 ? kpis.avgAge.toFixed(1) : "—"}
            </div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="text-[11px] text-muted-foreground">
              {tr("Avg CA", "CA Médio")}
            </div>
            <div
              className={cn(
                "mt-0.5 text-lg font-semibold",
                abilityColorClass(kpis.avgCa)
              )}
            >
              {kpis.avgCa ?? "—"}
            </div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="flex items-center gap-1 text-[11px] text-muted-foreground">
              <HeartPulse className="size-3 text-rose-500 dark:text-rose-400" />
              {tr("Injured", "Lesionados")}
            </div>
            <div
              className={cn(
                "mt-0.5 text-lg font-semibold",
                kpis.injured > 0
                  ? "text-rose-600 dark:text-rose-400"
                  : "text-emerald-600 dark:text-emerald-400"
              )}
            >
              {kpis.injured}
            </div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="flex items-center gap-1 text-[11px] text-muted-foreground">
              <FileWarning className="size-3 text-amber-500 dark:text-amber-400" />
              {tr("Expiring ≤6m", "A Expirar ≤6m")}
            </div>
            <div
              className={cn(
                "mt-0.5 text-lg font-semibold",
                kpis.expiring > 0 ? "text-amber-700 dark:text-amber-300" : "text-foreground"
              )}
            >
              {kpis.expiring}
            </div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="flex items-center gap-1 text-[11px] text-muted-foreground">
              <Wallet className="size-3 text-emerald-600 dark:text-emerald-400" />
              {tr("Wage Bill", "Folha Salarial")}
            </div>
            <div className="mt-0.5 truncate text-lg font-semibold text-foreground">
              {formatWage(kpis.totalWage, preferences.wagePeriod, moneyOpts)}
            </div>
          </div>
        </div>
      )}

      {/* 3 Clean Tabs */}
      {loading && !squad ? (
        <Skeleton className="h-[560px] w-full rounded-xl" />
      ) : (
        <Tabs value={tab} onValueChange={(v) => setTab(String(v))} className="w-full">
          <TabsList className="bg-[var(--bg-surface)]">
            <TabsTrigger value="pitch" className="gap-1.5 px-3 text-xs">
              <Shield className="size-3.5" />
              {tr("Best XI & 2D Pitch", "Melhor XI & Campo 2D")}
            </TabsTrigger>
            <TabsTrigger value="depth" className="gap-1.5 px-3 text-xs">
              <Layers className="size-3.5" />
              {tr("Position Depth Chart", "Profundidade por Posição")}
            </TabsTrigger>
            <TabsTrigger value="list" className="gap-1.5 px-3 text-xs">
              <ListChecks className="size-3.5" />
              {tr("Squad List & Bulk Editor", "Lista & Editor em Massa")}
            </TabsTrigger>
          </TabsList>

          <TabsContent value="pitch" className="mt-3">
            <TacticalPitch2D
              formation={formation}
              onFormationChange={setFormation}
              bestXi={bestXi}
              squadPlayers={unitPlayers}
              loading={bestXiLoading}
              onPlayerClick={openPlayerDrawer}
              onAskOpenCode={() => void handleAskTacticalAdvice()}
              onApplyLive={() =>
                openManageProposal("game_team_sheet_set", {
                  formation,
                  club: squad?.clubName,
                })
              }
            />
          </TabsContent>

          <TabsContent value="depth" className="mt-3">
            <DepthChart
              players={unitPlayers}
              onPlayerClick={openPlayerDrawer}
            />
          </TabsContent>

          <TabsContent value="list" className="mt-3">
            <BulkEditorPanel
              players={unitPlayers}
              savePath={activeSavePath}
              onPlayerClick={openPlayerDrawer}
              onApplied={() => setReloadNonce((n) => n + 1)}
            />
          </TabsContent>
        </Tabs>
      )}

      {/* Synced Player Profile Sheet */}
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
