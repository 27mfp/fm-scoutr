import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowLeftRight,
  ArrowRight,
  GitCompareArrows,
  Loader2,
  RefreshCw,
  Search,
  TrendingDown,
  TrendingUp,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ipc, type CompareChangeDto, type CompareSnapshotsDto } from "@/lib/ipc";
import { formatGameDate } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage, useT } from "@/stores/appStore";

type KindFilter = "all" | "player" | "club" | "staff";

export default function CompareView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const saves = useAppStore((s) => s.saves);
  const preferences = useAppStore((s) => s.preferences);
  const setView = useAppStore((s) => s.setView);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const openStaffDrawer = useAppStore((s) => s.openStaffDrawer);

  // Deduplicated imported snapshots sorted oldest -> newest
  const snapshotOptions = React.useMemo(() => {
    const byId = new Map<
      number,
      { snapshotId: number; label: string; gameDate: string; clubName: string; fileName: string }
    >();
    for (const s of saves) {
      if (s.snapshotId == null) continue;
      if (!byId.has(s.snapshotId)) {
        byId.set(s.snapshotId, {
          snapshotId: s.snapshotId,
          label: `#${s.snapshotId} · ${s.clubName} (${formatGameDate(s.gameDate, preferences.dateStyle)})`,
          gameDate: s.gameDate,
          clubName: s.clubName,
          fileName: s.fileName,
        });
      }
    }
    return Array.from(byId.values()).sort((a, b) => a.snapshotId - b.snapshotId);
  }, [saves, preferences.dateStyle]);

  const [leftId, setLeftId] = React.useState<number | null>(null);
  const [rightId, setRightId] = React.useState<number | null>(null);
  const [kindFilter, setKindFilter] = React.useState<KindFilter>("all");
  const [textFilter, setTextFilter] = React.useState("");
  const [data, setData] = React.useState<CompareSnapshotsDto | null>(null);
  const [loading, setLoading] = React.useState(false);

  const parentRef = React.useRef<HTMLDivElement>(null);

  // Initialize default pair (older -> newer)
  React.useEffect(() => {
    if (snapshotOptions.length === 0) return;
    setLeftId((prev) => {
      if (prev != null && snapshotOptions.some((o) => o.snapshotId === prev)) return prev;
      return snapshotOptions.length >= 2
        ? snapshotOptions[snapshotOptions.length - 2].snapshotId
        : snapshotOptions[0].snapshotId;
    });
    setRightId((prev) => {
      if (prev != null && snapshotOptions.some((o) => o.snapshotId === prev)) return prev;
      return snapshotOptions[snapshotOptions.length - 1].snapshotId;
    });
  }, [snapshotOptions]);

  const runCompare = React.useCallback(async () => {
    if (leftId == null || rightId == null) {
      setData(null);
      return;
    }
    setLoading(true);
    try {
      const res = await ipc.compareSnapshots(
        leftId,
        rightId,
        kindFilter === "all" ? undefined : kindFilter
      );
      setData(res);
    } catch (err) {
      toast.error(`${L("Failed to compare snapshots", "Erro ao comparar snapshots")}: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, [leftId, rightId, kindFilter]);

  React.useEffect(() => {
    void runCompare();
  }, [runCompare]);

  const allChanges = data?.changes ?? [];

  const countsByKind = React.useMemo(() => {
    const counts = { all: allChanges.length, player: 0, club: 0, staff: 0 };
    for (const c of allChanges) {
      if (c.entityKind === "player") counts.player++;
      else if (c.entityKind === "club") counts.club++;
      else if (c.entityKind === "staff") counts.staff++;
    }
    return counts;
  }, [allChanges]);

  const filteredChanges = React.useMemo(() => {
    const q = textFilter.trim().toLowerCase();
    return allChanges.filter((c) => {
      if (kindFilter !== "all" && c.entityKind !== kindFilter) return false;
      if (!q) return true;
      return (
        c.name.toLowerCase().includes(q) ||
        c.field.toLowerCase().includes(q) ||
        c.before.toLowerCase().includes(q) ||
        c.after.toLowerCase().includes(q)
      );
    });
  }, [allChanges, kindFilter, textFilter]);

  const { positives, negatives } = React.useMemo(() => {
    let pos = 0;
    let neg = 0;
    for (const c of filteredChanges) {
      if (c.delta != null) {
        if (c.delta > 0) pos++;
        else if (c.delta < 0) neg++;
      }
    }
    return { positives: pos, negatives: neg };
  }, [filteredChanges]);

  const virtualizer = useVirtualizer({
    count: filteredChanges.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 44,
    overscan: 14,
  });

  const handleOpenEntity = (row: CompareChangeDto) => {
    if (row.entityKind === "player") {
      openPlayerDrawer(row.uid);
      setView("players");
    } else if (row.entityKind === "club") {
      openClubDrawer(row.uid);
      setView("clubs");
    } else if (row.entityKind === "staff") {
      openStaffDrawer(row.uid);
      setView("staff");
    }
  };

  const leftOpt = snapshotOptions.find((o) => o.snapshotId === leftId);
  const rightOpt = snapshotOptions.find((o) => o.snapshotId === rightId);

  const entityBadge = (kind: CompareChangeDto["entityKind"]) => {
    switch (kind) {
      case "player":
        return (
          <Badge variant="outline" className="border-emerald-500/35 bg-emerald-500/10 text-[10px] text-emerald-300">
            {L("Player", "Jogador")}
          </Badge>
        );
      case "club":
        return (
          <Badge variant="outline" className="border-sky-500/35 bg-sky-500/10 text-[10px] text-sky-300">
            {L("Club", "Clube")}
          </Badge>
        );
      case "staff":
        return (
          <Badge variant="outline" className="border-violet-500/35 bg-violet-500/10 text-[10px] text-violet-300">
            {L("Staff", "Staff")}
          </Badge>
        );
      default:
        return (
          <Badge variant="outline" className="text-[10px] text-muted-foreground">
            {L("Other", "Outro")}
          </Badge>
        );
    }
  };

  if (snapshotOptions.length === 0) {
    return (
      <div className="mx-auto flex h-full max-w-4xl flex-col items-center justify-center gap-3 p-8 text-center">
        <GitCompareArrows className="size-10 text-muted-foreground/50" />
        <h2 className="text-base font-semibold text-foreground">
          {L("No Snapshots Available to Compare", "Sem Snapshots para Comparar")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Import at least two snapshots of your career to track player progression, attribute gains, and club financial changes.",
            "Importa pelo menos dois snapshots da tua carreira para acompanhar evolução de jogadores, ganhos de atributos e alterações financeiras."
          )}
        </p>
        <Button size="sm" onClick={() => setView("saves")}>
          {L("Open Saves Manager", "Abrir Gestor de Gravações")}
        </Button>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-4">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-foreground">
            {t("view.compare")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Diff two imported snapshots to inspect player development, financial shifts, and staff changes.",
              "Compara dois snapshots importados para analisar evolução de jogadores, finanças e equipa técnica."
            )}
          </p>
        </div>
        <Button size="sm" variant="outline" onClick={() => void runCompare()} disabled={loading}>
          <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          {L("Re-run Diff", "Atualizar Diff")}
        </Button>
      </div>

      {/* Dual Snapshot Selectors */}
      <div className="flex flex-wrap items-end gap-2 rounded-xl border border-border bg-[var(--bg-surface)] p-3">
        <div className="flex min-w-56 flex-1 flex-col gap-1">
          <span className="text-[11px] font-medium text-muted-foreground">
            {L("Older Snapshot (Before)", "Snapshot Anterior (Antes)")}
          </span>
          <Select
            value={leftId != null ? String(leftId) : ""}
            onValueChange={(v) => {
              if (v != null && v !== "") setLeftId(Number(v));
            }}
          >
            <SelectTrigger className="w-full text-xs">
              <SelectValue>
                {leftOpt ? leftOpt.label : L("Select older snapshot", "Selecionar anterior")}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              {snapshotOptions.map((opt) => (
                <SelectItem key={opt.snapshotId} value={String(opt.snapshotId)}>
                  {opt.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <Button
          size="icon"
          variant="outline"
          title={L("Swap snapshots", "Trocar snapshots")}
          onClick={() => {
            setLeftId(rightId);
            setRightId(leftId);
          }}
        >
          <ArrowLeftRight className="size-3.5" />
        </Button>

        <div className="flex min-w-56 flex-1 flex-col gap-1">
          <span className="text-[11px] font-medium text-muted-foreground">
            {L("Newer Snapshot (After)", "Snapshot Mais Recente (Depois)")}
          </span>
          <Select
            value={rightId != null ? String(rightId) : ""}
            onValueChange={(v) => {
              if (v != null && v !== "") setRightId(Number(v));
            }}
          >
            <SelectTrigger className="w-full text-xs">
              <SelectValue>
                {rightOpt ? rightOpt.label : L("Select newer snapshot", "Selecionar recente")}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              {snapshotOptions.map((opt) => (
                <SelectItem key={opt.snapshotId} value={String(opt.snapshotId)}>
                  {opt.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>

      {/* Summary KPI Strip */}
      <div className="grid grid-cols-2 gap-2.5 lg:grid-cols-4">
        <Card size="sm" className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between py-2.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Total Changes", "Total de Alterações")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-foreground">
                {(data?.totalChanges ?? filteredChanges.length).toLocaleString()}
              </div>
            </div>
            <GitCompareArrows className="size-4 text-emerald-400" />
          </CardContent>
        </Card>

        <Card size="sm" className="bg-[var(--bg-surface)]">
          <CardContent className="flex flex-col justify-center py-2.5">
            <div className="text-[11px] text-muted-foreground">
              {L("Snapshot Span", "Intervalo de Datas")}
            </div>
            <div className="flex items-center gap-1.5 text-xs font-medium tabular-nums text-foreground">
              <span>{formatGameDate(data?.leftDate ?? leftOpt?.gameDate, preferences.dateStyle)}</span>
              <ArrowRight className="size-3 text-muted-foreground" />
              <span>{formatGameDate(data?.rightDate ?? rightOpt?.gameDate, preferences.dateStyle)}</span>
            </div>
          </CardContent>
        </Card>

        <Card size="sm" className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between py-2.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Positive Deltas", "Variações Positivas")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-emerald-400">
                +{positives.toLocaleString()}
              </div>
            </div>
            <TrendingUp className="size-4 text-emerald-400" />
          </CardContent>
        </Card>

        <Card size="sm" className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between py-2.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Negative Deltas", "Variações Negativas")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-rose-400">
                -{negatives.toLocaleString()}
              </div>
            </div>
            <TrendingDown className="size-4 text-rose-400" />
          </CardContent>
        </Card>
      </div>

      {/* Filter Pills + Text Search */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-[var(--bg-surface)] p-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ["all", L("All", "Todos"), countsByKind.all],
              ["player", L("Players", "Jogadores"), countsByKind.player],
              ["club", L("Clubs", "Clubes"), countsByKind.club],
              ["staff", L("Staff", "Equipa Técnica"), countsByKind.staff],
            ] as [KindFilter, string, number][]
          ).map(([id, label, count]) => (
            <Button
              key={id}
              size="xs"
              variant={kindFilter === id ? "default" : "outline"}
              onClick={() => setKindFilter(id)}
              className="tabular-nums"
            >
              <span>{label}</span>
              <span className="ml-1 opacity-75">({count})</span>
            </Button>
          ))}
        </div>
        <div className="relative w-64">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={textFilter}
            onChange={(e) => setTextFilter(e.target.value)}
            placeholder={L("Filter name, field, value...", "Filtrar nome, campo, valor...")}
            className="h-7 pl-8 text-xs"
          />
          {textFilter && (
            <button
              type="button"
              onClick={() => setTextFilter("")}
              className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
            >
              <X className="size-3" />
            </button>
          )}
        </div>
      </div>

      {/* Virtualized Diff Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
        <div className="grid shrink-0 grid-cols-[90px_minmax(180px,1.8fr)_minmax(130px,1.1fr)_minmax(200px,1.8fr)_100px] items-center gap-2 border-b border-border bg-[var(--bg-elevated)] px-3 py-2 text-[11px] font-medium text-muted-foreground select-none">
          <div>{L("Entity", "Entidade")}</div>
          <div>{L("Name", "Nome")}</div>
          <div>{L("Field", "Campo")}</div>
          <div>{L("Before → After", "Antes → Depois")}</div>
          <div className="text-right">{L("Delta", "Delta")}</div>
        </div>

        <div ref={parentRef} className="min-h-0 flex-1 overflow-y-auto">
          {loading ? (
            <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-400" />
              <span>{L("Computing snapshot diff...", "A calcular diferenças entre snapshots...")}</span>
            </div>
          ) : filteredChanges.length === 0 ? (
            <div className="flex h-48 flex-col items-center justify-center gap-1 text-xs text-muted-foreground">
              <GitCompareArrows className="size-6 opacity-40" />
              <span>
                {leftId === rightId
                  ? L("Select two different snapshots to see changes.", "Seleciona dois snapshots diferentes para ver alterações.")
                  : L("No differences match your current filter.", "Nenhuma diferença corresponde ao filtro atual.")}
              </span>
            </div>
          ) : (
            <div
              style={{
                height: `${virtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {virtualizer.getVirtualItems().map((vRow) => {
                const row = filteredChanges[vRow.index];
                const d = row.delta;
                return (
                  <div
                    key={`${row.entityKind}-${row.uid}-${row.field}-${vRow.index}`}
                    onClick={() => handleOpenEntity(row)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className="grid cursor-pointer grid-cols-[90px_minmax(180px,1.8fr)_minmax(130px,1.1fr)_minmax(200px,1.8fr)_100px] items-center gap-2 border-b border-border/60 px-3 text-xs transition-colors hover:bg-muted/50"
                  >
                    <div>{entityBadge(row.entityKind)}</div>
                    <div className="truncate font-medium text-foreground">{row.name}</div>
                    <div className="truncate font-mono text-[11px] text-muted-foreground">
                      {row.field}
                    </div>
                    <div className="flex min-w-0 items-center gap-1.5 tabular-nums">
                      <span className="truncate text-muted-foreground">{row.before}</span>
                      <ArrowRight className="size-3 shrink-0 text-muted-foreground/60" />
                      <span className="truncate font-medium text-foreground">{row.after}</span>
                    </div>
                    <div className="flex justify-end">
                      {d != null ? (
                        <span
                          className={cn(
                            "inline-flex items-center rounded-full border px-2 py-0.5 text-[11px] font-semibold tabular-nums",
                            d > 0
                              ? "border-emerald-500/35 bg-emerald-500/12 text-emerald-300"
                              : d < 0
                                ? "border-rose-500/35 bg-rose-500/12 text-rose-300"
                                : "border-border bg-muted/40 text-muted-foreground"
                          )}
                        >
                          {d > 0 ? `+${d}` : String(d)}
                        </span>
                      ) : (
                        <span className="text-muted-foreground">—</span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
