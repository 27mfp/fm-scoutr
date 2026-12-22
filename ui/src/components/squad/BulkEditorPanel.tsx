import * as React from "react";
import { toast } from "sonner";
import {
  AlertTriangle,
  BookmarkPlus,
  CheckCircle2,
  Loader2,
  Plus,
  ShieldAlert,
  Sparkles,
  Trash2,
  Undo2,
  Users,
  Wand2,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import {
  ipc,
  type CustomFieldOpDto,
  type SquadBulkPresetDto,
  type SquadPlayerDto,
  type WritableFieldSpecDto,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage } from "@/stores/appStore";

interface BulkEditorPanelProps {
  savePath: string | null;
  players: SquadPlayerDto[];
  selectedUids?: number[];
  onPlayerClick?: (uid: number) => void;
  onClearSelection?: () => void;
  onApplied?: () => void;
  className?: string;
}

export function BulkEditorPanel({
  savePath,
  players,
  selectedUids: externalSelectedUids,
  onPlayerClick,
  onClearSelection,
  onApplied,
  className,
}: BulkEditorPanelProps) {
  const [localSelectedUids, setLocalSelectedUids] = React.useState<number[]>([]);
  const selectedUids = externalSelectedUids && externalSelectedUids.length > 0 ? externalSelectedUids : localSelectedUids;
  const toggleLocalPlayer = (uid: number) => {
    setLocalSelectedUids((prev) => (prev.includes(uid) ? prev.filter((id) => id !== uid) : [...prev, uid]));
  };
  const clearAllSelection = () => {
    setLocalSelectedUids([]);
    onClearSelection?.();
  };
  const lang = useLanguage();
  const isPt = lang === "pt";
  const tr = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const refreshSaves = useAppStore((s) => s.refreshSaves);
  const isBorrowedLayout = Boolean(activeSave && activeSave.knownBuild === false);

  const [presets, setPresets] = React.useState<SquadBulkPresetDto[]>([]);
  const [writableFields, setWritableFields] = React.useState<WritableFieldSpecDto[]>([]);
  const [loading, setLoading] = React.useState(false);

  const [mode, setMode] = React.useState<"preset" | "custom">("preset");
  const [selectedPresetId, setSelectedPresetId] = React.useState<string | null>(null);
  const [firstTeamOnly, setFirstTeamOnly] = React.useState(true);
  const [allowBorrowed, setAllowBorrowed] = React.useState(false);
  const [applying, setApplying] = React.useState(false);
  const [lastResult, setLastResult] = React.useState<{
    affectedCount: number;
    edits?: number;
    outputPath?: string;
    journalPath?: string;
  } | null>(null);
  const [undoing, setUndoing] = React.useState(false);

  // Custom 63-field rule builder state
  const [customRules, setCustomRules] = React.useState<CustomFieldOpDto[]>([
    { field: "condition", op: "at_least", value: 9500 },
  ]);
  const [newPresetName, setNewPresetName] = React.useState("");
  const [savingPreset, setSavingPreset] = React.useState(false);

  React.useEffect(() => {
    let cancelled = false;
    setLoading(true);
    Promise.all([ipc.squadBulkPresets(), ipc.squadWritableFields()])
      .then(([pList, fList]) => {
        if (cancelled) return;
        setPresets(pList);
        setWritableFields(fList);
        if (pList.length > 0) setSelectedPresetId((prev) => prev ?? pList[0].id);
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
  }, []);

  const targetCount = React.useMemo(() => {
    if (selectedUids.length > 0) return selectedUids.length;
    if (firstTeamOnly) return players.filter((p) => p.squadUnit === "senior").length;
    return players.length;
  }, [selectedUids, firstTeamOnly, players]);

  const activePreset = React.useMemo(
    () => presets.find((p) => p.id === selectedPresetId) ?? null,
    [presets, selectedPresetId]
  );

  const handleAddRule = () => {
    const first = writableFields[0]?.key ?? "condition";
    setCustomRules((prev) => [...prev, { field: first, op: "set", value: 15 }]);
  };

  const handleUpdateRule = (idx: number, patch: Partial<CustomFieldOpDto>) => {
    setCustomRules((prev) => prev.map((r, i) => (i === idx ? { ...r, ...patch } : r)));
  };

  const handleRemoveRule = (idx: number) => {
    setCustomRules((prev) => prev.filter((_, i) => i !== idx));
  };

  const handleSaveCustomPreset = async () => {
    const name = newPresetName.trim();
    if (!name) {
      toast.error(tr("Enter a name for the custom preset.", "Introduz um nome para o preset personalizado."));
      return;
    }
    if (customRules.length === 0) {
      toast.error(tr("Add at least one field rule first.", "Adiciona primeiro pelo menos uma regra de campo."));
      return;
    }
    setSavingPreset(true);
    try {
      const updated = await ipc.squadBulkPresetSave(name, customRules);
      setPresets(updated);
      setSelectedPresetId(name);
      setNewPresetName("");
      toast.success(tr(`Saved custom preset "${name}".`, `Preset personalizado "${name}" guardado.`));
    } catch (err) {
      toast.error(String(err));
    } finally {
      setSavingPreset(false);
    }
  };

  const handleDeletePreset = async (name: string) => {
    try {
      const updated = await ipc.squadBulkPresetDelete(name);
      setPresets(updated);
      if (selectedPresetId === name) setSelectedPresetId(updated[0]?.id ?? null);
      toast.success(tr(`Deleted preset "${name}".`, `Preset "${name}" removido.`));
    } catch (err) {
      toast.error(String(err));
    }
  };

  const handleApply = async () => {
    if (!savePath || applying) return;
    if (mode === "preset" && !selectedPresetId) return;
    if (mode === "custom" && customRules.length === 0) return;
    if (isBorrowedLayout && !allowBorrowed) {
      toast.error(
        tr(
          "Confirm borrowed layout acknowledgement before writing.",
          "Confirma o aviso de layout emprestado antes de gravar."
        )
      );
      return;
    }
    setApplying(true);
    try {
      const res = await ipc.squadBulkApply(
        savePath,
        mode === "custom" ? newPresetName.trim() || "Custom Bulk Edit" : selectedPresetId!,
        selectedUids,
        firstTeamOnly,
        mode === "custom" ? customRules : undefined,
        allowBorrowed
      );
      setLastResult(res);
      toast.success(
        tr(
          `Applied bulk edit to ${res.affectedCount} player(s) (${res.edits ?? 0} field writes).`,
          `Edição em lote aplicada a ${res.affectedCount} jogador(es) (${res.edits ?? 0} escritas).`
        )
      );
      await refreshSaves();
      onApplied?.();
    } catch (err) {
      toast.error(`${tr("Bulk edit failed", "Falha na edição em lote")}: ${String(err)}`);
    } finally {
      setApplying(false);
    }
  };

  const handleUndo = async () => {
    if (!lastResult?.journalPath || undoing) return;
    setUndoing(true);
    try {
      const res = await ipc.saveEditJournalUndo(lastResult.journalPath);
      toast.success(
        tr(
          `Reverted ${res.restoredFields} field edit(s) -> ${res.outputPath}`,
          `Revertidas ${res.restoredFields} edições -> ${res.outputPath}`
        )
      );
      setLastResult(null);
      await refreshSaves();
    } catch (err) {
      toast.error(String(err));
    } finally {
      setUndoing(false);
    }
  };

  return (
    <Card className={cn("border-border/80 bg-[var(--bg-surface)]", className)}>
      <CardHeader className="pb-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <CardTitle className="flex items-center gap-2 text-sm">
              <Wand2 className="size-4 text-emerald-500 dark:text-emerald-400" />
              {tr("Squad Bulk Editor (63 Writable Fields & Custom Presets)", "Editor em Lote do Plantel (63 Campos e Presets)")}
            </CardTitle>
            <CardDescription className="text-xs">
              {tr(
                "Writes a new stamped .fm save copy with an undo journal. Original save is never modified.",
                "Grava uma nova cópia .fm datada com registo de undo. A gravação original nunca é alterada."
              )}
            </CardDescription>
          </div>
          <div className="flex items-center gap-1 rounded-lg border border-border/60 bg-background/60 p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setMode("preset")}
              className={cn(
                "rounded px-2.5 py-1 text-[11px] font-medium",
                mode === "preset"
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              {tr("Presets", "Presets")} ({presets.length})
            </button>
            <button
              type="button"
              onClick={() => setMode("custom")}
              className={cn(
                "rounded px-2.5 py-1 text-[11px] font-medium",
                mode === "custom"
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              {tr("Custom Rules (63 fields)", "Regras Custom (63 campos)")}
            </button>
          </div>
        </div>
      </CardHeader>

      <CardContent className="space-y-4 text-xs">
        {/* Scope Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-[var(--bg-canvas)] px-3 py-2">
          <div className="flex items-center gap-2">
            <Users className="size-3.5 text-muted-foreground" />
            <span className="font-medium text-foreground">
              {selectedUids.length > 0
                ? tr(`${selectedUids.length} manually selected player(s)`, `${selectedUids.length} jogador(es) selecionados`)
                : firstTeamOnly
                  ? tr(`First Team squad (${targetCount} players)`, `Equipa Principal (${targetCount} jogadores)`)
                  : tr(`All Club Squads (${targetCount} players)`, `Todos os Plantéis (${targetCount} jogadores)`)}
            </span>
          </div>
          {!externalSelectedUids?.length && players.length > 0 && (
          <div className="space-y-1.5 rounded-lg border border-border/60 bg-[var(--bg-canvas)]/70 p-2.5">
            <div className="flex items-center justify-between text-[11px] text-muted-foreground">
              <span>
                {tr(
                  "Click players to target a subset (leave empty for whole squad):",
                  "Clica nos jogadores para selecionar um subconjunto (vazio = todo o plantel):"
                )}
              </span>
              {localSelectedUids.length > 0 && (
                <button
                  type="button"
                  onClick={() => setLocalSelectedUids([])}
                  className="text-[11px] font-medium text-emerald-600 hover:underline dark:text-emerald-400"
                >
                  {tr("Clear", "Limpar")} ({localSelectedUids.length})
                </button>
              )}
            </div>
            <div className="flex max-h-28 flex-wrap gap-1 overflow-y-auto pr-1">
              {players.map((p) => {
                const picked = localSelectedUids.includes(p.uid);
                return (
                  <div
                    key={p.uid}
                    className={cn(
                      "inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition-colors",
                      picked
                        ? "border-emerald-500/60 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                        : "border-border/70 bg-[var(--bg-surface)] text-foreground"
                    )}
                  >
                    <button
                      type="button"
                      onClick={() => toggleLocalPlayer(p.uid)}
                      className="font-medium hover:underline"
                    >
                      {p.name}
                    </button>
                    {onPlayerClick && (
                      <button
                        type="button"
                        onClick={() => onPlayerClick(p.uid)}
                        title={tr("Inspect player", "Ver jogador")}
                        className="text-[10px] text-muted-foreground hover:text-foreground"
                      >
                        ↗
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        )}

        <div className="flex items-center gap-1.5">
            {selectedUids.length > 0 ? (
              <Button size="sm" variant="ghost" className="h-7 text-xs" onClick={clearAllSelection}>
                {tr("Clear selection", "Limpar seleção")}
              </Button>
            ) : (
              <>
                <Button
                  size="sm"
                  variant={firstTeamOnly ? "default" : "outline"}
                  className="h-7 text-[11px]"
                  onClick={() => setFirstTeamOnly(true)}
                >
                  {tr("First Team", "Equipa Principal")}
                </Button>
                <Button
                  size="sm"
                  variant={!firstTeamOnly ? "default" : "outline"}
                  className="h-7 text-[11px]"
                  onClick={() => setFirstTeamOnly(false)}
                >
                  {tr("All Squads", "Todos os Plantéis")}
                </Button>
              </>
            )}
          </div>
        </div>

        {loading ? (
          <div className="flex h-24 items-center justify-center gap-2 text-muted-foreground">
            <Loader2 className="size-4 animate-spin" />
            {tr("Loading presets...", "A carregar presets...")}
          </div>
        ) : mode === "preset" ? (
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            {presets.map((p) => {
              const selected = p.id === selectedPresetId;
              return (
                <div
                  key={p.id}
                  role="button"
                  tabIndex={0}
                  onClick={() => setSelectedPresetId(p.id)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      setSelectedPresetId(p.id);
                    }
                  }}
                  className={cn(
                    "flex cursor-pointer flex-col justify-between rounded-lg border p-3 transition-colors",
                    selected
                      ? "border-emerald-500/50 bg-emerald-500/10"
                      : "border-border/60 bg-[var(--bg-canvas)] hover:bg-muted/40"
                  )}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="font-semibold text-foreground">{p.name}</div>
                    <div className="flex items-center gap-1">
                      <Badge variant="outline" className="text-[10px]">
                        {p.builtin ? tr("Built-in", "Nativo") : tr("Custom", "Custom")}
                      </Badge>
                      {!p.builtin && (
                        <Button
                          type="button"
                          size="icon"
                          variant="ghost"
                          className="size-6 text-rose-500"
                          title={tr("Delete preset", "Eliminar preset")}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleDeletePreset(p.name);
                          }}
                        >
                          <Trash2 className="size-3" />
                        </Button>
                      )}
                    </div>
                  </div>
                  <p className="mt-1 line-clamp-2 font-mono text-[11px] text-muted-foreground">
                    {p.description}
                  </p>
                </div>
              );
            })}
          </div>
        ) : (
          <div className="space-y-3">
            <div className="space-y-2">
              {customRules.map((rule, idx) => {
                const spec = writableFields.find((f) => f.key === rule.field);
                return (
                  <div
                    key={`${idx}-${rule.field}`}
                    className="grid grid-cols-1 gap-2 rounded-lg border border-border/60 bg-[var(--bg-canvas)] p-2.5 sm:grid-cols-[1fr_120px_110px_32px]"
                  >
                    <Select
                      value={rule.field}
                      onValueChange={(v) => {
                        if (v) handleUpdateRule(idx, { field: v });
                      }}
                    >
                      <SelectTrigger className="h-8 text-xs">
                        <SelectValue>
                          {spec ? `[${spec.group}] ${spec.label}` : rule.field}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent className="max-h-72">
                        {writableFields.map((f) => (
                          <SelectItem key={f.key} value={f.key} className="text-xs">
                            [{f.group}] {f.label} ({f.min}–{f.max})
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>

                    <Select
                      value={rule.op}
                      onValueChange={(v) => {
                        if (v === "set" || v === "at_least" || v === "add") {
                          handleUpdateRule(idx, { op: v });
                        }
                      }}
                    >
                      <SelectTrigger className="h-8 text-xs">
                        <SelectValue>
                          {rule.op === "set"
                            ? "= Set"
                            : rule.op === "at_least"
                              ? ">= At Least"
                              : "+/- Add Delta"}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="set">= Set</SelectItem>
                        <SelectItem value="at_least">&gt;= At Least</SelectItem>
                        <SelectItem value="add">+/- Add Delta</SelectItem>
                      </SelectContent>
                    </Select>

                    <Input
                      type="number"
                      step={spec?.step ?? 1}
                      value={rule.value}
                      onChange={(e) => {
                        const n = Number(e.target.value);
                        if (Number.isFinite(n)) handleUpdateRule(idx, { value: n });
                      }}
                      className="h-8 text-right font-mono text-xs tabular-nums"
                    />

                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      className="size-8 text-rose-500"
                      aria-label="Remove rule"
                      onClick={() => handleRemoveRule(idx)}
                    >
                      <Trash2 className="size-3.5" />
                    </Button>
                  </div>
                );
              })}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Button type="button" size="sm" variant="outline" className="h-8 gap-1.5 text-xs" onClick={handleAddRule}>
                <Plus className="size-3.5" />
                {tr("Add Field Rule", "Adicionar Regra")}
              </Button>
              <div className="ml-auto flex items-center gap-1.5">
                <Input
                  value={newPresetName}
                  onChange={(e) => setNewPresetName(e.target.value)}
                  placeholder={tr("Save as custom preset name...", "Guardar como preset personalizado...")}
                  className="h-8 w-52 text-xs"
                />
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  disabled={savingPreset || !newPresetName.trim() || customRules.length === 0}
                  onClick={() => void handleSaveCustomPreset()}
                  className="h-8 gap-1.5 text-xs"
                >
                  {savingPreset ? <Loader2 className="size-3.5 animate-spin" /> : <BookmarkPlus className="size-3.5" />}
                  {tr("Save Preset", "Guardar Preset")}
                </Button>
              </div>
            </div>
          </div>
        )}

        {isBorrowedLayout && (
          <label className="flex cursor-pointer items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 p-2.5 text-amber-800 dark:text-amber-200">
            <input
              type="checkbox"
              checked={allowBorrowed}
              onChange={(e) => setAllowBorrowed(e.target.checked)}
            />
            <AlertTriangle className="size-4 shrink-0" />
            <span>
              {tr(
                "This save uses a borrowed layout. I acknowledge the risk and authorize writing a bulk-edited copy.",
                "Esta gravação usa layout emprestado. Reconheço o risco e autorizo gravar uma cópia editada em lote."
              )}
            </span>
          </label>
        )}

        {lastResult && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-2.5 text-emerald-800 dark:text-emerald-200">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5 font-semibold">
                <CheckCircle2 className="size-3.5" />
                {tr(
                  `Updated ${lastResult.affectedCount} player(s) (${lastResult.edits ?? 0} writes)`,
                  `Atualizados ${lastResult.affectedCount} jogador(es) (${lastResult.edits ?? 0} escritas)`
                )}
              </div>
              {lastResult.outputPath && (
                <div className="mt-0.5 truncate font-mono text-[10px] opacity-85">{lastResult.outputPath}</div>
              )}
            </div>
            {lastResult.journalPath && (
              <Button size="sm" variant="outline" className="h-7 gap-1 text-[11px]" disabled={undoing} onClick={() => void handleUndo()}>
                {undoing ? <Loader2 className="size-3 animate-spin" /> : <Undo2 className="size-3" />}
                {tr("Undo", "Desfazer")}
              </Button>
            )}
          </div>
        )}

        <Separator />

        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
            <ShieldAlert className="size-3.5 text-amber-500" />
            {mode === "preset" && activePreset
              ? `${activePreset.name} → ${targetCount} ${tr("player(s)", "jogador(es)")}`
              : `${customRules.length} ${tr("rule(s)", "regra(s)")} → ${targetCount} ${tr("player(s)", "jogador(es)")}`}
          </div>
          <Button
            type="button"
            size="sm"
            disabled={
              applying ||
              !savePath ||
              targetCount === 0 ||
              (mode === "preset" && !selectedPresetId) ||
              (mode === "custom" && customRules.length === 0) ||
              (isBorrowedLayout && !allowBorrowed)
            }
            onClick={() => void handleApply()}
            className="gap-1.5"
          >
            {applying ? <Loader2 className="size-3.5 animate-spin" /> : <Sparkles className="size-3.5" />}
            {tr("Apply Bulk Edit Copy", "Aplicar Cópia em Lote")}
          </Button>
        </div>
      </CardContent>
    </Card>
  );
}
