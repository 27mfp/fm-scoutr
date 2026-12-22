import * as React from "react";
import {
  ArrowLeftRight,
  ArrowRight,
  ChevronRight,
  Copy,
  Database,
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
import {
  ipc,
  type CompareRowDiffDto,
  type CompareSnapshotsDto,
  type CompareTableSummaryDto,
} from "@/lib/ipc";
import { formatGameDate } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage, useT } from "@/stores/appStore";

export default function CompareView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const saves = useAppStore((s) => s.saves);
  const snapshots = useAppStore((s) => s.snapshots);
  const preferences = useAppStore((s) => s.preferences);
  const setView = useAppStore((s) => s.setView);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const openStaffDrawer = useAppStore((s) => s.openStaffDrawer);

  // Use ALL catalog snapshots (supporting multiple snapshots of the same save!)
  const snapshotOptions = React.useMemo(() => {
    const byId = new Map<
      number,
      { snapshotId: number; label: string; gameDate: string; saveName: string }
    >();
    for (const snap of snapshots) {
      const dateStr = snap.gameDate
        ? formatGameDate(snap.gameDate, preferences.dateStyle)
        : snap.importedAt.slice(0, 10);
      byId.set(snap.id, {
        snapshotId: snap.id,
        label: `#${snap.id} · ${snap.saveName} (${dateStr})`,
        gameDate: snap.gameDate ?? snap.importedAt,
        saveName: snap.saveName,
      });
    }
    // Fallback to saves if snapshots list is empty (e.g. mock mode)
    if (byId.size === 0) {
      for (const s of saves) {
        if (s.snapshotId == null || byId.has(s.snapshotId)) continue;
        byId.set(s.snapshotId, {
          snapshotId: s.snapshotId,
          label: `#${s.snapshotId} · ${s.clubName} (${formatGameDate(s.gameDate, preferences.dateStyle)})`,
          gameDate: s.gameDate,
          saveName: s.clubName,
        });
      }
    }
    return Array.from(byId.values()).sort((a, b) => a.snapshotId - b.snapshotId);
  }, [snapshots, saves, preferences.dateStyle]);

  const [leftId, setLeftId] = React.useState<number | null>(null);
  const [rightId, setRightId] = React.useState<number | null>(null);
  const [textFilter, setTextFilter] = React.useState("");
  const [data, setData] = React.useState<CompareSnapshotsDto | null>(null);
  const [loading, setLoading] = React.useState(false);

  const [selectedTable, setSelectedTable] = React.useState<string | null>(null);
  const [rowDiffs, setRowDiffs] = React.useState<CompareRowDiffDto[]>([]);
  const [rowsLoading, setRowsLoading] = React.useState(false);
  const [expandedKeys, setExpandedKeys] = React.useState<Set<string>>(() => new Set());

  // Initialize default pair (two most recent distinct snapshots)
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
      const res = await ipc.compareSnapshots(leftId, rightId);
      setData(res);
      const changedTables = (res.tables ?? []).filter(
        (tbl) =>
          tbl.comparable &&
          tbl.key.length > 0 &&
          (tbl.added > 0 || tbl.removed > 0 || tbl.keysChanged > 0)
      );
      setSelectedTable((prev) => {
        if (prev && changedTables.some((t) => t.table === prev)) return prev;
        return changedTables[0]?.table ?? null;
      });
    } catch (err) {
      toast.error(
        `${L("Failed to compare snapshots", "Erro ao comparar snapshots")}: ${String(err)}`
      );
    } finally {
      setLoading(false);
    }
  }, [leftId, rightId]);

  React.useEffect(() => {
    void runCompare();
  }, [runCompare]);

  // Load real per-entity field diffs via Catalog::compare_rows when a table is selected
  React.useEffect(() => {
    if (leftId == null || rightId == null || !selectedTable || leftId === rightId) {
      setRowDiffs([]);
      return;
    }
    let cancelled = false;
    setRowsLoading(true);
    ipc
      .compareTableRows(leftId, rightId, selectedTable, 150)
      .then((rows) => {
        if (!cancelled) setRowDiffs(rows);
      })
      .catch((err) => {
        if (!cancelled) {
          setRowDiffs([]);
          toast.error(
            `${L("Could not load row diffs", "Não foi possível carregar diferenças de linhas")}: ${String(err)}`
          );
        }
      })
      .finally(() => {
        if (!cancelled) setRowsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [leftId, rightId, selectedTable]);

  const tables: CompareTableSummaryDto[] = React.useMemo(() => {
    const raw = data?.tables ?? [];
    return [...raw].sort((a, b) => {
      const da = a.added + a.removed + a.keysChanged;
      const db = b.added + b.removed + b.keysChanged;
      if (db !== da) return db - da;
      return a.label.localeCompare(b.label);
    });
  }, [data]);

  const filteredRowDiffs = React.useMemo(() => {
    const q = textFilter.trim().toLowerCase();
    if (!q) return rowDiffs;
    return rowDiffs.filter((r) => {
      if (r.name?.toLowerCase().includes(q)) return true;
      if (r.key.some((k) => k.toLowerCase().includes(q))) return true;
      return r.fields.some(
        (f) =>
          f.path.toLowerCase().includes(q) ||
          f.old.toLowerCase().includes(q) ||
          f.new.toLowerCase().includes(q)
      );
    });
  }, [rowDiffs, textFilter]);

  const { totalAdded, totalRemoved, totalChanged } = React.useMemo(() => {
    let added = 0;
    let removed = 0;
    let changed = 0;
    for (const tbl of tables) {
      added += tbl.keysAdded || tbl.added;
      removed += tbl.keysRemoved || tbl.removed;
      changed += tbl.keysChanged;
    }
    return { totalAdded: added, totalRemoved: removed, totalChanged: changed };
  }, [tables]);

  const handleOpenEntity = (row: CompareRowDiffDto) => {
    const uid = Number.parseInt(row.key[0] ?? "", 10);
    if (!Number.isFinite(uid) || uid <= 0) return;
    if (selectedTable === "players") {
      setView("players");
      openPlayerDrawer(uid);
    } else if (selectedTable === "clubs") {
      setView("clubs");
      openClubDrawer(uid);
    } else if (selectedTable === "staff") {
      setView("staff");
      openStaffDrawer(uid);
    }
  };

  const copyValue = (text: string) => {
    void navigator.clipboard.writeText(text).then(
      () => toast.success(L("Copied to clipboard", "Copiado para a área de transferência")),
      () => {}
    );
  };

  const toggleExpand = (id: string) => {
    setExpandedKeys((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  if (snapshotOptions.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center">
        <div className="flex size-12 items-center justify-center rounded-xl border border-border bg-[var(--bg-surface)]">
          <GitCompareArrows className="size-6 text-emerald-500 dark:text-emerald-400" />
        </div>
        <h2 className="text-base font-semibold text-foreground">
          {L("No imported snapshots to compare", "Sem snapshots importados para comparar")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Import at least two snapshots (even from the same save across in-game dates) to inspect player development, transfers, and financial shifts.",
            "Importa pelo menos dois snapshots (mesmo do mesmo save em datas diferentes) para analisar evolução de jogadores, transferências e alterações financeiras."
          )}
        </p>
        <Button size="sm" onClick={() => setView("saves")}>
          {t("saves.import")}
        </Button>
      </div>
    );
  }

  return (
    <div className="mx-auto flex h-full max-w-7xl flex-col gap-4 p-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-foreground">
            {t("view.compare")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Diff any two imported catalog snapshots down to individual player, club, contract, and finance field changes.",
              "Compara quaisquer dois snapshots importados no catálogo até ao detalhe de alterações por campo em jogadores, clubes, contratos e finanças."
            )}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void runCompare()}
          disabled={loading || leftId == null || rightId == null}
        >
          <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          {L("Re-run Diff", "Reexecutar Diff")}
        </Button>
      </div>

      {/* Snapshot Pickers */}
      <div className="grid grid-cols-1 items-end gap-3 rounded-xl border border-border bg-[var(--bg-surface)] p-3.5 md:grid-cols-[1fr_auto_1fr]">
        <div className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-muted-foreground">
            {L("Older Snapshot (Before)", "Snapshot Anterior (Antes)")}
          </span>
          <Select
            value={leftId != null ? String(leftId) : ""}
            onValueChange={(v) => setLeftId(Number(v))}
          >
            <SelectTrigger className="w-full bg-[var(--bg-canvas)] text-xs">
              <SelectValue placeholder={L("Select snapshot", "Selecionar snapshot")}>
                {snapshotOptions.find((o) => o.snapshotId === leftId)?.label ??
                  L("Select snapshot", "Selecionar snapshot")}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              {snapshotOptions.map((opt) => (
                <SelectItem key={opt.snapshotId} value={String(opt.snapshotId)} className="text-xs">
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
          aria-label={L("Swap snapshots", "Trocar snapshots")}
          onClick={() => {
            setLeftId(rightId);
            setRightId(leftId);
          }}
        >
          <ArrowLeftRight className="size-3.5" />
        </Button>

        <div className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-muted-foreground">
            {L("Newer Snapshot (After)", "Snapshot Mais Recente (Depois)")}
          </span>
          <Select
            value={rightId != null ? String(rightId) : ""}
            onValueChange={(v) => setRightId(Number(v))}
          >
            <SelectTrigger className="w-full bg-[var(--bg-canvas)] text-xs">
              <SelectValue placeholder={L("Select snapshot", "Selecionar snapshot")}>
                {snapshotOptions.find((o) => o.snapshotId === rightId)?.label ??
                  L("Select snapshot", "Selecionar snapshot")}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              {snapshotOptions.map((opt) => (
                <SelectItem key={opt.snapshotId} value={String(opt.snapshotId)} className="text-xs">
                  {opt.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>

      {/* KPI Strip */}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <Card className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between p-3.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Changed Entities", "Entidades Alteradas")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-foreground">
                {totalChanged.toLocaleString()}
              </div>
            </div>
            <GitCompareArrows className="size-4 text-sky-600 dark:text-sky-400" />
          </CardContent>
        </Card>
        <Card className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between p-3.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Snapshot Span", "Intervalo")}
              </div>
              <div className="flex items-center gap-1 text-xs font-medium tabular-nums text-foreground">
                <span>{formatGameDate(data?.leftDate, preferences.dateStyle)}</span>
                <ArrowRight className="size-3 text-muted-foreground" />
                <span>{formatGameDate(data?.rightDate, preferences.dateStyle)}</span>
              </div>
            </div>
          </CardContent>
        </Card>
        <Card className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between p-3.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Added Rows", "Linhas Adicionadas")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-emerald-700 dark:text-emerald-400">
                +{totalAdded.toLocaleString()}
              </div>
            </div>
            <TrendingUp className="size-4 text-emerald-600 dark:text-emerald-400" />
          </CardContent>
        </Card>
        <Card className="bg-[var(--bg-surface)]">
          <CardContent className="flex items-center justify-between p-3.5">
            <div>
              <div className="text-[11px] text-muted-foreground">
                {L("Removed Rows", "Linhas Removidas")}
              </div>
              <div className="text-lg font-semibold tabular-nums text-rose-700 dark:text-rose-400">
                -{totalRemoved.toLocaleString()}
              </div>
            </div>
            <TrendingDown className="size-4 text-rose-600 dark:text-rose-400" />
          </CardContent>
        </Card>
      </div>

      {/* Split Pane: Table Summaries (left) + Row/Field Diffs (right) */}
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 lg:grid-cols-[290px_1fr]">
        {/* Tables List */}
        <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
          <div className="flex items-center justify-between border-b border-border px-3 py-2 text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
            <span className="flex items-center gap-1.5">
              <Database className="size-3.5" />
              {L("Tables", "Tabelas")} ({tables.length})
            </span>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-1.5 scrollbar-thin">
            {tables.map((tbl) => {
              const delta = tbl.added + tbl.removed + tbl.keysChanged;
              const active = selectedTable === tbl.table;
              const drillable = tbl.comparable && tbl.key.length > 0 && delta > 0;
              return (
                <button
                  key={tbl.table}
                  type="button"
                  disabled={!drillable}
                  onClick={() => setSelectedTable(tbl.table)}
                  className={cn(
                    "flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-xs transition-colors",
                    active
                      ? "bg-emerald-500/15 font-medium text-emerald-700 dark:text-emerald-300"
                      : drillable
                        ? "hover:bg-[var(--bg-elevated)] text-foreground"
                        : "cursor-default text-muted-foreground/60"
                  )}
                >
                  <div className="min-w-0 truncate">
                    <div className="truncate">{tbl.label}</div>
                    <div className="text-[10px] tabular-nums text-muted-foreground">
                      {tbl.oldRows.toLocaleString()} → {tbl.newRows.toLocaleString()}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {delta > 0 ? (
                      <Badge
                        variant="outline"
                        className="border-emerald-500/30 bg-emerald-500/10 text-[10px] tabular-nums text-emerald-700 dark:text-emerald-300"
                      >
                        ~{tbl.keysChanged} +{tbl.keysAdded} -{tbl.keysRemoved}
                      </Badge>
                    ) : (
                      <span className="text-[10px] text-muted-foreground">0</span>
                    )}
                    {drillable && <ChevronRight className="size-3 text-muted-foreground" />}
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        {/* Row & Field-level Diff Drilldown */}
        <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2">
            <div className="flex items-center gap-2 text-xs font-medium text-foreground">
              <span>
                {selectedTable
                  ? tables.find((x) => x.table === selectedTable)?.label ?? selectedTable
                  : L("Row Changes", "Alterações por Linha")}
              </span>
              {selectedTable && (
                <Badge variant="secondary" className="text-[10px] tabular-nums">
                  {filteredRowDiffs.length} {L("rows", "linhas")}
                </Badge>
              )}
            </div>
            <div className="relative w-full sm:w-64">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={textFilter}
                onChange={(e) => setTextFilter(e.target.value)}
                placeholder={L("Filter name, key, field, value...", "Filtrar nome, chave, campo, valor...")}
                className="h-7 bg-[var(--bg-canvas)] pl-8 pr-7 text-xs"
              />
              {textFilter && (
                <button
                  type="button"
                  onClick={() => setTextFilter("")}
                  aria-label={L("Clear filter", "Limpar filtro")}
                  className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                >
                  <X className="size-3" />
                </button>
              )}
            </div>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto p-3 scrollbar-thin">
            {loading || rowsLoading ? (
              <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="size-4 animate-spin" />
                {L("Computing field differences...", "A calcular diferenças por campo...")}
              </div>
            ) : leftId === rightId ? (
              <div className="flex h-48 flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
                <GitCompareArrows className="size-5 opacity-60" />
                <span>
                  {L(
                    "Select two different snapshots to inspect field-level changes.",
                    "Seleciona dois snapshots diferentes para inspecionar alterações por campo."
                  )}
                </span>
              </div>
            ) : filteredRowDiffs.length === 0 ? (
              <div className="flex h-48 flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
                <GitCompareArrows className="size-5 opacity-60" />
                <span>
                  {L(
                    "No row-level differences in this table for the selected snapshots.",
                    "Sem diferenças ao nível das linhas nesta tabela para os snapshots selecionados."
                  )}
                </span>
              </div>
            ) : (
              <div className="flex flex-col gap-2">
                {filteredRowDiffs.map((row, idx) => {
                  const rowKey = `${row.key.join(":")}:${idx}`;
                  const canOpen =
                    selectedTable === "players" ||
                    selectedTable === "clubs" ||
                    selectedTable === "staff";
                  const badgeStyle =
                    row.change === "added"
                      ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                      : row.change === "removed"
                        ? "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-300"
                        : "border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300";

                  return (
                    <div
                      key={rowKey}
                      className="rounded-lg border border-border/80 bg-[var(--bg-canvas)] p-2.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <Badge variant="outline" className={cn("text-[10px] uppercase", badgeStyle)}>
                            {row.change}
                          </Badge>
                          {canOpen ? (
                            <button
                              type="button"
                              onClick={() => handleOpenEntity(row)}
                              className="text-xs font-semibold text-foreground underline-offset-2 hover:text-emerald-600 hover:underline dark:hover:text-emerald-400"
                            >
                              {row.name || `#${row.key.join(" / ")}`}
                            </button>
                          ) : (
                            <span className="text-xs font-semibold text-foreground">
                              {row.name || `#${row.key.join(" / ")}`}
                            </span>
                          )}
                          <span className="font-mono text-[10px] text-muted-foreground">
                            [{row.key.join(", ")}]
                          </span>
                        </div>
                        <span className="text-[10px] tabular-nums text-muted-foreground">
                          {row.fields.length} {L("field(s)", "campo(s)")}
                        </span>
                      </div>

                      {row.fields.length > 0 && (
                        <div className="mt-2 divide-y divide-border/50 rounded-md border border-border/60 bg-[var(--bg-surface)]">
                          {row.fields.map((f, fIdx) => {
                            const fId = `${rowKey}:${fIdx}`;
                            const isLong = f.old.length > 140 || f.new.length > 140;
                            const expanded = expandedKeys.has(fId);
                            const oldTxt =
                              isLong && !expanded ? `${f.old.slice(0, 140)}…` : f.old;
                            const newTxt =
                              isLong && !expanded ? `${f.new.slice(0, 140)}…` : f.new;
                            return (
                              <div
                                key={fId}
                                className="flex flex-wrap items-start justify-between gap-2 px-2.5 py-1.5 text-[11px]"
                              >
                                <span className="min-w-36 font-mono text-muted-foreground">
                                  {f.path}
                                </span>
                                <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5 font-mono">
                                  <span className="break-all text-rose-700/90 dark:text-rose-300/90">
                                    {oldTxt}
                                  </span>
                                  <ArrowRight className="size-3 shrink-0 text-muted-foreground" />
                                  <span className="break-all text-emerald-700 dark:text-emerald-300">
                                    {newTxt}
                                  </span>
                                </div>
                                <div className="flex shrink-0 items-center gap-1">
                                  {isLong && (
                                    <button
                                      type="button"
                                      onClick={() => toggleExpand(fId)}
                                      className="text-[10px] text-sky-600 hover:underline dark:text-sky-400"
                                    >
                                      {expanded
                                        ? L("Collapse", "Recolher")
                                        : L("Expand", "Expandir")}
                                    </button>
                                  )}
                                  <button
                                    type="button"
                                    onClick={() => copyValue(f.new)}
                                    title={L("Copy new value", "Copiar novo valor")}
                                    aria-label={L("Copy new value", "Copiar novo valor")}
                                    className="rounded p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground"
                                  >
                                    <Copy className="size-3" />
                                  </button>
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
