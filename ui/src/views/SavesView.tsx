import * as React from "react";
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Clock,
  Database,
  Download,
  FolderOpen,
  HardDrive,
  Loader2,
  Plus,
  RefreshCw,
  RotateCcw,
  Scissors,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import {
  clubBadgeUrl,
  ipc,
  type CatalogPruneResultDto,
  type SaveBackupDto,
  type SaveEditJournalDto,
  type SaveItemDto,
} from "@/lib/ipc";
import {
  formatBytes,
  formatGameDate,
  formatRelativeTime,
  initialsFor,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";

function SaveCrest({
  uniqueId,
  name,
}: {
  uniqueId: number | null | undefined;
  name: string;
}) {
  const [failed, setFailed] = React.useState(false);
  React.useEffect(() => { setFailed(false); }, [uniqueId]);
  const url = failed ? null : clubBadgeUrl(uniqueId);
  if (url) {
    return (
      <img
        src={url}
        alt={name}
        onError={() => setFailed(true)}
        className="size-9 shrink-0 rounded-lg border border-border/70 bg-[var(--bg-elevated)] object-contain p-0.5"
      />
    );
  }
  return (
    <div className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-emerald-500/25 bg-emerald-500/10 text-xs font-semibold text-emerald-700 dark:text-emerald-300">
      {initialsFor(name)}
    </div>
  );
}

export default function SavesView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const saves = useAppStore((s) => s.saves);
  const careers = useAppStore((s) => s.careers);
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const snapshotCount = useAppStore((s) => s.snapshotCount);
  const importProgress = useAppStore((s) => s.importProgress);
  const preferences = useAppStore((s) => s.preferences);
  const selectSave = useAppStore((s) => s.selectSave);
  const refreshSaves = useAppStore((s) => s.refreshSaves);
  const chooseSaveFolder = useAppStore((s) => s.chooseSaveFolder);
  const startImport = useAppStore((s) => s.startImport);

  const [refreshing, setRefreshing] = React.useState(false);
  const [backups, setBackups] = React.useState<SaveBackupDto[]>([]);
  const [backupsLoading, setBackupsLoading] = React.useState(false);
  const [backupLabel, setBackupLabel] = React.useState("");
  const [creatingBackup, setCreatingBackup] = React.useState(false);
  const [restoreTarget, setRestoreTarget] = React.useState<SaveBackupDto | null>(null);
  const [restoring, setRestoring] = React.useState(false);

  const [keepPerCareer, setKeepPerCareer] = React.useState(3);
  const [pruning, setPruning] = React.useState(false);
  const [prunePreview, setPrunePreview] = React.useState<CatalogPruneResultDto | null>(null);
  const [lastPrune, setLastPrune] = React.useState<CatalogPruneResultDto | null>(null);
  const [journals, setJournals] = React.useState<SaveEditJournalDto[]>([]);
  const [undoingPath, setUndoingPath] = React.useState<string | null>(null);

  const [trashConfirmText, setTrashConfirmText] = React.useState("");
  const [trashing, setTrashing] = React.useState(false);

  const loadBackups = React.useCallback(async (savePath: string | null) => {
    if (!savePath) {
      setBackups([]);
      return;
    }
    setBackupsLoading(true);
    try {
      const list = await ipc.saveBackupsList(savePath);
      setBackups(list);
    } catch (err) {
      toast.error(`${L("Failed to load backups", "Erro ao carregar backups")}: ${String(err)}`);
    } finally {
      setBackupsLoading(false);
    }
  }, []);

  const loadJournals = React.useCallback(async (savePath: string | null) => {
    try {
      const list = await ipc.saveEditJournalsList(savePath);
      setJournals(list);
    } catch {
      setJournals([]);
    }
  }, []);

  React.useEffect(() => {
    setTrashConfirmText("");
    void loadBackups(activeSavePath);
    void loadJournals(activeSavePath);
  }, [activeSavePath, loadBackups, loadJournals]);

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await refreshSaves();
      await loadBackups(activeSavePath);
    } finally {
      setRefreshing(false);
    }
  };

  const handleCreateBackup = async () => {
    if (!activeSave) return;
    setCreatingBackup(true);
    try {
      const created = await ipc.saveBackupCreate(
        activeSave.path,
        backupLabel.trim() || undefined
      );
      setBackupLabel("");
      setBackups((prev) => [created, ...prev]);
      toast.success(L("Backup created", "Backup criado com sucesso"));
    } catch (err) {
      toast.error(`${L("Backup failed", "Erro ao criar backup")}: ${String(err)}`);
    } finally {
      setCreatingBackup(false);
    }
  };

  const handleRestoreConfirm = async (force = false) => {
    if (!activeSave || !restoreTarget) return;
    setRestoring(true);
    try {
      await ipc.saveBackupRestore(activeSave.path, restoreTarget.path, force);
      toast.success(L("Backup restored", "Backup restaurado com sucesso"));
      setRestoreTarget(null);
      await refreshSaves();
    } catch (err) {
      const msg = String(err);
      if (!force && (msg.toLowerCase().includes("older") || msg.toLowerCase().includes("force"))) {
        const ok = window.confirm(
          L(
            `This backup has an earlier in-game date than the active save. Force restore anyway?\n\n${msg}`,
            `Este backup tem uma data de jogo anterior à gravação ativa. Forçar restauro mesmo assim?\n\n${msg}`
          )
        );
        if (ok) {
          setRestoring(false);
          await handleRestoreConfirm(true);
          return;
        }
      }
      toast.error(`${L("Restore failed", "Erro ao restaurar backup")}: ${msg}`);
    } finally {
      setRestoring(false);
    }
  };

  const handlePreviewPrune = async () => {
    const keep = Math.max(1, Math.min(50, Math.floor(keepPerCareer) || 3));
    setPruning(true);
    try {
      const res = await ipc.catalogPrune(keep, true);
      setPrunePreview(res);
    } catch (err) {
      toast.error(`${L("Prune preview failed", "Erro ao pré-visualizar limpeza")}: ${String(err)}`);
    } finally {
      setPruning(false);
    }
  };

  const handlePruneCatalog = async () => {
    const keep = Math.max(1, Math.min(50, Math.floor(keepPerCareer) || 3));
    setPruning(true);
    try {
      const res = await ipc.catalogPrune(keep, false);
      setPrunePreview(null);
      setLastPrune(res);
      toast.success(
        isPt
          ? `${res.removedSnapshots} snapshot(s) removidos (${formatBytes(res.reclaimedBytes)} libertados).`
          : `Removed ${res.removedSnapshots} snapshot(s) (${formatBytes(res.reclaimedBytes)} reclaimed).`
      );
      await refreshSaves();
    } catch (err) {
      toast.error(`${L("Prune failed", "Erro ao limpar catálogo")}: ${String(err)}`);
    } finally {
      setPruning(false);
    }
  };

  const handleUndoJournal = async (journal: SaveEditJournalDto) => {
    setUndoingPath(journal.path);
    try {
      const res = await ipc.saveEditJournalUndo(journal.path);
      toast.success(
        isPt
          ? `Anuladas ${res.restoredFields} alterações em ${res.outputPath}`
          : `Reverted ${res.restoredFields} field(s) in ${res.outputPath}`
      );
      await loadJournals(activeSavePath);
      await refreshSaves();
    } catch (err) {
      toast.error(`${L("Undo failed", "Erro ao anular edição")}: ${String(err)}`);
    } finally {
      setUndoingPath(null);
    }
  };

  const handleMoveToTrash = async () => {
    if (!activeSave) return;
    if (trashConfirmText.trim() !== activeSave.fileName) return;
    setTrashing(true);
    try {
      const res = await ipc.saveRemoveToTrash(activeSave.path);
      if (res.removed) {
        toast.success(
          isPt
            ? `${activeSave.fileName} movido para o lixo.`
            : `Moved ${activeSave.fileName} to trash.`
        );
        setTrashConfirmText("");
        await refreshSaves();
      }
    } catch (err) {
      toast.error(`${L("Failed to move save to trash", "Erro ao mover para o lixo")}: ${String(err)}`);
    } finally {
      setTrashing(false);
    }
  };

  const renderImportBadge = (save: SaveItemDto) => {
    if (save.snapshotId == null) {
      return (
        <Badge variant="outline" className="border-zinc-500/40 text-[10px] text-muted-foreground">
          {t("saves.notImported")}
        </Badge>
      );
    }
    if (save.isStale) {
      return (
        <Badge
          variant="outline"
          className="border-amber-500/40 bg-amber-500/10 text-[10px] text-amber-700 dark:text-amber-300"
        >
          <Clock className="size-2.5" />
          {t("saves.stale")}
        </Badge>
      );
    }
    return (
      <Badge
        variant="outline"
        className="border-emerald-500/40 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300"
      >
        <CheckCircle2 className="size-2.5" />
        {t("saves.upToDate")}
      </Badge>
    );
  };

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-4 p-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-foreground">
            {t("view.saves")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Manage Football Manager careers, snapshot imports, safety backups, and local catalog maintenance.",
              "Gere carreiras do Football Manager, importações de snapshots, backups de segurança e manutenção do catálogo."
            )}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => void chooseSaveFolder()}>
            <FolderOpen className="size-3.5" />
            {t("saves.chooseFolder")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => void handleRefresh()}
            disabled={refreshing}
          >
            <RefreshCw className={cn("size-3.5", refreshing && "animate-spin")} />
            {t("saves.refresh")}
          </Button>
        </div>
      </div>

      {/* Active Save Spotlight */}
      {activeSave ? (
        <Card className="border-emerald-500/25 bg-[var(--bg-surface)]">
          <CardHeader className="pb-2">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="flex items-start gap-3">
                <SaveCrest uniqueId={activeSave.clubUniqueId} name={activeSave.clubName} />
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <CardTitle className="text-sm font-semibold">
                      {activeSave.careerName}
                    </CardTitle>
                    {renderImportBadge(activeSave)}
                    {activeSave.isLastPlayed && (
                      <Badge variant="secondary" className="text-[10px]">
                        {t("saves.lastPlayed")}
                      </Badge>
                    )}
                  </div>
                  <CardDescription className="mt-0.5 text-xs">
                    {activeSave.clubName} · {activeSave.managerName} · {activeSave.gameVersion}
                  </CardDescription>
                </div>
              </div>
              <Button
                size="sm"
                onClick={() => void startImport(activeSave.path)}
                disabled={importProgress != null}
              >
                {importProgress ? (
                  <Loader2 className="size-3.5 animate-spin" />
                ) : (
                  <Download className="size-3.5" />
                )}
                {activeSave.snapshotId == null
                  ? t("saves.import")
                  : L("Import / Update Save", "Importar / Atualizar Gravação")}
              </Button>
            </div>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            <div className="grid grid-cols-2 gap-3 rounded-lg border border-border/70 bg-[var(--bg-canvas)] p-3 text-xs sm:grid-cols-4">
              <div>
                <div className="text-[11px] text-muted-foreground">
                  {L("In-Game Date", "Data no Jogo")}
                </div>
                <div className="font-medium tabular-nums text-foreground">
                  {formatGameDate(activeSave.gameDate, preferences.dateStyle)}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-muted-foreground">
                  {L("Disk Size", "Tamanho em Disco")}
                </div>
                <div className="font-medium tabular-nums text-foreground">
                  {formatBytes(activeSave.sizeBytes)}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-muted-foreground">
                  {L("Snapshot", "Snapshot")}
                </div>
                <div className="font-medium tabular-nums text-foreground">
                  {activeSave.snapshotId != null ? `#${activeSave.snapshotId}` : "—"}
                </div>
              </div>
              <div>
                <div className="text-[11px] text-muted-foreground">
                  {L("Last Imported", "Última Importação")}
                </div>
                <div className="font-medium tabular-nums text-foreground">
                  {activeSave.importedAt
                    ? formatRelativeTime(activeSave.importedAt, lang)
                    : "—"}
                </div>
              </div>
            </div>

            <div className="truncate font-mono text-[11px] text-muted-foreground">
              {activeSave.path}
            </div>

            {importProgress && importProgress.savePath === activeSave.path && (
              <div className="flex flex-col gap-1.5 rounded-lg border border-emerald-500/30 bg-emerald-500/5 p-2.5 text-xs">
                <div className="flex items-center justify-between">
                  <span className="text-emerald-700 dark:text-emerald-300">
                    {importProgress.tableName
                      ? `${t("saves.importing")} (${importProgress.tableName})`
                      : t("saves.importing")}
                  </span>
                  <span className="font-semibold tabular-nums text-emerald-700 dark:text-emerald-300">
                    {importProgress.percent}%
                  </span>
                </div>
                <Progress value={importProgress.percent} />
              </div>
            )}
          </CardContent>
        </Card>
      ) : (
        <Card className="bg-[var(--bg-surface)]">
          <CardContent className="flex flex-col items-center justify-center gap-2 py-8 text-center text-xs text-muted-foreground">
            <HardDrive className="size-8 opacity-40" />
            <p>{L("No Football Manager saves found yet.", "Ainda não foram encontradas gravações do Football Manager.")}</p>
            <Button size="sm" variant="outline" onClick={() => void chooseSaveFolder()}>
              <FolderOpen className="size-3.5" />
              {t("saves.chooseFolder")}
            </Button>
          </CardContent>
        </Card>
      )}

      {/* Main 2-column layout: Careers list + Backups & Maintenance */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-[1.25fr_1fr]">
        {/* Grouped Careers & Saves */}
        <Card className="bg-[var(--bg-surface)]">
          <CardHeader className="pb-2">
            <div className="flex items-center justify-between">
              <CardTitle className="text-sm">{t("saves.careers")}</CardTitle>
              <Badge variant="outline" className="tabular-nums text-[11px]">
                {t("saves.count", { count: saves.length })}
              </Badge>
            </div>
            <CardDescription className="text-xs">
              {L(
                "Grouped by career. Click any save to activate it or trigger an import.",
                "Agrupadas por carreira. Clica numa gravação para a ativar ou importar."
              )}
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            {careers.length === 0 ? (
              <p className="py-6 text-center text-xs text-muted-foreground">
                {L("No careers detected.", "Nenhuma carreira detetada.")}
              </p>
            ) : (
              careers.map((career) => (
                <div
                  key={career.careerKey}
                  className="rounded-xl border border-border/80 bg-[var(--bg-canvas)] p-3"
                >
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-2.5">
                      <SaveCrest uniqueId={career.clubUniqueId} name={career.clubName} />
                      <div className="min-w-0">
                        <div className="truncate text-xs font-semibold text-foreground">
                          {career.careerName}
                        </div>
                        <div className="truncate text-[11px] tabular-nums text-muted-foreground">
                          {career.clubName} ·{" "}
                          {formatGameDate(career.latestGameDate, preferences.dateStyle)}
                        </div>
                      </div>
                    </div>
                    <Badge variant="secondary" className="tabular-nums text-[10px]">
                      {t("saves.count", { count: career.saves.length })}
                    </Badge>
                  </div>

                  <div className="flex flex-col gap-1.5">
                    {career.saves.map((s) => {
                      const isActive = s.path === activeSavePath;
                      return (
                        <div
                          key={s.id}
                          role="button"
                          tabIndex={0}
                          onClick={() => selectSave(s.path)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              selectSave(s.path);
                            }
                          }}
                          className={cn(
                            "flex cursor-pointer flex-wrap items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-xs transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-500/70",
                            isActive
                              ? "border-emerald-500/45 bg-emerald-500/10"
                              : "border-border/50 bg-[var(--bg-surface)] hover:bg-muted/40"
                          )}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="truncate font-medium text-foreground">
                                {s.fileName}
                              </span>
                              {renderImportBadge(s)}
                            </div>
                            <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] tabular-nums text-muted-foreground">
                              <span>{formatGameDate(s.gameDate, preferences.dateStyle)}</span>
                              <span>·</span>
                              <span>{formatBytes(s.sizeBytes)}</span>
                              <span>·</span>
                              <span>{formatRelativeTime(s.modifiedAt, lang)}</span>
                            </div>
                          </div>
                          <Button
                            size="xs"
                            variant={s.snapshotId == null || s.isStale ? "default" : "outline"}
                            onClick={(e) => {
                              e.stopPropagation();
                              selectSave(s.path);
                              void startImport(s.path);
                            }}
                            disabled={importProgress != null}
                          >
                            <Download className="size-3" />
                            {s.snapshotId == null ? L("Import", "Importar") : L("Update", "Atualizar")}
                          </Button>
                        </div>
                      );
                    })}
                  </div>
                </div>
              ))
            )}
          </CardContent>
        </Card>

        {/* Right Column: Backups + Catalog Maintenance */}
        <div className="flex flex-col gap-4">
          {/* Backups Card */}
          <Card className="bg-[var(--bg-surface)]">
            <CardHeader className="pb-2">
              <CardTitle className="flex items-center gap-1.5 text-sm">
                <Archive className="size-4 text-sky-400" />
                {L("Save Backups", "Backups da Gravação")}
              </CardTitle>
              <CardDescription className="text-xs">
                {activeSave
                  ? L(
                      `Point-in-time copies for ${activeSave.fileName}.`,
                      `Cópias de segurança para ${activeSave.fileName}.`
                    )
                  : L("Select a save to manage its backups.", "Seleciona uma gravação para gerir backups.")}
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-3">
              <div className="flex items-center gap-2">
                <Input
                  value={backupLabel}
                  onChange={(e) => setBackupLabel(e.target.value)}
                  placeholder={L("Optional backup label (e.g. Pre-final)", "Etiqueta opcional (ex: Pré-final)")}
                  disabled={!activeSave || creatingBackup}
                  className="h-8 text-xs"
                />
                <Button
                  size="sm"
                  onClick={() => void handleCreateBackup()}
                  disabled={!activeSave || creatingBackup}
                >
                  {creatingBackup ? (
                    <Loader2 className="size-3.5 animate-spin" />
                  ) : (
                    <Plus className="size-3.5" />
                  )}
                  {L("Create Backup", "Criar Backup")}
                </Button>
              </div>

              {backupsLoading ? (
                <div className="flex items-center justify-center gap-2 py-6 text-xs text-muted-foreground">
                  <Loader2 className="size-4 animate-spin text-sky-400" />
                  <span>{L("Loading backups...", "A carregar backups...")}</span>
                </div>
              ) : backups.length === 0 ? (
                <div className="rounded-lg border border-dashed border-border py-5 text-center text-xs text-muted-foreground">
                  {L("No backups recorded for this save.", "Sem backups registados para esta gravação.")}
                </div>
              ) : (
                <div className="flex max-h-64 flex-col gap-1.5 overflow-y-auto pr-0.5">
                  {backups.map((b) => (
                    <div
                      key={b.id}
                      className="flex items-center justify-between gap-2 rounded-lg border border-border/60 bg-[var(--bg-canvas)] px-2.5 py-2 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <span className="truncate font-medium text-foreground">
                            {b.label || b.fileName}
                          </span>
                          {b.label && (
                            <Badge variant="outline" className="text-[10px]">
                              {b.fileName}
                            </Badge>
                          )}
                        </div>
                        <div className="mt-0.5 flex items-center gap-2 text-[11px] tabular-nums text-muted-foreground">
                          <span>{formatRelativeTime(b.createdAt, lang)}</span>
                          <span>·</span>
                          <span>{formatBytes(b.sizeBytes)}</span>
                        </div>
                      </div>
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => setRestoreTarget(b)}
                      >
                        <RotateCcw className="size-3" />
                        {L("Restore", "Restaurar")}
                      </Button>
                    </div>
                  ))}
                </div>
              )}
            </CardContent>
          </Card>

          {/* Catalog Maintenance Card */}
          <Card className="bg-[var(--bg-surface)]">
            <CardHeader className="pb-2">
              <CardTitle className="flex items-center gap-1.5 text-sm">
                <Database className="size-4 text-emerald-400" />
                {L("Catalog Maintenance", "Manutenção do Catálogo")}
              </CardTitle>
              <CardDescription className="text-xs">
                {L(
                  `Currently indexing ${snapshotCount} snapshot(s) in local SQLite catalog.`,
                  `Atualmente com ${snapshotCount} snapshot(s) indexados no catálogo SQLite local.`
                )}
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              {/* Prune Snapshots */}
              <div className="flex flex-col gap-2">
                <div className="text-xs font-medium text-foreground">
                  {L("Prune Old Snapshots", "Limpar Snapshots Antigos")}
                </div>
                <p className="text-[11px] text-muted-foreground">
                  {L(
                    "Keep only the newest N imported snapshots per career to reclaim disk space.",
                    "Mantém apenas os N snapshots mais recentes por carreira para libertar espaço em disco."
                  )}
                </p>
                <div className="flex items-center gap-2">
                  <span className="text-xs text-muted-foreground">
                    {L("Keep newest", "Manter últimos")}
                  </span>
                  <Input
                    type="number"
                    min={1}
                    max={50}
                    value={keepPerCareer}
                    onChange={(e) => setKeepPerCareer(Number(e.target.value))}
                    className="h-8 w-20 text-center tabular-nums text-xs"
                  />
                  <span className="text-xs text-muted-foreground">
                    {L("per career", "por carreira")}
                  </span>
                  <div className="ml-auto flex items-center gap-1.5">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handlePreviewPrune()}
                      disabled={pruning}
                    >
                      {L("Preview", "Pré-visualizar")}
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => void handlePruneCatalog()}
                      disabled={pruning}
                    >
                      {pruning ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Scissors className="size-3.5" />
                      )}
                      {L("Prune Snapshots", "Limpar Snapshots")}
                    </Button>
                  </div>
                </div>
                {prunePreview && (
                  <div className="rounded-md border border-sky-500/25 bg-sky-500/10 px-2.5 py-1.5 text-[11px] tabular-nums text-sky-700 dark:text-sky-300">
                    {isPt
                      ? `Pré-visualização: seriam removidos ${prunePreview.removedSnapshots} snapshot(s) antigos.`
                      : `Dry run: ${prunePreview.removedSnapshots} older snapshot(s) would be removed.`}
                  </div>
                )}
                {lastPrune && (
                  <div className="rounded-md border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-1.5 text-[11px] tabular-nums text-emerald-700 dark:text-emerald-300">
                    {isPt
                      ? `Última limpeza: ${lastPrune.removedSnapshots} removidos · ${formatBytes(lastPrune.reclaimedBytes)} libertados`
                      : `Last prune: ${lastPrune.removedSnapshots} removed · ${formatBytes(lastPrune.reclaimedBytes)} reclaimed`}
                  </div>
                )}
              </div>

              <Separator />

              {/* Edit History & Undo Journals */}
              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-foreground">
                    {L("Save Edit History & Undo Journals", "Histórico de Edições & Journals de Anulação")}
                  </span>
                  <Badge variant="secondary" className="text-[10px] tabular-nums">
                    {journals.length}
                  </Badge>
                </div>
                {journals.length === 0 ? (
                  <div className="rounded-md border border-border/60 bg-[var(--bg-canvas)] px-2.5 py-2 text-[11px] text-muted-foreground">
                    {L(
                      "No save-edit journals recorded yet. Applying player or squad edits creates a reversible journal here.",
                      "Ainda não existem journals de edição. Aplicar edições de jogadores ou plantel cria aqui um registo reversível."
                    )}
                  </div>
                ) : (
                  <div className="flex max-h-40 flex-col gap-1.5 overflow-y-auto scrollbar-thin">
                    {journals.map((j) => (
                      <div
                        key={j.path}
                        className="flex items-center justify-between gap-2 rounded-md border border-border/60 bg-[var(--bg-canvas)] px-2.5 py-1.5 text-xs"
                      >
                        <div className="min-w-0">
                          <div className="truncate font-medium text-foreground">{j.saveName}</div>
                          <div className="text-[10px] tabular-nums text-muted-foreground">
                            {j.edits} {L("edit(s)", "edição(ões)")} · {formatRelativeTime(j.modifiedAt, lang)}
                          </div>
                        </div>
                        <Button
                          size="xs"
                          variant="outline"
                          disabled={undoingPath != null}
                          onClick={() => void handleUndoJournal(j)}
                        >
                          {undoingPath === j.path ? (
                            <Loader2 className="size-3 animate-spin" />
                          ) : (
                            <RotateCcw className="size-3" />
                          )}
                          {L("Undo", "Anular")}
                        </Button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <Separator />

              {/* Move Save to Trash — Inline path-named confirmation */}
              <div className="flex flex-col gap-2 rounded-lg border border-rose-500/30 bg-rose-500/5 p-3">
                <div className="flex items-center gap-1.5 text-xs font-semibold text-rose-700 dark:text-rose-300">
                  <AlertTriangle className="size-3.5" />
                  {L("Move Active Save to Trash", "Mover Gravação Ativa para o Lixo")}
                </div>
                {activeSave ? (
                  <>
                    <p className="text-[11px] text-muted-foreground">
                      {L(
                        "Moves the `.fm` file on disk to the OS Trash. Type the exact filename below to confirm:",
                        "Move o ficheiro `.fm` em disco para o Lixo do sistema. Escreve o nome exato do ficheiro abaixo para confirmar:"
                      )}
                    </p>
                    <div className="rounded border border-rose-500/20 bg-[var(--bg-canvas)] px-2 py-1.5 font-mono text-[11px] break-all text-rose-800 dark:text-rose-200">
                      {activeSave.path}
                    </div>
                    <div className="flex items-center gap-2">
                      <Input
                        value={trashConfirmText}
                        onChange={(e) => setTrashConfirmText(e.target.value)}
                        placeholder={activeSave.fileName}
                        className="h-8 font-mono text-xs"
                      />
                      <Button
                        size="sm"
                        variant="destructive"
                        disabled={trashConfirmText.trim() !== activeSave.fileName || trashing}
                        onClick={() => void handleMoveToTrash()}
                      >
                        {trashing ? (
                          <Loader2 className="size-3.5 animate-spin" />
                        ) : (
                          <Trash2 className="size-3.5" />
                        )}
                        {L("Move to Trash", "Mover para Lixo")}
                      </Button>
                    </div>
                  </>
                ) : (
                  <p className="text-[11px] text-muted-foreground">
                    {L("No active save selected.", "Nenhuma gravação ativa selecionada.")}
                  </p>
                )}
              </div>
            </CardContent>
          </Card>
        </div>
      </div>

      {/* Restore Backup Confirmation Dialog */}
      <Dialog
        open={restoreTarget != null}
        onOpenChange={(open) => {
          if (!open) setRestoreTarget(null);
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{L("Restore Save Backup?", "Restaurar Backup?")}</DialogTitle>
            <DialogDescription className="text-xs">
              {restoreTarget && activeSave
                ? isPt
                  ? `Isto vai substituir ${activeSave.fileName} pela cópia de backup "${restoreTarget.label || restoreTarget.fileName}" (${formatBytes(restoreTarget.sizeBytes)}).`
                  : `This will overwrite ${activeSave.fileName} with backup "${restoreTarget.label || restoreTarget.fileName}" (${formatBytes(restoreTarget.sizeBytes)}).`
                : ""}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" size="sm" onClick={() => setRestoreTarget(null)}>
              {L("Cancel", "Cancelar")}
            </Button>
            <Button
              variant="default"
              size="sm"
              disabled={restoring}
              onClick={() => void handleRestoreConfirm()}
            >
              {restoring ? (
                <Loader2 className="size-3.5 animate-spin" />
              ) : (
                <RotateCcw className="size-3.5" />
              )}
              {L("Confirm Restore", "Confirmar Restauro")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
