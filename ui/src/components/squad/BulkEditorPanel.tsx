import * as React from "react";
import { toast } from "sonner";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Check,
  ChevronDown,
  HeartPulse,
  Loader2,
  Sparkles,
  Wrench,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
} from "@/components/ui/collapsible";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  ipc,
  type SquadBulkPresetDto,
  type SquadPlayerDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  formatGameDate,
  formatMoney,
  wagePeriodSuffix,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage } from "@/stores/appStore";

type SquadSortKey =
  | "name"
  | "position"
  | "age"
  | "ca"
  | "pa"
  | "condition"
  | "sharpness"
  | "wage"
  | "contractEnd";

export interface BulkEditorPanelProps {
  players: SquadPlayerDto[];
  savePath: string | null;
  onPlayerClick: (uid: number) => void;
  onApplied?: () => void;
}

export function BulkEditorPanel({
  players,
  savePath,
  onPlayerClick,
  onApplied,
}: BulkEditorPanelProps) {
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);
  const preferences = useAppStore((s) => s.preferences);

  const [sortKey, setSortKey] = React.useState<SquadSortKey>("ca");
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("desc");
  const [selectedUids, setSelectedUids] = React.useState<number[]>([]);

  const [bulkOpen, setBulkOpen] = React.useState(false);
  const [presets, setPresets] = React.useState<SquadBulkPresetDto[]>([]);
  const [armedPresetId, setArmedPresetId] = React.useState<string | null>(null);
  const [applyingId, setApplyingId] = React.useState<string | null>(null);

  React.useEffect(() => {
    ipc
      .squadBulkPresets()
      .then((list) => setPresets(list))
      .catch(() => {});
  }, []);

  const sortedPlayers = React.useMemo(() => {
    const dir = sortDir === "desc" ? -1 : 1;
    return [...players].sort((a, b) => {
      switch (sortKey) {
        case "name":
          return a.name.localeCompare(b.name) * dir;
        case "position":
          return a.position.localeCompare(b.position) * dir;
        case "age":
          return (a.age - b.age) * dir;
        case "ca":
          return ((a.ca ?? -1) - (b.ca ?? -1)) * dir;
        case "pa":
          return ((a.pa ?? -1) - (b.pa ?? -1)) * dir;
        case "condition":
          return ((a.condition ?? -1) - (b.condition ?? -1)) * dir;
        case "sharpness":
          return ((a.sharpness ?? -1) - (b.sharpness ?? -1)) * dir;
        case "wage":
          return ((a.wage ?? -1) - (b.wage ?? -1)) * dir;
        case "contractEnd":
          return (a.contractEnd ?? "").localeCompare(b.contractEnd ?? "") * dir;
      }
    });
  }, [players, sortKey, sortDir]);

  const toggleSort = (key: SquadSortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortKey(key);
      setSortDir(key === "name" || key === "position" ? "asc" : "desc");
    }
  };

  const renderSortIcon = (key: SquadSortKey) => {
    if (sortKey !== key) return <ArrowUpDown className="size-3 opacity-35" />;
    return sortDir === "desc" ? (
      <ArrowDown className="size-3 text-emerald-400" />
    ) : (
      <ArrowUp className="size-3 text-emerald-400" />
    );
  };

  const toggleUid = (uid: number) => {
    setSelectedUids((prev) =>
      prev.includes(uid) ? prev.filter((x) => x !== uid) : [...prev, uid]
    );
  };

  const allSelected = players.length > 0 && selectedUids.length === players.length;

  const handleApplyPreset = async (preset: SquadBulkPresetDto) => {
    if (!savePath || applyingId) return;
    const targetUids = selectedUids.length > 0 ? selectedUids : players.map((p) => p.uid);
    if (targetUids.length === 0) return;

    if (armedPresetId !== preset.id) {
      setArmedPresetId(preset.id);
      return;
    }

    setApplyingId(preset.id);
    try {
      const res = await ipc.squadBulkApply(savePath, preset.id, targetUids);
      if (res.applied) {
        toast.success(
          tr(
            `Applied "${preset.name}" to ${res.affectedCount} player(s) in a new save copy.`,
            `"${preset.name}" aplicado a ${res.affectedCount} jogador(es) numa nova cópia da gravação.`
          )
        );
        setArmedPresetId(null);
        onApplied?.();
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setApplyingId(null);
    }
  };

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const categoryColor = (cat: SquadBulkPresetDto["category"]) => {
    switch (cat) {
      case "medical":
        return "border-rose-500/35 bg-rose-500/10 text-rose-300";
      case "fitness":
        return "border-emerald-500/35 bg-emerald-500/10 text-emerald-300";
      case "morale":
        return "border-sky-500/35 bg-sky-500/10 text-sky-300";
      case "contracts":
        return "border-amber-500/35 bg-amber-500/10 text-amber-300";
    }
  };

  return (
    <div className="space-y-3">
      {/* Selection & Bulk Editor Toggle Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5 text-xs">
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            type="button"
            size="xs"
            variant="outline"
            onClick={() =>
              setSelectedUids(allSelected ? [] : players.map((p) => p.uid))
            }
          >
            {allSelected
              ? tr("Clear Selection", "Limpar Seleção")
              : tr("Select All", "Selecionar Todos")}
          </Button>
          <Button
            type="button"
            size="xs"
            variant="outline"
            onClick={() =>
              setSelectedUids(players.filter((p) => Boolean(p.injury)).map((p) => p.uid))
            }
          >
            {tr("Select Injured", "Selecionar Lesionados")}
          </Button>
          <Button
            type="button"
            size="xs"
            variant="outline"
            onClick={() =>
              setSelectedUids(
                players.filter((p) => (p.condition ?? 100) < 85).map((p) => p.uid)
              )
            }
          >
            {tr("Low Condition (<85%)", "Condição Baixa (<85%)")}
          </Button>
          <span className="ml-1 tabular-nums text-muted-foreground">
            {selectedUids.length > 0
              ? tr(
                  `${selectedUids.length} selected`,
                  `${selectedUids.length} selecionado(s)`
                )
              : tr(
                  `Targeting all ${players.length} players`,
                  `Alvo: todos os ${players.length} jogadores`
                )}
          </span>
        </div>

        <Button
          type="button"
          size="sm"
          variant={bulkOpen ? "secondary" : "outline"}
          onClick={() => setBulkOpen((o) => !o)}
          className="h-7 gap-1.5 text-xs"
        >
          <Wrench className="size-3.5 text-amber-400" />
          {tr("Bulk Edit Presets", "Edição em Massa")}
          <ChevronDown
            className={cn("size-3 transition-transform", bulkOpen && "rotate-180")}
          />
        </Button>
      </div>

      {/* Collapsible Bulk Edit Presets Panel */}
      <Collapsible open={bulkOpen} onOpenChange={setBulkOpen}>
        <CollapsibleContent>
          <div className="space-y-3 rounded-xl border border-amber-500/35 bg-[var(--bg-surface)] p-4">
            {/* Explicit Confirmation Banner */}
            <div className="flex items-start gap-2.5 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-100">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-400" />
              <div>
                <div className="font-semibold">
                  {tr(
                    "Bulk Save Editor — Writes a New Save Copy",
                    "Editor em Massa — Escreve uma Nova Cópia da Gravação"
                  )}
                </div>
                <p className="mt-0.5 text-[11px] text-amber-100/80">
                  {tr(
                    "Applying a preset writes changes to a new save copy (leaving your original save intact). Click a preset once to arm confirmation, then click again to apply to the selected players.",
                    "Aplicar um preset escreve as alterações numa nova cópia da gravação (mantendo o ficheiro original intacto). Clica uma vez para armar a confirmação e novamente para aplicar aos jogadores selecionados."
                  )}
                </p>
              </div>
            </div>

            {presets.length === 0 ? (
              <div className="py-3 text-center text-xs text-muted-foreground">
                {tr("No bulk presets available.", "Sem presets de edição em massa disponíveis.")}
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
                {presets.map((preset) => {
                  const isArmed = armedPresetId === preset.id;
                  const isApplying = applyingId === preset.id;
                  const targetCount =
                    selectedUids.length > 0 ? selectedUids.length : players.length;

                  return (
                    <div
                      key={preset.id}
                      className={cn(
                        "flex items-center justify-between gap-3 rounded-lg border p-3 transition-colors",
                        isArmed
                          ? "border-amber-400/70 bg-amber-500/10"
                          : "border-border/80 bg-[var(--bg-elevated)]/45"
                      )}
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-xs font-semibold text-foreground">
                            {preset.name}
                          </span>
                          <Badge
                            variant="outline"
                            className={cn("h-4 px-1.5 text-[10px]", categoryColor(preset.category))}
                          >
                            {preset.category}
                          </Badge>
                        </div>
                        <p className="mt-0.5 text-[11px] text-muted-foreground">
                          {preset.description}
                        </p>
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {isArmed && (
                          <Button
                            type="button"
                            size="xs"
                            variant="ghost"
                            onClick={() => setArmedPresetId(null)}
                          >
                            {tr("Cancel", "Cancelar")}
                          </Button>
                        )}
                        <Button
                          type="button"
                          size="xs"
                          variant={isArmed ? "destructive" : "outline"}
                          disabled={!savePath || isApplying || targetCount === 0}
                          onClick={() => void handleApplyPreset(preset)}
                          className="gap-1 tabular-nums"
                        >
                          {isApplying ? (
                            <Loader2 className="size-3 animate-spin" />
                          ) : isArmed ? (
                            <Check className="size-3" />
                          ) : (
                            <Sparkles className="size-3" />
                          )}
                          {isArmed
                            ? tr(`Confirm (${targetCount})`, `Confirmar (${targetCount})`)
                            : tr("Apply", "Aplicar")}
                        </Button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </CollapsibleContent>
      </Collapsible>

      {/* Full Sortable Squad Table */}
      <div className="overflow-hidden rounded-xl border border-border/80 bg-[var(--bg-surface)]">
        <Table className="text-xs">
          <TableHeader>
            <TableRow className="border-border/80 bg-[var(--bg-elevated)] hover:bg-[var(--bg-elevated)]">
              <TableHead className="w-9 text-center">
                <input
                  type="checkbox"
                  checked={allSelected}
                  onChange={() =>
                    setSelectedUids(allSelected ? [] : players.map((p) => p.uid))
                  }
                  className="size-3.5 cursor-pointer accent-emerald-500"
                  aria-label={tr("Select all players", "Selecionar todos")}
                />
              </TableHead>
              <TableHead>
                <button
                  type="button"
                  onClick={() => toggleSort("name")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Player", "Jogador")} {renderSortIcon("name")}
                </button>
              </TableHead>
              <TableHead>
                <button
                  type="button"
                  onClick={() => toggleSort("position")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Pos", "Pos")} {renderSortIcon("position")}
                </button>
              </TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("age")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Age", "Id.")} {renderSortIcon("age")}
                </button>
              </TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("ca")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  CA / PA {renderSortIcon("ca")}
                </button>
              </TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("condition")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Cond", "Cond")} {renderSortIcon("condition")}
                </button>
              </TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("sharpness")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Sharp", "Ritmo")} {renderSortIcon("sharpness")}
                </button>
              </TableHead>
              <TableHead>{tr("Morale", "Moral")}</TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("wage")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Wage", "Salário")} {renderSortIcon("wage")}
                </button>
              </TableHead>
              <TableHead className="text-right">
                <button
                  type="button"
                  onClick={() => toggleSort("contractEnd")}
                  className="inline-flex items-center gap-1 hover:text-foreground"
                >
                  {tr("Contract", "Contrato")} {renderSortIcon("contractEnd")}
                </button>
              </TableHead>
              <TableHead>{tr("Status", "Estado")}</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {sortedPlayers.map((p) => {
              const checked = selectedUids.includes(p.uid);
              return (
                <TableRow
                  key={p.uid}
                  onClick={() => onPlayerClick(p.uid)}
                  className={cn(
                    "cursor-pointer border-border/50 hover:bg-muted/45",
                    checked && "bg-emerald-500/[0.06]"
                  )}
                >
                  <TableCell
                    className="text-center"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => toggleUid(p.uid)}
                      className="size-3.5 cursor-pointer accent-emerald-500"
                      aria-label={`Select ${p.name}`}
                    />
                  </TableCell>
                  <TableCell className="font-medium text-foreground">
                    <div className="flex items-center gap-2">
                      <span>{p.name}</span>
                      {p.squadUnit !== "senior" && (
                        <Badge
                          variant="secondary"
                          className="h-4 bg-[var(--bg-elevated)] px-1 text-[9px] uppercase"
                        >
                          {p.squadUnit}
                        </Badge>
                      )}
                    </div>
                  </TableCell>
                  <TableCell className="font-mono text-[11px] text-muted-foreground">
                    {p.position}
                  </TableCell>
                  <TableCell className="text-right tabular-nums text-muted-foreground">
                    {p.age}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    <span className={abilityColorClass(p.ca)}>{p.ca ?? "—"}</span>
                    {!preferences.fogOfWar && (
                      <>
                        <span className="mx-1 text-muted-foreground">/</span>
                        <span className={abilityColorClass(p.pa)}>{p.pa ?? "—"}</span>
                      </>
                    )}
                  </TableCell>
                  <TableCell
                    className={cn(
                      "text-right font-medium tabular-nums",
                      (p.condition ?? 100) >= 90
                        ? "text-emerald-400"
                        : (p.condition ?? 100) >= 75
                          ? "text-amber-300"
                          : "text-rose-400"
                    )}
                  >
                    {p.condition != null ? `${Math.round(p.condition)}%` : "—"}
                  </TableCell>
                  <TableCell className="text-right tabular-nums text-muted-foreground">
                    {p.sharpness != null ? `${Math.round(p.sharpness)}%` : "—"}
                  </TableCell>
                  <TableCell className="text-muted-foreground">
                    {p.morale ?? "—"}
                  </TableCell>
                  <TableCell className="text-right tabular-nums text-muted-foreground">
                    {formatMoney(p.wage, {
                      ...moneyOpts,
                      suffix: wagePeriodSuffix(preferences.wagePeriod),
                    })}
                  </TableCell>
                  <TableCell className="text-right tabular-nums text-muted-foreground">
                    {formatGameDate(p.contractEnd, preferences.dateStyle)}
                  </TableCell>
                  <TableCell>
                    {p.injury ? (
                      <Badge
                        variant="outline"
                        className="gap-1 border-rose-500/40 bg-rose-500/10 text-[10px] text-rose-300"
                      >
                        <HeartPulse className="size-2.5" />
                        {p.injury}
                      </Badge>
                    ) : (
                      <span className="text-[11px] text-emerald-400/80">
                        {tr("Fit", "Apto")}
                      </span>
                    )}
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </div>
    </div>
  );
}
