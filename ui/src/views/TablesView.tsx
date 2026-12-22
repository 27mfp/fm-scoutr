import * as React from "react";
import {
  ChevronLeft,
  ChevronRight,
  Copy,
  Database,
  Loader2,
  RefreshCw,
  Search,
  Table2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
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
  type CatalogTableSummaryDto,
  type TableReadResultDto,
} from "@/lib/ipc";
import { formatBytes, formatCompactNumber } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage, useT } from "@/stores/appStore";

function formatCellValue(v: unknown): string {
  if (v == null) return "—";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number") return Number.isInteger(v) ? v.toLocaleString() : v.toFixed(2);
  if (typeof v === "string") return v;
  try {
    return JSON.stringify(v);
  } catch {
    return String(v);
  }
}

export default function TablesView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const setView = useAppStore((s) => s.setView);

  const [tables, setTables] = React.useState<CatalogTableSummaryDto[]>([]);
  const [tablesLoading, setTablesLoading] = React.useState(false);
  const [tableFilter, setTableFilter] = React.useState("");
  const [selectedTable, setSelectedTable] = React.useState<string | null>(null);

  const [rowSearch, setRowSearch] = React.useState("");
  const [debouncedRowSearch, setDebouncedRowSearch] = React.useState("");
  const [offset, setOffset] = React.useState(0);
  const [limit, setLimit] = React.useState(100);
  const [availableSeasons, setAvailableSeasons] = React.useState<number[]>([]);
  const [selectedSeason, setSelectedSeason] = React.useState<number | null>(null);
  const [tableData, setTableData] = React.useState<TableReadResultDto | null>(null);
  const [rowsLoading, setRowsLoading] = React.useState(false);

  const [inspectRow, setInspectRow] = React.useState<{
    index: number;
    row: Record<string, unknown>;
  } | null>(null);

  React.useEffect(() => {
    const id = window.setTimeout(() => {
      setDebouncedRowSearch(rowSearch.trim());
      setOffset(0);
    }, 200);
    return () => window.clearTimeout(id);
  }, [rowSearch]);

  const fetchTables = React.useCallback(async () => {
    if (activeSnapshotId == null && !activeSavePath) {
      setTables([]);
      setSelectedTable(null);
      return;
    }
    setTablesLoading(true);
    try {
      const list = await ipc.tablesList(activeSnapshotId ?? 0);
      setTables(list);
      setSelectedTable((prev) => {
        if (prev && list.some((t) => t.name === prev)) return prev;
        return list[0]?.name ?? null;
      });
    } catch (err) {
      toast.error(`${L("Failed to load tables", "Erro ao listar tabelas")}: ${String(err)}`);
    } finally {
      setTablesLoading(false);
    }
  }, [activeSnapshotId, activeSavePath]);

  React.useEffect(() => {
    void fetchTables();
  }, [fetchTables]);

  const fetchTableRows = React.useCallback(async () => {
    if ((activeSnapshotId == null && !activeSavePath) || !selectedTable) {
      setTableData(null);
      return;
    }
    setRowsLoading(true);
    try {
      const res = await ipc.tableRead(
        activeSnapshotId ?? 0,
        selectedTable,
        offset,
        limit,
        debouncedRowSearch || undefined,
        selectedTable === "player-season-history" ? selectedSeason : null
      );
      setTableData(res);
    } catch (err) {
      toast.error(`${L("Failed to read table", "Erro ao ler tabela")}: ${String(err)}`);
    } finally {
      setRowsLoading(false);
    }
  }, [activeSnapshotId, activeSavePath, selectedTable, offset, limit, debouncedRowSearch, selectedSeason]);

  React.useEffect(() => {
    if (selectedTable !== "player-season-history" || (activeSnapshotId == null && !activeSavePath)) {
      setAvailableSeasons([]);
      setSelectedSeason(null);
      return;
    }
    let cancelled = false;
    ipc
      .tableSeasons(activeSnapshotId ?? 0, selectedTable)
      .then((yrs) => {
        if (!cancelled) setAvailableSeasons(yrs);
      })
      .catch(() => {
        if (!cancelled) setAvailableSeasons([]);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedTable, activeSnapshotId, activeSavePath]);

  React.useEffect(() => {
    void fetchTableRows();
  }, [fetchTableRows]);

  const filteredTables = React.useMemo(() => {
    const q = tableFilter.trim().toLowerCase();
    if (!q) return tables;
    return tables.filter((tbl) => tbl.name.toLowerCase().includes(q));
  }, [tables, tableFilter]);

  const displayedRows = React.useMemo(() => tableData?.rows ?? [], [tableData]);

  const columns = tableData?.columns ?? [];
  const totalRows = tableData?.totalRows ?? 0;
  const displayedOffset = tableData?.offset ?? offset;
  const pageStart = totalRows === 0 || displayedRows.length === 0 ? 0 : displayedOffset + 1;
  const pageEnd = Math.min(totalRows, displayedOffset + displayedRows.length);
  const canPrev = offset > 0;
  const canNext = offset + limit < totalRows;

  const handleCopyJson = (obj: Record<string, unknown>) => {
    void navigator.clipboard
      .writeText(JSON.stringify(obj, null, 2))
      .then(() => toast.success(L("Row JSON copied", "JSON da linha copiado")))
      .catch(() => {});
  };

  if (activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-4xl flex-col items-center justify-center gap-3 p-8 text-center">
        <Database className="size-10 text-muted-foreground/50" />
        <h2 className="text-base font-semibold text-foreground">
          {L("No Imported Snapshot", "Nenhum Snapshot Importado")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Import a Football Manager save to inspect all 32 decoded raw catalog tables.",
            "Importa uma gravação do Football Manager para inspecionar as 32 tabelas descodificadas do catálogo."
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
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-foreground">
            {t("view.tables")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Raw decoded FM save catalog tables with search, pagination, and full JSON row inspection.",
              "Tabelas descodificadas em bruto do catálogo FM com pesquisa, paginação e inspeção JSON por linha."
            )}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Badge variant="outline" className="tabular-nums text-xs text-muted-foreground">
            {tables.length} {L("tables", "tabelas")}
          </Badge>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              void fetchTables();
              void fetchTableRows();
            }}
            disabled={tablesLoading || rowsLoading}
          >
            <RefreshCw className={cn("size-3.5", (tablesLoading || rowsLoading) && "animate-spin")} />
            {L("Refresh", "Atualizar")}
          </Button>
        </div>
      </div>

      {/* Main Split: Compact Table Picker + Paginated Grid */}
      <div className="flex min-h-0 flex-1 gap-3 overflow-hidden">
        {/* Left: Compact Table Picker */}
        <aside className="flex w-64 shrink-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
          <div className="border-b border-border p-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={tableFilter}
                onChange={(e) => setTableFilter(e.target.value)}
                placeholder={L("Filter tables...", "Filtrar tabelas...")}
                className="h-7 pl-8 text-xs"
              />
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
            {tablesLoading && tables.length === 0 ? (
              <div className="flex h-32 items-center justify-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="size-4 animate-spin text-emerald-400" />
              </div>
            ) : filteredTables.length === 0 ? (
              <div className="py-8 text-center text-xs text-muted-foreground">
                {L("No tables match.", "Nenhuma tabela encontrada.")}
              </div>
            ) : (
              <div className="flex flex-col gap-1">
                {filteredTables.map((tbl) => {
                  const active = tbl.name === selectedTable;
                  return (
                    <button
                      key={tbl.name}
                      type="button"
                      onClick={() => {
                        setSelectedTable(tbl.name);
                        setOffset(0);
                      }}
                      className={cn(
                        "flex flex-col gap-1 rounded-lg border px-2.5 py-2 text-left transition-colors",
                        active
                          ? "border-emerald-500/40 bg-emerald-500/10 text-foreground"
                          : "border-transparent hover:bg-muted/50 text-muted-foreground hover:text-foreground"
                      )}
                    >
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="truncate font-mono text-xs font-medium text-foreground">
                          {tbl.name}
                        </span>
                        <Badge variant="secondary" className="h-4 px-1.5 text-[10px] tabular-nums">
                          {formatCompactNumber(tbl.rowCount)}
                        </Badge>
                      </div>
                      <div className="flex items-center justify-between text-[10px] tabular-nums text-muted-foreground">
                        <span>{formatBytes(tbl.compressedBytes)}</span>
                        <span>
                          {tbl.columns.length} {L("cols", "cols")}
                        </span>
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </aside>

        {/* Right: Paginated Data Grid */}
        <section className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
          {/* Toolbar */}
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border bg-[var(--bg-elevated)] px-3 py-2">
            <div className="flex items-center gap-2">
              <Table2 className="size-3.5 text-emerald-400" />
              <span className="font-mono text-xs font-semibold text-foreground">
                {selectedTable ?? "—"}
              </span>
              <Badge variant="outline" className="tabular-nums text-[10px]">
                {columns.length} {L("columns", "colunas")}
              </Badge>
              <Badge variant="secondary" className="tabular-nums text-[10px]">
                {totalRows.toLocaleString()} {L("rows", "linhas")}
              </Badge>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div className="relative w-52">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={rowSearch}
                  onChange={(e) => setRowSearch(e.target.value)}
                  placeholder={L("Search table rows...", "Pesquisar linhas...")}
                  className="h-7 pl-7 text-xs"
                />
                {rowSearch && (
                  <button
                    type="button"
                    onClick={() => setRowSearch("")}
                    className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                  >
                    <X className="size-3" />
                  </button>
                )}
              </div>
              {selectedTable === "player-season-history" && availableSeasons.length > 0 && (
                <Select
                  value={selectedSeason != null ? String(selectedSeason) : "all"}
                  onValueChange={(v) => {
                    setSelectedSeason(v === "all" ? null : Number(v));
                    setOffset(0);
                  }}
                >
                  <SelectTrigger className="h-7 w-36 text-xs">
                    <SelectValue placeholder={L("All Seasons", "Todas as Épocas")}>
                      {selectedSeason != null
                        ? `${L("Season", "Época")} ${selectedSeason}`
                        : L("All Seasons", "Todas as Épocas")}
                    </SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="all" className="text-xs">
                      {L("All Seasons", "Todas as Épocas")}
                    </SelectItem>
                    {availableSeasons.map((yr) => (
                      <SelectItem key={yr} value={String(yr)} className="text-xs tabular-nums">
                        {L("Season", "Época")} {yr}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
              {tableData?.summary && (
                <Badge variant="outline" className="hidden text-[10px] font-normal text-muted-foreground xl:inline-flex">
                  {tableData.summary}
                </Badge>
              )}

              <Select
                value={String(limit)}
                onValueChange={(v) => {
                  if (v != null && v !== "") {
                    setLimit(Number(v));
                    setOffset(0);
                  }
                }}
              >
                <SelectTrigger size="sm" className="w-24 text-xs tabular-nums">
                  <SelectValue>{limit} / pg</SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="50">50 / pg</SelectItem>
                  <SelectItem value="100">100 / pg</SelectItem>
                  <SelectItem value="250">250 / pg</SelectItem>
                </SelectContent>
              </Select>
            </div>
          </div>

          {/* Horizontally & Vertically Scrollable Grid */}
          <div className="min-h-0 flex-1 overflow-auto">
            {rowsLoading ? (
              <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
                <Loader2 className="size-4 animate-spin text-emerald-400" />
                <span>{L("Reading table...", "A ler tabela...")}</span>
              </div>
            ) : displayedRows.length === 0 ? (
              <div className="flex h-48 flex-col items-center justify-center gap-1 text-xs text-muted-foreground">
                <Table2 className="size-6 opacity-40" />
                <span>{L("No rows returned.", "Sem linhas devolvidas.")}</span>
              </div>
            ) : (
              <table className="w-max min-w-full border-collapse text-xs">
                <thead className="sticky top-0 z-10 bg-[var(--bg-elevated)]">
                  <tr className="border-b border-border">
                    <th className="w-12 border-r border-border/50 px-2.5 py-2 text-right font-mono text-[10px] font-medium text-muted-foreground">
                      #
                    </th>
                    {columns.map((col) => (
                      <th
                        key={col}
                        className="max-w-60 border-r border-border/40 px-2.5 py-2 text-left font-mono text-[11px] font-medium whitespace-nowrap text-muted-foreground last:border-r-0"
                      >
                        {col}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {displayedRows.map((row, idx) => (
                    <tr
                      key={idx}
                      tabIndex={0}
                      onClick={() => setInspectRow({ index: offset + idx + 1, row })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          setInspectRow({ index: offset + idx + 1, row });
                        }
                      }}
                      className="cursor-pointer border-b border-border/50 transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-emerald-500/70"
                    >
                      <td className="border-r border-border/40 px-2.5 py-1.5 text-right font-mono text-[10px] tabular-nums text-muted-foreground">
                        {offset + idx + 1}
                      </td>
                      {columns.map((col) => {
                        const val = row[col];
                        const isNum = typeof val === "number";
                        return (
                          <td
                            key={col}
                            className={cn(
                              "max-w-64 truncate border-r border-border/30 px-2.5 py-1.5 whitespace-nowrap text-foreground last:border-r-0",
                              isNum && "text-right font-mono tabular-nums"
                            )}
                          >
                            {formatCellValue(val)}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          {/* Pagination Footer */}
          <div className="flex shrink-0 items-center justify-between border-t border-border bg-[var(--bg-elevated)] px-3 py-2 text-xs text-muted-foreground">
            <span className="tabular-nums">
              {isPt
                ? `A mostrar ${pageStart.toLocaleString()}–${pageEnd.toLocaleString()} de ${totalRows.toLocaleString()} · Clica numa linha para inspecionar JSON`
                : `Showing ${pageStart.toLocaleString()}–${pageEnd.toLocaleString()} of ${totalRows.toLocaleString()} · Click any row to inspect JSON`}
            </span>
            <div className="flex items-center gap-1.5">
              <Button
                size="xs"
                variant="outline"
                disabled={!canPrev || rowsLoading}
                onClick={() => setOffset((o) => Math.max(0, o - limit))}
              >
                <ChevronLeft className="size-3.5" />
                {L("Prev", "Anterior")}
              </Button>
              <Button
                size="xs"
                variant="outline"
                disabled={!canNext || rowsLoading}
                onClick={() => setOffset((o) => o + limit)}
              >
                {L("Next", "Seguinte")}
                <ChevronRight className="size-3.5" />
              </Button>
            </div>
          </div>
        </section>
      </div>

      {/* Row JSON Inspector Dialog */}
      <Dialog
        open={inspectRow != null}
        onOpenChange={(open) => {
          if (!open) setInspectRow(null);
        }}
      >
        <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-2xl">
          <DialogHeader>
            <div className="flex items-center justify-between pr-8">
              <div>
                <DialogTitle className="font-mono text-sm">
                  {selectedTable} · {L("Row", "Linha")} #{inspectRow?.index}
                </DialogTitle>
                <DialogDescription className="text-xs">
                  {L("Raw decoded JSON object for this catalog row.", "Objeto JSON descodificado em bruto desta linha.")}
                </DialogDescription>
              </div>
              {inspectRow && (
                <Button
                  size="xs"
                  variant="outline"
                  onClick={() => handleCopyJson(inspectRow.row)}
                >
                  <Copy className="size-3" />
                  {L("Copy JSON", "Copiar JSON")}
                </Button>
              )}
            </div>
          </DialogHeader>
          <div className="min-h-0 flex-1 overflow-auto rounded-lg border border-border bg-[var(--bg-canvas)] p-3">
            <pre className="font-mono text-[11px] leading-relaxed text-foreground">
              {inspectRow ? JSON.stringify(inspectRow.row, null, 2) : ""}
            </pre>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
