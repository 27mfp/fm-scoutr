import * as React from "react";
import { toast } from "sonner";
import {
  FileWarning,
  HeartPulse,
  Layers,
  ListChecks,
  RefreshCw,
  Shield,
  Users,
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
import { abilityColorClass, initialsFor } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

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
    <div className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/10 text-xs font-bold text-emerald-400">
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
  const activePlayerUid = useAppStore((s) => s.activePlayerUid);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const openManageProposal = useAppStore((s) => s.openManageProposal);
  const setView = useAppStore((s) => s.setView);
  const startImport = useAppStore((s) => s.startImport);

  const [tab, setTab] = React.useState("pitch");
  const [squad, setSquad] = React.useState<SquadDto | null>(null);
  const [formation, setFormation] = React.useState<string>(SUPPORTED_FORMATIONS[0]);
  const [bestXi, setBestXi] = React.useState<SquadBestXiDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [bestXiLoading, setBestXiLoading] = React.useState(false);
  const [reloadNonce, setReloadNonce] = React.useState(0);

  // Load Squad
  React.useEffect(() => {
    if (activeSnapshotId == null) {
      setSquad(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    ipc
      .squadRead(activeSnapshotId, activeSave?.clubUid ?? null)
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
  }, [activeSnapshotId, activeSave?.clubUid, reloadNonce]);

  // Load Best XI whenever snapshot / club / formation changes
  React.useEffect(() => {
    if (activeSnapshotId == null || !squad) return;
    let cancelled = false;
    setBestXiLoading(true);
    ipc
      .squadBestXi(activeSnapshotId, formation, squad.clubUid)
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
  }, [activeSnapshotId, squad, formation]);

  const kpis = React.useMemo(() => {
    const list = squad?.players ?? [];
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
    return { count, avgAge, avgCa, injured, expiring };
  }, [squad?.players, activeSave?.gameDate]);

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

  if (!activeSave || activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-xl flex-col items-center justify-center gap-4 p-8 text-center">
        <div className="flex size-12 items-center justify-center rounded-2xl border border-border bg-[var(--bg-surface)] text-emerald-400">
          <Users className="size-6" />
        </div>
        <div>
          <h2 className="text-base font-semibold text-foreground">{t("saves.noCareer")}</h2>
          <p className="mt-1 text-xs text-muted-foreground">
            {tr(
              "Import a save snapshot to view your 2D tactical pitch, depth chart, and squad editor.",
              "Importa um snapshot para ver o campo tático 2D, profundidade do plantel e editor em massa."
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
      {/* Club Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <SquadCrest
            uniqueId={squad?.clubUniqueId ?? activeSave.clubUniqueId}
            name={squad?.clubName ?? activeSave.clubName}
          />
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-lg font-semibold tracking-tight text-foreground">
                {squad?.clubName ?? activeSave.clubName}
              </h1>
              <Badge
                variant="outline"
                className="border-emerald-500/35 bg-emerald-500/10 font-mono text-[11px] text-emerald-300"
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

        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={loading}
          onClick={() => setReloadNonce((n) => n + 1)}
          className="gap-1.5 text-xs"
        >
          <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          {tr("Reload", "Recarregar")}
        </Button>
      </div>

      {/* Compact KPI Strip */}
      {loading && !squad ? (
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
          {Array.from({ length: 5 }).map((_, i) => (
            <Skeleton key={i} className="h-16 rounded-xl" />
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3 tabular-nums sm:grid-cols-5">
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
              {kpis.avgAge.toFixed(1)}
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
              <HeartPulse className="size-3 text-rose-400" />
              {tr("Injured", "Lesionados")}
            </div>
            <div
              className={cn(
                "mt-0.5 text-lg font-semibold",
                kpis.injured > 0 ? "text-rose-400" : "text-emerald-400"
              )}
            >
              {kpis.injured}
            </div>
          </div>
          <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
            <div className="flex items-center gap-1 text-[11px] text-muted-foreground">
              <FileWarning className="size-3 text-amber-400" />
              {tr("Expiring ≤6m", "A Expirar ≤6m")}
            </div>
            <div
              className={cn(
                "mt-0.5 text-lg font-semibold",
                kpis.expiring > 0 ? "text-amber-300" : "text-foreground"
              )}
            >
              {kpis.expiring}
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
              squadPlayers={squad?.players ?? []}
              loading={bestXiLoading}
              onPlayerClick={openPlayerDrawer}
              onAskOpenCode={() => void handleAskTacticalAdvice()}
              onApplyLive={() =>
                openManageProposal("game_tactics_set", {
                  formation,
                  club: squad?.clubName,
                })
              }
            />
          </TabsContent>

          <TabsContent value="depth" className="mt-3">
            <DepthChart
              players={squad?.players ?? []}
              onPlayerClick={openPlayerDrawer}
            />
          </TabsContent>

          <TabsContent value="list" className="mt-3">
            <BulkEditorPanel
              players={squad?.players ?? []}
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
