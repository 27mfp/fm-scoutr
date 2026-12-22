import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bot,
  CheckCircle2,
  ExternalLink,
  FileJson,
  FolderOpen,
  FolderSearch,
  Image as ImageIcon,
  ImageOff,
  Loader2,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Wand2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import {
  ipc,
  playerPortraitUrl,
  type DiscoveredPackDto,
  type NewGenClubCoverageDto,
  type NewGenPlanDto,
  type NewGenRowDto,
  type NewGenScanDto,
  type NewGenTeamCoverageDto,
  type PlayerProfileDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  attrBadgeClass,
  formatGameDate,
  formatMoney,
  formatWage,
  initialsFor,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type FaceFilter = "all" | "has_face" | "no_face";
type SortKey = "name" | "age" | "ca" | "pa" | "intakeYear";

function NewGenAvatar({
  uniqueId,
  name,
  size = "sm",
}: {
  uniqueId: number | null | undefined;
  name: string;
  size?: "sm" | "lg";
}) {
  const [failed, setFailed] = React.useState(false);
  React.useEffect(() => {
    setFailed(false);
  }, [uniqueId]);
  const url = failed ? null : playerPortraitUrl(uniqueId);
  const dims = size === "lg" ? "size-12 text-sm rounded-xl" : "size-7 text-[10px] rounded-full";

  if (url) {
    return (
      <img
        src={url}
        alt={name}
        onError={() => setFailed(true)}
        className={cn(
          "shrink-0 border border-border/70 bg-[var(--bg-elevated)] object-cover",
          dims
        )}
      />
    );
  }

  return (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center border border-emerald-500/25 bg-emerald-500/10 font-semibold text-emerald-600 dark:text-emerald-300",
        dims
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

export default function NewGensView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const setView = useAppStore((s) => s.setView);

  const [activeTab, setActiveTab] = React.useState<"manager" | "explorer">("manager");

  // --- Facepack Manager (`fm_store::newgen`) state ---
  const [discoveredPacks, setDiscoveredPacks] = React.useState<DiscoveredPackDto[]>([]);
  const [discovering, setDiscovering] = React.useState(false);
  const [manifestPath, setManifestPath] = React.useState("");
  const [packPath, setPackPath] = React.useState("");
  const [isDiscoveredPack, setIsDiscoveredPack] = React.useState(false);
  const [scanData, setScanData] = React.useState<NewGenScanDto | null>(null);
  const [scanning, setScanning] = React.useState(false);
  const [scanOffset, setScanOffset] = React.useState(0);
  const [selectedClub, setSelectedClub] = React.useState<NewGenClubCoverageDto | null>(null);
  const [teamRows, setTeamRows] = React.useState<NewGenTeamCoverageDto[]>([]);
  const [teamLoading, setTeamLoading] = React.useState(false);
  const [stagedPlan, setStagedPlan] = React.useState<NewGenPlanDto | null>(null);
  const [planning, setPlanning] = React.useState(false);
  const [applying, setApplying] = React.useState(false);
  const [confirmSwitchCareer, setConfirmSwitchCareer] = React.useState(false);
  const [managerError, setManagerError] = React.useState<string | null>(null);

  // --- Explorer state ---
  const [search, setSearch] = React.useState("");
  const [debouncedSearch, setDebouncedSearch] = React.useState("");
  const [faceFilter, setFaceFilter] = React.useState<FaceFilter>("all");
  const [sortBy, setSortBy] = React.useState<SortKey>("pa");
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("desc");
  const [rows, setRows] = React.useState<NewGenRowDto[]>([]);
  const [total, setTotal] = React.useState(0);
  const [loading, setLoading] = React.useState(false);

  const [selectedUid, setSelectedUid] = React.useState<number | null>(null);
  const [profile, setProfile] = React.useState<PlayerProfileDto | null>(null);
  const [profileLoading, setProfileLoading] = React.useState(false);

  const parentRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    const id = window.setTimeout(() => setDebouncedSearch(search.trim()), 180);
    return () => window.clearTimeout(id);
  }, [search]);

  const discoverPacks = React.useCallback(async () => {
    setDiscovering(true);
    try {
      const packs = await ipc.newgenDiscoverPacks();
      setDiscoveredPacks(packs);
    } catch (err) {
      toast.error(`${L("Pack discovery failed", "Falha na deteção de packs")}: ${String(err)}`);
    } finally {
      setDiscovering(false);
    }
  }, [isPt]);

  React.useEffect(() => {
    void discoverPacks();
  }, [discoverPacks]);

  const runScan = React.useCallback(
    async (offset = 0) => {
      if (activeSnapshotId == null || !packPath.trim() || !manifestPath.trim()) {
        setScanData(null);
        return;
      }
      setScanning(true);
      setManagerError(null);
      try {
        const res = await ipc.newgenScan(
          activeSnapshotId,
          packPath.trim(),
          manifestPath.trim(),
          offset,
          50
        );
        setScanData(res);
        setScanOffset(offset);
      } catch (err) {
        const msg = String(err);
        setManagerError(msg);
        setScanData(null);
      } finally {
        setScanning(false);
      }
    },
    [activeSnapshotId, packPath, manifestPath]
  );

  React.useEffect(() => {
    if (activeSnapshotId != null && packPath.trim() && manifestPath.trim()) {
      void runScan(0);
    }
  }, [activeSnapshotId, packPath, manifestPath, runScan]);

  const handlePickManifest = async () => {
    try {
      const chosen = await ipc.newgenChooseManifest();
      if (chosen) {
        setManifestPath(chosen);
        setStagedPlan(null);
      }
    } catch (err) {
      toast.error(String(err));
    }
  };

  const handlePickPack = async () => {
    try {
      const chosen = await ipc.newgenChoosePack();
      if (chosen) {
        setPackPath(chosen);
        setIsDiscoveredPack(false);
        setStagedPlan(null);
      }
    } catch (err) {
      toast.error(String(err));
    }
  };

  const handleSelectDiscovered = (pack: DiscoveredPackDto) => {
    setPackPath(pack.path);
    setIsDiscoveredPack(true);
    setStagedPlan(null);
    toast.info(
      L(
        `Selected detected pack (${pack.images.toLocaleString()} PNGs). Choose a verified manifest to scan or import.`,
        `Pack detetado selecionado (${pack.images.toLocaleString()} PNGs). Escolhe um manifesto verificado para analisar ou importar.`
      )
    );
  };

  const handlePlan = async (
    mutation: "import" | "import_discovered" | "assign_all" | "assign" | "sync" | "restore",
    opts?: { uniqueId?: number; face?: string; replace?: boolean }
  ) => {
    if (activeSnapshotId == null || !packPath.trim() || !manifestPath.trim()) {
      toast.error(
        L(
          "Select both a verified manifest JSON and a facepack folder first.",
          "Seleciona primeiro um manifesto JSON verificado e uma pasta de facepack."
        )
      );
      return;
    }
    setPlanning(true);
    setManagerError(null);
    setConfirmSwitchCareer(false);
    try {
      const plan = await ipc.newgenPlan({
        snapshotId: activeSnapshotId,
        packPath: packPath.trim(),
        manifestPath: manifestPath.trim(),
        mutation,
        uniqueId: opts?.uniqueId,
        face: opts?.face,
        replace: opts?.replace,
      });
      setStagedPlan(plan);
    } catch (err) {
      const msg = String(err);
      setManagerError(msg);
      toast.error(msg);
    } finally {
      setPlanning(false);
    }
  };

  const handleManualFacePick = async (uniqueId: number, hasExisting: boolean) => {
    if (!packPath.trim()) return;
    try {
      const rel = await ipc.newgenChooseFace(packPath.trim());
      if (!rel) return;
      await handlePlan("assign", { uniqueId, face: rel, replace: hasExisting });
    } catch (err) {
      toast.error(String(err));
    }
  };

  const handleApplyPlan = async () => {
    if (!stagedPlan) return;
    if (stagedPlan.switchCareer && !confirmSwitchCareer) {
      toast.error(
        L(
          "Confirm switching the active career in config.xml before applying.",
          "Confirma a troca de carreira ativa no config.xml antes de aplicar."
        )
      );
      return;
    }
    setApplying(true);
    setManagerError(null);
    try {
      const outcome = await ipc.newgenApply(
        stagedPlan.planId,
        stagedPlan.switchCareer ? true : undefined
      );
      setStagedPlan(null);
      setConfirmSwitchCareer(false);
      toast.success(
        outcome.restored
          ? L("Restored previous config.xml backup.", "Backup anterior do config.xml restaurado.")
          : L(
              `Applied NewGen ${outcome.mutation} (${outcome.changed} change(s)).`,
              `Aplicado NewGen ${outcome.mutation} (${outcome.changed} alteração(ões)).`
            )
      );
      await runScan(scanOffset);
      await fetchNewgens();
    } catch (err) {
      const msg = String(err);
      setManagerError(msg);
      toast.error(msg);
    } finally {
      setApplying(false);
    }
  };

  const handleInspectClub = async (club: NewGenClubCoverageDto) => {
    if (activeSnapshotId == null || !packPath.trim() || !manifestPath.trim()) return;
    setSelectedClub(club);
    setTeamLoading(true);
    try {
      const res = await ipc.newgenTeamRows(
        activeSnapshotId,
        packPath.trim(),
        manifestPath.trim(),
        club.clubUid
      );
      setTeamRows(res);
    } catch (err) {
      toast.error(String(err));
      setTeamRows([]);
    } finally {
      setTeamLoading(false);
    }
  };

  const handleRevealPack = async () => {
    if (!packPath.trim()) return;
    try {
      await ipc.newgenRevealPack(packPath.trim());
    } catch (err) {
      toast.error(String(err));
    }
  };

  // --- Explorer fetch ---
  const fetchNewgens = React.useCallback(async () => {
    if (activeSnapshotId == null) {
      setRows([]);
      setTotal(0);
      return;
    }
    setLoading(true);
    try {
      const res = await ipc.newgensRead(activeSnapshotId, debouncedSearch || undefined, 1000);
      setRows(res.rows);
      setTotal(res.total);
    } catch (err) {
      toast.error(`${L("Failed to load NewGens", "Erro ao carregar NewGens")}: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, [activeSnapshotId, debouncedSearch]);

  React.useEffect(() => {
    void fetchNewgens();
  }, [fetchNewgens]);

  const displayedRows = React.useMemo(() => {
    const q = debouncedSearch.toLowerCase();
    let list = rows;
    if (q) {
      list = list.filter(
        (r) =>
          r.name.toLowerCase().includes(q) ||
          r.clubName.toLowerCase().includes(q) ||
          r.nationality.toLowerCase().includes(q) ||
          r.position.toLowerCase().includes(q) ||
          (r.personality ?? "").toLowerCase().includes(q)
      );
    }
    if (faceFilter === "has_face") list = list.filter((r) => r.hasFace);
    if (faceFilter === "no_face") list = list.filter((r) => !r.hasFace);

    const dir = sortDir === "asc" ? 1 : -1;
    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "name":
          return a.name.localeCompare(b.name) * dir;
        case "age":
          return (a.age - b.age) * dir;
        case "ca":
          return ((a.ca ?? -1) - (b.ca ?? -1)) * dir;
        case "pa":
          return ((a.pa ?? -1) - (b.pa ?? -1)) * dir;
        case "intakeYear":
          return ((a.intakeYear ?? -1) - (b.intakeYear ?? -1)) * dir;
      }
    });
  }, [rows, debouncedSearch, faceFilter, sortBy, sortDir]);

  const stats = React.useMemo(() => {
    let withFace = 0;
    let withoutFace = 0;
    for (const r of rows) {
      if (r.hasFace) withFace++;
      else withoutFace++;
    }
    return { withFace, withoutFace };
  }, [rows]);

  const virtualizer = useVirtualizer({
    count: displayedRows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 48,
    overscan: 12,
  });

  React.useEffect(() => {
    if (selectedUid == null || activeSnapshotId == null) {
      setProfile(null);
      return;
    }
    let cancelled = false;
    setProfileLoading(true);
    ipc
      .playerProfileGet(activeSnapshotId, selectedUid)
      .then((dto) => {
        if (!cancelled) setProfile(dto);
      })
      .catch((err) => {
        if (!cancelled) {
          toast.error(`${L("Failed to load player profile", "Erro ao carregar perfil")}: ${String(err)}`);
        }
      })
      .finally(() => {
        if (!cancelled) setProfileLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedUid, activeSnapshotId]);

  const toggleSort = (key: SortKey) => {
    if (sortBy === key) setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    else {
      setSortBy(key);
      setSortDir(key === "name" ? "asc" : "desc");
    }
  };

  const renderSortIcon = (key: SortKey) => {
    if (sortBy !== key) return <ArrowUpDown className="size-3 opacity-40" />;
    return sortDir === "asc" ? (
      <ArrowUp className="size-3 text-emerald-500 dark:text-emerald-400" />
    ) : (
      <ArrowDown className="size-3 text-emerald-500 dark:text-emerald-400" />
    );
  };

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  if (!activeSave || activeSnapshotId == null) {
    return (
      <div className="flex h-full items-center justify-center p-6">
        <Card className="max-w-md border-border/70 bg-card/80">
          <CardHeader>
            <CardTitle className="flex items-center gap-2 text-base">
              <Sparkles className="size-4 text-emerald-500 dark:text-emerald-400" />
              {t("view.newgens")}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-3 text-sm text-muted-foreground">
            <p>
              {L(
                "Import a Football Manager save snapshot first to manage NewGen realistic facepacks and explore generated players.",
                "Importa primeiro um snapshot de uma gravação do Football Manager para gerir facepacks realistas de NewGens e explorar jogadores gerados."
              )}
            </p>
            <Button size="sm" onClick={() => setView("saves")}>
              {t("view.saves")}
            </Button>
          </CardContent>
        </Card>
      </div>
    );
  }

  const readyToPlan = Boolean(packPath.trim() && manifestPath.trim());

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-4 lg:p-6">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-lg font-semibold tracking-tight text-foreground">
            <Sparkles className="size-4 text-emerald-500 dark:text-emerald-400" />
            {t("view.newgens")}
          </h1>
          <p className="text-xs text-muted-foreground">
            {L(
              "Verified NewGen portrait management (fm_store::newgen) with SQLite persistence, preview-gated config.xml sync, and generated-player explorer.",
              "Gestão verificada de retratos NewGen (fm_store::newgen) com persistência SQLite, sincronização preview-first do config.xml e explorador de jogadores gerados."
            )}
          </p>
        </div>

        <Tabs
          value={activeTab}
          onValueChange={(v) => setActiveTab(v as "manager" | "explorer")}
        >
          <TabsList>
            <TabsTrigger value="manager" className="gap-1.5 text-xs">
              <Wand2 className="size-3.5" />
              {L("Facepack Manager", "Gestor de Facepacks")}
            </TabsTrigger>
            <TabsTrigger value="explorer" className="gap-1.5 text-xs">
              <Sparkles className="size-3.5" />
              {L("Generated Players", "Jogadores Gerados")} ({total.toLocaleString()})
            </TabsTrigger>
          </TabsList>
        </Tabs>
      </div>

      {activeTab === "manager" ? (
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto pr-1">
          {/* Setup & Discovery Row */}
          <Card className="border-border/70 bg-card/75">
            <CardContent className="space-y-3 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                  {L("1. Facepack & Verified Manifest", "1. Facepack e Manifesto Verificado")}
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  <Button
                    size="sm"
                    variant="outline"
                    className="h-7 gap-1.5 text-xs"
                    disabled={discovering}
                    onClick={() => void discoverPacks()}
                  >
                    {discovering ? <Loader2 className="size-3 animate-spin" /> : <FolderSearch className="size-3" />}
                    {L("Auto-Detect Packs", "Detetar Packs")}
                  </Button>
                  {packPath.trim() && (
                    <Button
                      size="sm"
                      variant="outline"
                      className="h-7 gap-1.5 text-xs"
                      onClick={() => void handleRevealPack()}
                    >
                      <FolderOpen className="size-3" />
                      {L("Reveal Folder", "Abrir Pasta")}
                    </Button>
                  )}
                </div>
              </div>

              {discoveredPacks.length > 0 && (
                <div className="flex flex-wrap items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/5 px-3 py-2 text-xs">
                  <span className="font-medium text-emerald-700 dark:text-emerald-300">
                    {L("Detected local NewGen pack(s):", "Pack(s) NewGen local(is) detetado(s):")}
                  </span>
                  {discoveredPacks.map((p) => (
                    <Button
                      key={p.path}
                      size="sm"
                      variant={packPath === p.path ? "default" : "outline"}
                      className="h-6 gap-1.5 px-2 text-[11px]"
                      onClick={() => handleSelectDiscovered(p)}
                    >
                      <ImageIcon className="size-3" />
                      {p.label} ({p.images.toLocaleString()} PNG)
                    </Button>
                  ))}
                </div>
              )}

              <div className="grid grid-cols-1 gap-2.5 lg:grid-cols-2">
                <div className="flex items-center gap-2">
                  <Input
                    value={packPath}
                    onChange={(e) => {
                      setPackPath(e.target.value);
                      setIsDiscoveredPack(false);
                      setStagedPlan(null);
                    }}
                    placeholder={L("Facepack folder path...", "Caminho da pasta de facepack...")}
                    className="h-8 text-xs font-mono"
                  />
                  <Button size="sm" variant="secondary" className="h-8 shrink-0 gap-1.5 text-xs" onClick={() => void handlePickPack()}>
                    <FolderOpen className="size-3.5" />
                    {L("Choose Pack", "Escolher Pack")}
                  </Button>
                </div>

                <div className="flex items-center gap-2">
                  <Input
                    value={manifestPath}
                    onChange={(e) => {
                      setManifestPath(e.target.value);
                      setStagedPlan(null);
                    }}
                    placeholder={L("Verified NewGen manifest (.json)...", "Manifesto NewGen verificado (.json)...")}
                    className="h-8 text-xs font-mono"
                  />
                  <Button size="sm" variant="secondary" className="h-8 shrink-0 gap-1.5 text-xs" onClick={() => void handlePickManifest()}>
                    <FileJson className="size-3.5" />
                    {L("Choose Manifest", "Escolher Manifesto")}
                  </Button>
                </div>
              </div>

              {/* Action Bar — all writes require Preview -> Confirm */}
              <div className="flex flex-wrap items-center gap-2 border-t border-border/50 pt-3">
                <Button
                  size="sm"
                  variant="outline"
                  className="h-8 gap-1.5 text-xs"
                  disabled={!readyToPlan || scanning}
                  onClick={() => void runScan(0)}
                >
                  <RefreshCw className={cn("size-3.5", scanning && "animate-spin")} />
                  {L("Scan Coverage", "Analisar Cobertura")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  className="h-8 gap-1.5 text-xs"
                  disabled={!readyToPlan || planning}
                  onClick={() => void handlePlan(isDiscoveredPack ? "import_discovered" : "import")}
                >
                  <ImageIcon className="size-3.5" />
                  {L("Preview Import Pool", "Pré-visualizar Importação")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  className="h-8 gap-1.5 text-xs"
                  disabled={!readyToPlan || planning}
                  onClick={() => void handlePlan("assign_all")}
                >
                  <Wand2 className="size-3.5" />
                  {L("Preview Auto-Assign All", "Pré-visualizar Atribuição Auto")}
                </Button>
                <Button
                  size="sm"
                  variant="default"
                  className="h-8 gap-1.5 text-xs"
                  disabled={!readyToPlan || planning}
                  onClick={() => void handlePlan("sync")}
                >
                  <CheckCircle2 className="size-3.5" />
                  {L("Preview config.xml Sync", "Pré-visualizar Sync config.xml")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  className="h-8 gap-1.5 text-xs text-muted-foreground"
                  disabled={!readyToPlan || planning}
                  onClick={() => void handlePlan("restore")}
                >
                  <RotateCcw className="size-3.5" />
                  {L("Preview Restore Backup", "Pré-visualizar Restauro")}
                </Button>
              </div>

              {managerError && (
                <div className="flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
                  <span className="break-words">{managerError}</span>
                </div>
              )}
            </CardContent>
          </Card>

          {/* Staged Plan Review Gate */}
          {stagedPlan && (
            <Card className="border-amber-500/40 bg-amber-500/5">
              <CardHeader className="pb-2">
                <CardTitle className="flex items-center justify-between text-sm">
                  <span className="flex items-center gap-2 text-amber-700 dark:text-amber-300">
                    <AlertTriangle className="size-4" />
                    {L(`Review Plan: ${stagedPlan.mutation}`, `Rever Plano: ${stagedPlan.mutation}`)}
                  </span>
                  <Button size="sm" variant="ghost" className="h-7 px-2" onClick={() => setStagedPlan(null)}>
                    <X className="size-3.5" />
                  </Button>
                </CardTitle>
              </CardHeader>
              <CardContent className="space-y-3 text-xs">
                <pre className="max-h-48 overflow-auto rounded-lg border border-border/60 bg-background/80 p-3 font-mono text-[11px]">
                  {JSON.stringify(stagedPlan.result, null, 2)}
                </pre>
                {stagedPlan.switchCareer && (
                  <label className="flex cursor-pointer items-center gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-amber-800 dark:text-amber-200">
                    <input
                      type="checkbox"
                      checked={confirmSwitchCareer}
                      onChange={(e) => setConfirmSwitchCareer(e.target.checked)}
                    />
                    <span>
                      {L(
                        "This pack currently serves another career. Confirm switching config.xml to this career.",
                        "Este pack está ativo noutra carreira. Confirma a troca do config.xml para esta carreira."
                      )}
                    </span>
                  </label>
                )}
                <div className="flex items-center justify-end gap-2">
                  <Button size="sm" variant="outline" onClick={() => setStagedPlan(null)}>
                    {L("Cancel", "Cancelar")}
                  </Button>
                  <Button
                    size="sm"
                    disabled={applying || (stagedPlan.switchCareer && !confirmSwitchCareer)}
                    onClick={() => void handleApplyPlan()}
                    className="gap-1.5"
                  >
                    {applying && <Loader2 className="size-3.5 animate-spin" />}
                    {L("Confirm & Apply", "Confirmar e Aplicar")}
                  </Button>
                </div>
              </CardContent>
            </Card>
          )}

          {/* Coverage KPIs + Tables */}
          {scanData && (
            <>
              <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-6">
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("Verified NewGens", "NewGens Verificados")}
                    </div>
                    <div className="mt-1 text-lg font-semibold tabular-nums">
                      {scanData.summary.verified.toLocaleString()}
                    </div>
                  </CardContent>
                </Card>
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("Assigned", "Atribuídos")}
                    </div>
                    <div className="mt-1 text-lg font-semibold tabular-nums text-emerald-600 dark:text-emerald-400">
                      {scanData.summary.assigned.toLocaleString()}
                    </div>
                  </CardContent>
                </Card>
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("Unassigned", "Sem Face")}
                    </div>
                    <div className="mt-1 text-lg font-semibold tabular-nums text-amber-600 dark:text-amber-400">
                      {scanData.summary.unassigned.toLocaleString()}
                    </div>
                  </CardContent>
                </Card>
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("Manual Locks", "Manuais")}
                    </div>
                    <div className="mt-1 text-lg font-semibold tabular-nums">
                      {scanData.summary.manual.toLocaleString()}
                    </div>
                  </CardContent>
                </Card>
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("Pool Images", "Imagens Pool")}
                    </div>
                    <div className="mt-1 text-lg font-semibold tabular-nums">
                      {scanData.summary.images.toLocaleString()}
                    </div>
                  </CardContent>
                </Card>
                <Card className="border-border/60 bg-card/70">
                  <CardContent className="p-3">
                    <div className="text-[10px] uppercase tracking-wider text-muted-foreground">
                      {L("config.xml Status", "Estado config.xml")}
                    </div>
                    <div className="mt-1 text-xs font-medium">
                      {scanData.syncWouldChange == null
                        ? "—"
                        : scanData.syncWouldChange
                          ? L("Pending sync", "Sync pendente")
                          : L("Up to date", "Atualizado")}
                    </div>
                  </CardContent>
                </Card>
              </div>

              <div className="grid grid-cols-1 gap-3 xl:grid-cols-3">
                {/* Verified Rows List */}
                <Card className="border-border/70 bg-card/70 xl:col-span-2">
                  <CardHeader className="flex flex-row items-center justify-between pb-2">
                    <CardTitle className="text-sm">
                      {L("Verified NewGen Assignments", "Atribuições de NewGens Verificados")}
                    </CardTitle>
                    <div className="flex items-center gap-1.5 text-xs">
                      <Button
                        size="sm"
                        variant="outline"
                        className="h-7 px-2 text-xs"
                        disabled={scanOffset === 0 || scanning}
                        onClick={() => void runScan(Math.max(0, scanOffset - 50))}
                      >
                        {L("Prev", "Anterior")}
                      </Button>
                      <span className="tabular-nums text-muted-foreground">
                        {scanOffset + 1}–{Math.min(scanOffset + scanData.rows.length, scanData.summary.verified)} / {scanData.summary.verified}
                      </span>
                      <Button
                        size="sm"
                        variant="outline"
                        className="h-7 px-2 text-xs"
                        disabled={scanOffset + 50 >= scanData.summary.verified || scanning}
                        onClick={() => void runScan(scanOffset + 50)}
                      >
                        {L("Next", "Seguinte")}
                      </Button>
                    </div>
                  </CardHeader>
                  <CardContent className="p-0">
                    <div className="max-h-96 overflow-auto divide-y divide-border/40 text-xs">
                      {scanData.rows.map((row) => (
                        <div key={row.uniqueId} className="flex items-center justify-between gap-2 px-4 py-2">
                          <div className="flex min-w-0 items-center gap-2.5">
                            <NewGenAvatar uniqueId={row.uniqueId} name={row.name} />
                            <div className="min-w-0">
                              <div className="truncate font-medium text-foreground">{row.name}</div>
                              <div className="truncate text-[11px] text-muted-foreground">
                                UID {row.uniqueId} · {row.clubName ?? L("Free Agent", "Sem Clube")} · {row.sex}
                              </div>
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-2">
                            {row.face ? (
                              <Badge variant="outline" className="font-mono text-[10px]">
                                {row.face} {row.manual ? "(manual)" : ""}
                              </Badge>
                            ) : (
                              <Badge variant="outline" className="border-amber-500/30 text-amber-600 dark:text-amber-300 text-[10px]">
                                {L("Unassigned", "Sem face")}
                              </Badge>
                            )}
                            <Button
                              size="sm"
                              variant="outline"
                              className="h-7 px-2 text-[11px]"
                              onClick={() => void handleManualFacePick(row.uniqueId, Boolean(row.face))}
                            >
                              {row.face ? L("Replace PNG", "Trocar PNG") : L("Pick PNG", "Escolher PNG")}
                            </Button>
                          </div>
                        </div>
                      ))}
                    </div>
                  </CardContent>
                </Card>

                {/* Club & Team Breakdown */}
                <Card className="border-border/70 bg-card/70">
                  <CardHeader className="pb-2">
                    <CardTitle className="text-sm">
                      {L("Club & Team Coverage", "Cobertura por Clube e Equipa")}
                    </CardTitle>
                  </CardHeader>
                  <CardContent className="space-y-2 p-3">
                    <div className="max-h-64 space-y-1 overflow-auto text-xs">
                      {scanData.clubs.slice(0, 40).map((c) => (
                        <button
                          key={String(c.clubUid)}
                          type="button"
                          onClick={() => void handleInspectClub(c)}
                          className={cn(
                            "flex w-full items-center justify-between rounded-md border px-2.5 py-1.5 text-left transition-colors",
                            selectedClub?.clubUid === c.clubUid
                              ? "border-emerald-500/40 bg-emerald-500/10"
                              : "border-border/50 hover:bg-muted/50"
                          )}
                        >
                          <span className="truncate font-medium">{c.clubName}</span>
                          <span className="shrink-0 tabular-nums text-[11px] text-muted-foreground">
                            {c.assigned}/{c.verified} {L("assigned", "atrib.")}
                          </span>
                        </button>
                      ))}
                    </div>

                    {selectedClub && (
                      <div className="rounded-lg border border-border/60 bg-background/60 p-2.5 text-xs">
                        <div className="mb-1.5 font-semibold text-foreground">
                          {selectedClub.clubName} — {L("Teams", "Equipas")}
                        </div>
                        {teamLoading ? (
                          <div className="flex items-center gap-1.5 text-muted-foreground">
                            <Loader2 className="size-3 animate-spin" />
                            {L("Loading teams...", "A carregar equipas...")}
                          </div>
                        ) : teamRows.length === 0 ? (
                          <div className="text-muted-foreground">{L("No team breakdown.", "Sem detalhe de equipas.")}</div>
                        ) : (
                          <div className="space-y-1">
                            {teamRows.map((tr) => (
                              <div key={String(tr.teamId)} className="flex items-center justify-between text-[11px]">
                                <span>
                                  {L("Team slot", "Equipa")} {tr.teamSlot || tr.teamId || "—"}
                                </span>
                                <span className="tabular-nums text-muted-foreground">
                                  {tr.assigned}/{tr.verified} ({tr.total} {L("total", "total")})
                                </span>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    )}
                  </CardContent>
                </Card>
              </div>
            </>
          )}
        </div>
      ) : (
        /* TAB 2: Generated Players Explorer */
        <>
          <div className="flex flex-wrap items-center gap-2 rounded-xl border border-border/60 bg-card/70 p-3">
            <div className="relative min-w-52 flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={L(
                  "Search generated players by name, club, nation, position...",
                  "Pesquisar NewGens por nome, clube, nação, posição..."
                )}
                className="h-8 pl-8 pr-8 text-xs"
              />
              {search && (
                <button
                  type="button"
                  aria-label={L("Clear search", "Limpar pesquisa")}
                  onClick={() => setSearch("")}
                  className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                >
                  <X className="size-3.5" />
                </button>
              )}
            </div>

            <div className="flex items-center gap-1 rounded-lg border border-border/60 bg-background/60 p-0.5 text-xs">
              {(
                [
                  ["all", L("All", "Todos"), rows.length],
                  ["has_face", L("With Face", "Com Face"), stats.withFace],
                  ["no_face", L("Missing Face", "Sem Face"), stats.withoutFace],
                ] as const
              ).map(([val, label, count]) => (
                <button
                  key={val}
                  type="button"
                  onClick={() => setFaceFilter(val)}
                  className={cn(
                    "rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors",
                    faceFilter === val
                      ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  {label} ({count})
                </button>
              ))}
            </div>

            <Button
              size="sm"
              variant="outline"
              className="h-8 gap-1.5 text-xs"
              disabled={loading}
              onClick={() => void fetchNewgens()}
            >
              <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
              {L("Refresh", "Atualizar")}
            </Button>
          </div>

          <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border/60 bg-card/60">
            <div className="grid grid-cols-[minmax(200px,2fr)_minmax(140px,1.4fr)_80px_60px_65px_65px_100px] items-center gap-2 border-b border-border/60 bg-muted/30 px-4 py-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
              <button type="button" className="flex items-center gap-1 text-left hover:text-foreground" onClick={() => toggleSort("name")}>
                {L("Player", "Jogador")} {renderSortIcon("name")}
              </button>
              <span>{L("Club", "Clube")}</span>
              <span>{L("Pos", "Pos")}</span>
              <button type="button" className="flex items-center justify-end gap-1 hover:text-foreground" onClick={() => toggleSort("age")}>
                {L("Age", "Idade")} {renderSortIcon("age")}
              </button>
              <button type="button" className="flex items-center justify-end gap-1 hover:text-foreground" onClick={() => toggleSort("ca")}>
                CA {renderSortIcon("ca")}
              </button>
              <button type="button" className="flex items-center justify-end gap-1 hover:text-foreground" onClick={() => toggleSort("pa")}>
                PA {renderSortIcon("pa")}
              </button>
              <span className="text-right">{L("Face", "Retrato")}</span>
            </div>

            <div ref={parentRef} className="min-h-0 flex-1 overflow-auto">
              {loading ? (
                <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
                  <Loader2 className="size-4 animate-spin" />
                  {L("Loading generated players...", "A carregar jogadores gerados...")}
                </div>
              ) : displayedRows.length === 0 ? (
                <div className="flex h-48 flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
                  <Sparkles className="size-5 opacity-40" />
                  <p>
                    {L(
                      "No generated NewGen players (unique_id >= 1,900,000,000) match the current filter in this snapshot.",
                      "Nenhum NewGen gerado (unique_id >= 1 900 000 000) corresponde ao filtro atual neste snapshot."
                    )}
                  </p>
                </div>
              ) : (
                <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
                  {virtualizer.getVirtualItems().map((vRow) => {
                    const row = displayedRows[vRow.index];
                    return (
                      <div
                        key={row.uid}
                        role="button"
                        tabIndex={0}
                        onClick={() => setSelectedUid(row.uid)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            setSelectedUid(row.uid);
                          }
                        }}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          height: `${vRow.size}px`,
                          transform: `translateY(${vRow.start}px)`,
                        }}
                        className="grid cursor-pointer grid-cols-[minmax(200px,2fr)_minmax(140px,1.4fr)_80px_60px_65px_65px_100px] items-center gap-2 border-b border-border/35 px-4 text-xs transition-colors hover:bg-muted/40 focus-visible:bg-muted/50 focus-visible:outline-none"
                      >
                        <div className="flex min-w-0 items-center gap-2.5">
                          <NewGenAvatar uniqueId={row.uniqueId} name={row.name} />
                          <div className="min-w-0">
                            <div className="truncate font-medium text-foreground">{row.name}</div>
                            <div className="truncate text-[10px] text-muted-foreground">{row.nationality || "—"}</div>
                          </div>
                        </div>
                        <div className="truncate text-muted-foreground">{row.clubName}</div>
                        <div className="truncate font-mono text-[11px]">{row.position || "—"}</div>
                        <div className="text-right tabular-nums">{row.age}</div>
                        <div className={cn("text-right font-semibold tabular-nums", abilityColorClass(row.ca))}>
                          {row.ca ?? "—"}
                        </div>
                        <div className={cn("text-right font-semibold tabular-nums", abilityColorClass(row.pa))}>
                          {row.pa ?? "—"}
                        </div>
                        <div className="flex justify-end">
                          {row.hasFace ? (
                            <Badge variant="outline" className="gap-1 border-emerald-500/30 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300">
                              <ImageIcon className="size-2.5" />
                              {L("Face", "Face")}
                            </Badge>
                          ) : (
                            <Badge variant="outline" className="gap-1 border-amber-500/30 bg-amber-500/10 text-[10px] text-amber-700 dark:text-amber-300">
                              <ImageOff className="size-2.5" />
                              {L("Missing", "Em falta")}
                            </Badge>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </>
      )}

      {/* Quick NewGen Profile Sheet */}
      <Sheet open={selectedUid != null} onOpenChange={(open) => !open && setSelectedUid(null)}>
        <SheetContent className="w-full overflow-y-auto sm:max-w-lg">
          <SheetHeader>
            <SheetTitle className="flex items-center gap-3">
              {profile && <NewGenAvatar uniqueId={profile.uniqueId} name={profile.name} size="lg" />}
              <div className="min-w-0">
                <div className="truncate">{profile?.name ?? L("Loading...", "A carregar...")}</div>
                <SheetDescription className="truncate text-xs">
                  {profile ? `${profile.clubName} · ${profile.positions?.[0] ?? "—"} · ${profile.nationality}` : ""}
                </SheetDescription>
              </div>
            </SheetTitle>
          </SheetHeader>

          {profileLoading ? (
            <div className="flex h-40 items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin" />
              {L("Loading profile...", "A carregar perfil...")}
            </div>
          ) : profile ? (
            <div className="mt-4 space-y-4 text-xs">
              <div className="grid grid-cols-3 gap-2">
                <div className="rounded-lg border border-border/60 p-2.5">
                  <div className="text-[10px] text-muted-foreground">CA / PA</div>
                  <div className="mt-0.5 font-semibold tabular-nums">
                    <span className={abilityColorClass(profile.ca)}>{profile.ca ?? "—"}</span> /{" "}
                    <span className={abilityColorClass(profile.pa)}>{profile.pa ?? "—"}</span>
                  </div>
                </div>
                <div className="rounded-lg border border-border/60 p-2.5">
                  <div className="text-[10px] text-muted-foreground">{L("Value", "Valor")}</div>
                  <div className="mt-0.5 font-semibold tabular-nums">{formatMoney(profile.value, moneyOpts)}</div>
                </div>
                <div className="rounded-lg border border-border/60 p-2.5">
                  <div className="text-[10px] text-muted-foreground">{L("Wage", "Salário")}</div>
                  <div className="mt-0.5 font-semibold tabular-nums">
                    {formatWage(profile.wage, preferences.wagePeriod, moneyOpts)}
                  </div>
                </div>
              </div>

              {profile.contractEnd && (
                <div className="text-muted-foreground">
                  {L("Contract expires", "Contrato expira")}:{" "}
                  <span className="font-medium text-foreground">
                    {formatGameDate(profile.contractEnd, preferences.dateStyle)}
                  </span>
                </div>
              )}

              <div className="flex flex-wrap gap-1.5">
                {Object.entries(profile.attributes.mental ?? {})
                  .slice(0, 6)
                  .map(([k, v]) => (
                    <Badge key={k} variant="outline" className={cn("text-[10px]", attrBadgeClass(Number(v)))}>
                      {k}: {String(v)}
                    </Badge>
                  ))}
              </div>

              <div className="flex items-center gap-2 pt-2">
                <Button
                  size="sm"
                  className="gap-1.5"
                  onClick={() => {
                    const uid = profile.uid;
                    setSelectedUid(null);
                    openPlayerDrawer(uid);
                  }}
                >
                  <ExternalLink className="size-3.5" />
                  {L("Open Full Profile & Editor", "Abrir Perfil Completo e Editor")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  className="gap-1.5"
                  onClick={() => {
                    useChatStore.getState().setOpen(true);
                    void useChatStore.getState().sendMessage(
                      L(
                        `Evaluate NewGen ${profile.name} (${profile.positions?.[0] ?? "—"}, age ${profile.age}) and his development pathway.`,
                        `Avalia o NewGen ${profile.name} (${profile.positions?.[0] ?? "—"}, ${profile.age} anos) e o seu plano de evolução.`
                      ),
                      {
                        savePath: activeSave?.path ?? null,
                        snapshotId: activeSnapshotId,
                        clubName: activeSave?.clubName ?? null,
                        gameDate: activeSave?.gameDate ?? null,
                        activeView: "newgens",
                        attachedLabels: [profile.name],
                      }
                    );
                  }}
                >
                  <Bot className="size-3.5" />
                  {L("Ask OpenCode", "Perguntar ao OpenCode")}
                </Button>
              </div>
            </div>
          ) : null}
        </SheetContent>
      </Sheet>
    </div>
  );
}
