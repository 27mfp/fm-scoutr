import * as React from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Eye,
  Loader2,
  Minus,
  Plus,
  RotateCcw,
  Save,
  Search,
  Undo2,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Separator } from "@/components/ui/separator";
import { ipc, type PlayerEditFieldDto } from "@/lib/ipc";
import { formatMoney, formatWage } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage } from "@/stores/appStore";

interface PlayerEditPanelProps {
  snapshotId: number;
  uid: number;
  playerName: string;
  onApplied?: () => void;
}

export function PlayerEditPanel({
  snapshotId,
  uid,
  playerName,
  onApplied,
}: PlayerEditPanelProps) {
  const lang = useLanguage();
  const isPt = lang === "pt";
  const tr = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const preferences = useAppStore((s) => s.preferences);
  const refreshSaves = useAppStore((s) => s.refreshSaves);

  const [fields, setFields] = React.useState<PlayerEditFieldDto[]>([]);
  const [staged, setStaged] = React.useState<Record<string, number>>({});
  const [loading, setLoading] = React.useState(false);
  const [search, setSearch] = React.useState("");
  const [activeGroup, setActiveGroup] = React.useState<string>("all");
  const [previewOpen, setPreviewOpen] = React.useState(false);
  const [allowBorrowed, setAllowBorrowed] = React.useState(false);
  const [applying, setApplying] = React.useState(false);
  const [lastOutcome, setLastOutcome] = React.useState<{
    outputPath?: string;
    journalPath?: string;
    edits: number;
  } | null>(null);
  const [undoing, setUndoing] = React.useState(false);

  const isBorrowedLayout = Boolean(activeSave && activeSave.knownBuild === false);

  React.useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setPreviewOpen(false);
    setLastOutcome(null);
    setAllowBorrowed(false);
    ipc
      .playerEditFields(snapshotId, uid)
      .then((list) => {
        if (cancelled) return;
        setFields(list);
        const init: Record<string, number> = {};
        for (const f of list) init[f.key] = f.original;
        setStaged(init);
      })
      .catch((err) => {
        if (!cancelled) {
          toast.error(`${tr("Could not load writable fields", "Erro ao carregar campos editáveis")}: ${String(err)}`);
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [snapshotId, uid]);

  const groups = React.useMemo(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const f of fields) {
      if (!seen.has(f.group)) {
        seen.add(f.group);
        out.push(f.group);
      }
    }
    return out;
  }, [fields]);

  const changedFields = React.useMemo(
    () => fields.filter((f) => (staged[f.key] ?? f.original) !== f.original),
    [fields, staged]
  );

  const visibleFields = React.useMemo(() => {
    const q = search.trim().toLowerCase();
    return fields.filter((f) => {
      if (activeGroup !== "all" && f.group !== activeGroup) return false;
      if (!q) return true;
      return (
        f.label.toLowerCase().includes(q) ||
        f.key.toLowerCase().includes(q) ||
        f.group.toLowerCase().includes(q)
      );
    });
  }, [fields, activeGroup, search]);

  const moneyOpts = React.useMemo(
    () => ({ currencyCode: preferences.currencyCode, scale: preferences.moneyScale }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const formatFieldVal = (f: PlayerEditFieldDto, v: number): string => {
    if (f.kind === "condition" || f.kind === "sharpness") return `${v} (${Math.round(v / 100)}%)`;
    if (f.kind === "money") return formatMoney(v, moneyOpts);
    if (f.kind === "wage") return formatWage(v, preferences.wagePeriod, moneyOpts);
    if (f.kind === "height") return `${v} cm`;
    if (f.kind === "attribute" || f.kind === "foot") return `${v}/20`;
    return String(v);
  };

  const setFieldValue = (f: PlayerEditFieldDto, next: number) => {
    const clamped = Math.max(f.min, Math.min(f.max, Math.round(next)));
    setStaged((prev) => ({ ...prev, [f.key]: clamped }));
    setPreviewOpen(false);
  };

  const resetAll = () => {
    const init: Record<string, number> = {};
    for (const f of fields) init[f.key] = f.original;
    setStaged(init);
    setPreviewOpen(false);
  };

  const handleApply = async () => {
    if (!activeSavePath || changedFields.length === 0 || applying) return;
    if (isBorrowedLayout && !allowBorrowed) {
      toast.error(
        tr(
          "Acknowledge the borrowed layout warning before writing an edited save copy.",
          "Confirma o aviso de layout emprestado antes de gravar uma cópia editada."
        )
      );
      return;
    }
    setApplying(true);
    try {
      const changes = changedFields.map((f) => ({
        field: f.key,
        value: staged[f.key] ?? f.original,
      }));
      const res = await ipc.playerEditApplyFields(
        activeSavePath,
        uid,
        changes,
        allowBorrowed
      );
      setLastOutcome({
        outputPath: res.outputPath ?? res.backupPath,
        journalPath: res.journalPath,
        edits: res.edits ?? changes.length,
      });
      setPreviewOpen(false);
      toast.success(
        tr(
          `Saved ${res.edits ?? changes.length} edit(s) for ${playerName} to a new .fm copy.`,
          `Gravadas ${res.edits ?? changes.length} edição(ões) para ${playerName} numa nova cópia .fm.`
        )
      );
      await refreshSaves();
      onApplied?.();
    } catch (err) {
      toast.error(`${tr("Save edit failed", "Falha ao aplicar edição")}: ${String(err)}`);
    } finally {
      setApplying(false);
    }
  };

  const handleUndo = async () => {
    if (!lastOutcome?.journalPath || undoing) return;
    setUndoing(true);
    try {
      const res = await ipc.saveEditJournalUndo(lastOutcome.journalPath);
      toast.success(
        tr(
          `Reverted ${res.restoredFields} edit(s) -> ${res.outputPath}`,
          `Revertidas ${res.restoredFields} edição(ões) -> ${res.outputPath}`
        )
      );
      setLastOutcome(null);
      await refreshSaves();
    } catch (err) {
      toast.error(`${tr("Undo failed", "Falha ao reverter")}: ${String(err)}`);
    } finally {
      setUndoing(false);
    }
  };

  if (loading) {
    return (
      <div className="flex h-32 items-center justify-center gap-2 text-xs text-muted-foreground">
        <Loader2 className="size-4 animate-spin" />
        {tr("Loading 63 fixed-width writable fields...", "A carregar os 63 campos editáveis...")}
      </div>
    );
  }

  return (
    <div className="space-y-3 rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3.5 text-xs">
      <div className="flex items-start justify-between gap-2 rounded-md border border-amber-500/35 bg-amber-500/10 p-2.5 text-amber-800 dark:text-amber-200">
        <div className="flex items-start gap-2">
          <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
          <div>
            <div className="font-semibold">
              {tr(
                `Safe Fixed-Width Save Editor (${fields.length} writable fields)`,
                `Editor Seguro de Gravação (${fields.length} campos editáveis)`
              )}
            </div>
            <p className="mt-0.5 text-[11px] opacity-85">
              {tr(
                "Never overwrites the original .fm save. Writes a stamped copy + reversible undo journal.",
                "Nunca sobrescreve o .fm original. Grava uma cópia datada + registo reversível de undo."
              )}
            </p>
          </div>
        </div>
        {changedFields.length > 0 && (
          <Badge variant="outline" className="shrink-0 border-amber-500/40 bg-amber-500/15 tabular-nums">
            {changedFields.length} {tr("staged", "alterados")}
          </Badge>
        )}
      </div>

      {/* Outcome + Instant Undo */}
      {lastOutcome && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-emerald-500/40 bg-emerald-500/10 p-2.5 text-emerald-800 dark:text-emerald-200">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 font-semibold">
              <CheckCircle2 className="size-3.5 shrink-0" />
              {tr(`Wrote ${lastOutcome.edits} field(s)`, `Gravado(s) ${lastOutcome.edits} campo(s)`)}
            </div>
            {lastOutcome.outputPath && (
              <div className="mt-0.5 truncate font-mono text-[10px] opacity-85">
                {lastOutcome.outputPath}
              </div>
            )}
          </div>
          {lastOutcome.journalPath && (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={undoing}
              onClick={() => void handleUndo()}
              className="h-7 gap-1 text-[11px]"
            >
              {undoing ? <Loader2 className="size-3 animate-spin" /> : <Undo2 className="size-3" />}
              {tr("Undo Edit", "Desfazer")}
            </Button>
          )}
        </div>
      )}

      {/* Search + Group Pills */}
      <div className="space-y-2">
        <div className="flex items-center gap-2">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute top-2 left-2.5 size-3.5 text-muted-foreground" />
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={tr("Filter 63 fields (e.g. passing, pace, CA, wage)...", "Filtrar 63 campos (ex.: passe, velocidade, CA, salário)...")}
              className="h-8 pl-8 text-xs"
            />
          </div>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={changedFields.length === 0}
            onClick={resetAll}
            className="h-8 gap-1 text-xs"
          >
            <RotateCcw className="size-3" />
            {tr("Reset All", "Repor Tudo")}
          </Button>
        </div>

        <div className="flex flex-wrap gap-1">
          <button
            type="button"
            onClick={() => setActiveGroup("all")}
            className={cn(
              "rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors",
              activeGroup === "all"
                ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                : "border-border/60 text-muted-foreground hover:text-foreground"
            )}
          >
            {tr("All", "Todos")} ({fields.length})
          </button>
          {groups.map((g) => (
            <button
              key={g}
              type="button"
              onClick={() => setActiveGroup(g)}
              className={cn(
                "rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors",
                activeGroup === g
                  ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : "border-border/60 text-muted-foreground hover:text-foreground"
              )}
            >
              {g}
            </button>
          ))}
        </div>
      </div>

      {/* Field Rows */}
      <div className="max-h-72 space-y-1.5 overflow-y-auto pr-1">
        {visibleFields.map((f) => {
          const val = staged[f.key] ?? f.original;
          const isChanged = val !== f.original;
          return (
            <div
              key={f.key}
              className={cn(
                "flex items-center justify-between gap-2 rounded-md border px-2.5 py-1.5",
                isChanged
                  ? "border-amber-500/45 bg-amber-500/10"
                  : "border-border/60 bg-[var(--bg-canvas)]"
              )}
            >
              <div className="min-w-0">
                <div className="truncate font-medium text-foreground">{f.label}</div>
                <div className="text-[10px] text-muted-foreground">
                  {f.group} · {tr("Orig", "Orig")}: {formatFieldVal(f, f.original)}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <Button
                  type="button"
                  size="icon"
                  variant="ghost"
                  className="size-6"
                  aria-label={`Decrease ${f.label}`}
                  onClick={() => setFieldValue(f, val - f.step)}
                >
                  <Minus className="size-3" />
                </Button>
                <Input
                  type="number"
                  min={f.min}
                  max={f.max}
                  step={f.step}
                  value={val}
                  onChange={(e) => {
                    const n = Number(e.target.value);
                    if (Number.isFinite(n)) setFieldValue(f, n);
                  }}
                  className="h-7 w-24 text-right font-mono text-xs tabular-nums"
                />
                <Button
                  type="button"
                  size="icon"
                  variant="ghost"
                  className="size-6"
                  aria-label={`Increase ${f.label}`}
                  onClick={() => setFieldValue(f, val + f.step)}
                >
                  <Plus className="size-3" />
                </Button>
                {isChanged && (
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="size-6 text-muted-foreground"
                    title={tr("Reset field", "Repor campo")}
                    onClick={() => setFieldValue(f, f.original)}
                  >
                    <RotateCcw className="size-3" />
                  </Button>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* Preview Diff Card (mandatory before Apply) */}
      {previewOpen && changedFields.length > 0 && (
        <div className="space-y-2 rounded-lg border border-emerald-500/35 bg-emerald-500/5 p-3">
          <div className="font-semibold text-emerald-700 dark:text-emerald-300">
            {tr("Preview Staged Changes", "Pré-visualização das Alterações")} ({changedFields.length})
          </div>
          <div className="max-h-36 space-y-1 overflow-y-auto font-mono text-[11px]">
            {changedFields.map((f) => (
              <div key={f.key} className="flex items-center justify-between gap-2">
                <span className="truncate text-muted-foreground">{f.label}</span>
                <span>
                  <span className="line-through opacity-60">{formatFieldVal(f, f.original)}</span>
                  {" → "}
                  <span className="font-semibold text-emerald-700 dark:text-emerald-300">
                    {formatFieldVal(f, staged[f.key] ?? f.original)}
                  </span>
                </span>
              </div>
            ))}
          </div>
          {isBorrowedLayout && (
            <label className="flex cursor-pointer items-center gap-2 rounded border border-amber-500/40 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-800 dark:text-amber-200">
              <input
                type="checkbox"
                checked={allowBorrowed}
                onChange={(e) => setAllowBorrowed(e.target.checked)}
              />
              <span>
                {tr(
                  "This save uses a borrowed layout. I acknowledge the risk and want to write an edited copy.",
                  "Esta gravação usa um layout emprestado. Reconheço o risco e quero gravar uma cópia editada."
                )}
              </span>
            </label>
          )}
        </div>
      )}

      <Separator />

      <div className="flex flex-wrap items-center justify-end gap-2">
        {!previewOpen ? (
          <Button
            type="button"
            size="sm"
            variant="secondary"
            disabled={changedFields.length === 0 || !activeSavePath}
            onClick={() => setPreviewOpen(true)}
            className="gap-1.5"
          >
            <Eye className="size-3.5" />
            {tr(`Preview ${changedFields.length} Change(s)`, `Pré-visualizar ${changedFields.length} Alteração(ões)`)}
          </Button>
        ) : (
          <>
            <Button type="button" size="sm" variant="outline" onClick={() => setPreviewOpen(false)}>
              {tr("Back", "Voltar")}
            </Button>
            <Button
              type="button"
              size="sm"
              disabled={applying || !activeSavePath || (isBorrowedLayout && !allowBorrowed)}
              onClick={() => void handleApply()}
              className="gap-1.5"
            >
              {applying ? <Loader2 className="size-3.5 animate-spin" /> : <Save className="size-3.5" />}
              {tr("Confirm & Write Edited Copy", "Confirmar e Gravar Cópia")}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
