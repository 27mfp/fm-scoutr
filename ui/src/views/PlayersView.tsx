import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { toast } from "sonner";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bookmark,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Columns3,
  Download,
  GitCompareArrows,
  Loader2,
  RefreshCw,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Star,
  Trash2,
  Users,
  X,
} from "lucide-react";
import { PlayerCompareSheet } from "@/components/players/PlayerCompareSheet";
import { PlayerProfileSheet } from "@/components/players/PlayerProfileSheet";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
} from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import {
  ipc,
  playerPortraitUrl,
  type PlayerProfileDto,
  type PlayerRowDto,
  type PlayersQueryParams,
  type SavedFilterDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  formatGameDate,
  formatMoney,
  formatWage,
  initialsFor,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";

const WINDOW_LIMIT = 120;
const ROW_HEIGHT = 42;

type SortField =
  | "name"
  | "clubName"
  | "nationality"
  | "position"
  | "age"
  | "ca"
  | "pa"
  | "bestRoleScore"
  | "value"
  | "estValue"
  | "wage"
  | "contractEnd";

type OptionalColumnKey = "nationality" | "best_role" | "value" | "est_value" | "wage";

const OPTIONAL_COLUMN_DEFS: { key: OptionalColumnKey; en: string; pt: string }[] = [
  { key: "nationality", en: "Nationality", pt: "Nacionalidade" },
  { key: "best_role", en: "Best Role / Score", pt: "Função / Pontuação" },
  { key: "value", en: "Value", pt: "Valor" },
  { key: "est_value", en: "Est. Value", pt: "Valor Est." },
  { key: "wage", en: "Wage", pt: "Salário" },
];

const DEFAULT_OPTIONAL_COLUMNS: OptionalColumnKey[] = ["nationality", "value", "wage"];

const TACTICAL_ROLES: { code: string; en: string; pt: string }[] = [
  { code: "GK", en: "Goalkeeper", pt: "Guarda-Redes" },
  { code: "SK", en: "Sweeper Keeper", pt: "Guarda-Redes Líbero" },
  { code: "CD", en: "Central Defender", pt: "Defesa Central" },
  { code: "BPD", en: "Ball Playing Defender", pt: "Defesa com Bola" },
  { code: "FB", en: "Full-Back", pt: "Lateral" },
  { code: "WB", en: "Wing-Back", pt: "Ala Defensivo" },
  { code: "DM", en: "Defensive Midfielder", pt: "Médio Defensivo" },
  { code: "DLP", en: "Deep Lying Playmaker", pt: "Construtor Recuado" },
  { code: "BBM", en: "Box-to-Box Midfielder", pt: "Médio Área-a-Área" },
  { code: "CM", en: "Central Midfielder", pt: "Médio Centro" },
  { code: "AP", en: "Advanced Playmaker", pt: "Construtor Avançado" },
  { code: "MEZ", en: "Mezzala", pt: "Mezzala" },
  { code: "W", en: "Winger", pt: "Extremo" },
  { code: "IW", en: "Inverted Winger", pt: "Extremo Invertido" },
  { code: "IF", en: "Inside Forward", pt: "Avançado Interior" },
  { code: "AM", en: "Attacking Midfielder", pt: "Médio Ofensivo" },
  { code: "AF", en: "Advanced Forward", pt: "Avançado Completo" },
  { code: "DLF", en: "Deep Lying Forward", pt: "Avançado Recuado" },
  { code: "PF", en: "Pressing Forward", pt: "Avançado Pressionante" },
];

interface FilterState {
  search: string;
  club: string;
  position: string;
  nationality: string;
  minAge: string;
  maxAge: string;
  minCa: string;
  maxCa: string;
  minPa: string;
  maxPa: string;
  maxWage: string;
  maxValue: string;
  roleCode: string;
  minRoleScore: string;
  myClubOnly: boolean;
  shortlistedOnly: boolean;
  expiringSoon: boolean;
  freeAgentsOnly: boolean;
  wonderkidsOnly: boolean;
  sameGenderOnly: boolean;
}

const EMPTY_FILTERS: FilterState = {
  search: "",
  club: "",
  position: "",
  nationality: "",
  minAge: "",
  maxAge: "",
  minCa: "",
  maxCa: "",
  minPa: "",
  maxPa: "",
  maxWage: "",
  maxValue: "",
  roleCode: "",
  minRoleScore: "",
  myClubOnly: false,
  shortlistedOnly: false,
  expiringSoon: false,
  freeAgentsOnly: false,
  wonderkidsOnly: false,
  sameGenderOnly: false,
};

function parseOptionalInt(raw: string): number | undefined {
  const s = raw.trim();
  if (!s) return undefined;
  const n = Number(s);
  return Number.isFinite(n) ? Math.round(n) : undefined;
}

function RowAvatar({ uniqueId, name }: { uniqueId: number | null; name: string }) {
  const [failed, setFailed] = React.useState(false);
  const src = playerPortraitUrl(uniqueId);

  if (src && !failed) {
    return (
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className="size-7 shrink-0 rounded-md border border-border/70 bg-[var(--bg-elevated)] object-cover"
      />
    );
  }
  return (
    <div className="flex size-7 shrink-0 items-center justify-center rounded-md border border-border/70 bg-[var(--bg-elevated)] text-[10px] font-semibold text-emerald-600 dark:text-emerald-400">
      {initialsFor(name)}
    </div>
  );
}

export default function PlayersView() {
  const t = useT();
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const updatePreferences = useAppStore((s) => s.updatePreferences);
  const activePlayerUid = useAppStore((s) => s.activePlayerUid);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const playersClubFilter = useAppStore((s) => s.playersClubFilter);
  const setView = useAppStore((s) => s.setView);
  const startImport = useAppStore((s) => s.startImport);

  const [filters, setFilters] = React.useState<FilterState>(() => ({
    ...EMPTY_FILTERS,
    club: playersClubFilter ?? "",
  }));
  const [debouncedSearch, setDebouncedSearch] = React.useState(filters.search);
  const [debouncedClub, setDebouncedClub] = React.useState(filters.club);
  const [debouncedPosition, setDebouncedPosition] = React.useState(filters.position);

  const [advancedOpen, setAdvancedOpen] = React.useState(false);
  const [sortBy, setSortBy] = React.useState<SortField>("ca");
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("desc");
  const [page, setPage] = React.useState(0);

  const [rows, setRows] = React.useState<PlayerRowDto[]>([]);
  const [total, setTotal] = React.useState(0);
  const [loading, setLoading] = React.useState(false);
  const [exporting, setExporting] = React.useState(false);
  const [reloadNonce, setReloadNonce] = React.useState(0);

  // Bounded 2-page prefetch cache (never holds > 240 rows)
  const prefetchCacheRef = React.useRef<{ key: string; rows: PlayerRowDto[]; total: number } | null>(
    null
  );

  // Saved filters
  const [savedFilters, setSavedFilters] = React.useState<SavedFilterDto[]>([]);
  const [newFilterName, setNewFilterName] = React.useState("");
  const [savingFilter, setSavingFilter] = React.useState(false);

  // 2-player Compare selection
  const [compareUids, setCompareUids] = React.useState<number[]>([]);
  const [compareOpen, setCompareOpen] = React.useState(false);

  // Persisted optional columns
  const enabledColumns = React.useMemo(() => {
    const raw = preferences.playerColumns;
    if (!raw || raw.length === 0) return new Set<string>(DEFAULT_OPTIONAL_COLUMNS);
    return new Set<string>(raw);
  }, [preferences.playerColumns]);

  const showNationalityCol = enabledColumns.has("nationality");
  const showRoleCol = enabledColumns.has("best_role") || filters.roleCode.trim() !== "";
  const showValueCol = enabledColumns.has("value");
  const showEstValueCol = enabledColumns.has("est_value");
  const showWageCol = enabledColumns.has("wage");

  const toggleOptionalColumn = (key: OptionalColumnKey) => {
    const current =
      preferences.playerColumns && preferences.playerColumns.length > 0
        ? [...preferences.playerColumns]
        : [...DEFAULT_OPTIONAL_COLUMNS];
    const has = current.includes(key);
    let next: string[];
    if (has) {
      next = current.filter((c) => c !== key);
      if (next.length === 0) return; // keep at least one optional column so backend default doesn't override
    } else {
      next = OPTIONAL_COLUMN_DEFS.map((d) => d.key).filter(
        (k) => k === key || current.includes(k)
      );
    }
    void updatePreferences({ playerColumns: next });
  };

  const gridTemplateColumns = React.useMemo(() => {
    const tracks = [
      "32px", // Shortlist star
      "32px", // Compare
      "minmax(190px,2.2fr)", // Player
      "minmax(115px,1.3fr)", // Club
    ];
    if (showNationalityCol) tracks.push("minmax(92px,0.9fr)");
    tracks.push(
      "96px", // Pos
      "50px", // Age
      "56px", // CA
      "56px" // PA
    );
    if (showRoleCol) tracks.push("118px");
    if (showValueCol) tracks.push("90px");
    if (showEstValueCol) tracks.push("90px");
    if (showWageCol) tracks.push("96px");
    tracks.push("96px"); // Expires
    return tracks.join(" ");
  }, [showNationalityCol, showRoleCol, showValueCol, showEstValueCol, showWageCol]);

  // Sync external club filter (e.g. clicking a club link in PlayerProfileSheet or ClubsView)
  React.useEffect(() => {
    if (playersClubFilter !== null) {
      setFilters((prev) => ({
        ...prev,
        club: playersClubFilter,
        freeAgentsOnly: false,
      }));
      setDebouncedClub(playersClubFilter);
      setPage(0);
      useAppStore.setState({ playersClubFilter: null });
    }
  }, [playersClubFilter]);

  // 150ms debounce for text inputs
  React.useEffect(() => {
    const id = window.setTimeout(() => {
      setDebouncedSearch(filters.search);
      setDebouncedClub(filters.club);
      setDebouncedPosition(filters.position);
    }, 150);
    return () => window.clearTimeout(id);
  }, [filters.search, filters.club, filters.position]);

  // Load saved filters
  React.useEffect(() => {
    ipc
      .savedFiltersList("players")
      .then((list) => setSavedFilters(list))
      .catch(() => {});
  }, []);

  const buildQueryParams = React.useCallback(
    (pageIndex: number): PlayersQueryParams => ({
      snapshotId: activeSnapshotId ?? 0,
      search: debouncedSearch.trim() || undefined,
      club: debouncedClub.trim() || undefined,
      position: debouncedPosition.trim() || undefined,
      nationality: filters.nationality.trim() || undefined,
      minAge: parseOptionalInt(filters.minAge),
      maxAge: parseOptionalInt(filters.maxAge),
      minCa: parseOptionalInt(filters.minCa),
      maxCa: parseOptionalInt(filters.maxCa),
      minPa: parseOptionalInt(filters.minPa),
      maxPa: parseOptionalInt(filters.maxPa),
      maxWage: parseOptionalInt(filters.maxWage),
      maxValue: parseOptionalInt(filters.maxValue),
      myClubOnly: filters.myClubOnly || undefined,
      shortlistedOnly: filters.shortlistedOnly || undefined,
      expiringMonths: filters.expiringSoon ? 6 : undefined,
      freeAgentsOnly: filters.freeAgentsOnly || undefined,
      wonderkidsOnly: filters.wonderkidsOnly || undefined,
      sameGenderOnly: filters.sameGenderOnly || undefined,
      roleCode: filters.roleCode || undefined,
      minRoleScore: parseOptionalInt(filters.minRoleScore),
      sortBy,
      sortDir,
      offset: pageIndex * WINDOW_LIMIT,
      limit: WINDOW_LIMIT,
    }),
    [
      activeSnapshotId,
      debouncedSearch,
      debouncedClub,
      debouncedPosition,
      filters.nationality,
      filters.minAge,
      filters.maxAge,
      filters.minCa,
      filters.maxCa,
      filters.minPa,
      filters.maxPa,
      filters.maxWage,
      filters.maxValue,
      filters.myClubOnly,
      filters.shortlistedOnly,
      filters.expiringSoon,
      filters.freeAgentsOnly,
      filters.wonderkidsOnly,
      filters.sameGenderOnly,
      filters.roleCode,
      filters.minRoleScore,
      sortBy,
      sortDir,
    ]
  );

  // Reset to page 0 when filters or sort change
  const filterSignature = React.useMemo(
    () => JSON.stringify(buildQueryParams(0)),
    [buildQueryParams]
  );
  React.useEffect(() => {
    setPage(0);
    prefetchCacheRef.current = null;
  }, [filterSignature]);

  // Windowed IPC query + seamless next-window prefetch
  React.useEffect(() => {
    if (activeSnapshotId == null) {
      setRows([]);
      setTotal(0);
      return;
    }
    let cancelled = false;
    const params = buildQueryParams(page);
    const cacheKey = JSON.stringify(params);

    if (prefetchCacheRef.current && prefetchCacheRef.current.key === cacheKey && reloadNonce === 0) {
      setRows(prefetchCacheRef.current.rows);
      setTotal(prefetchCacheRef.current.total);
      setLoading(false);
    } else {
      setLoading(true);
      ipc
        .playersQuery(params)
        .then((res) => {
          if (cancelled) return;
          setRows(res.rows);
          setTotal(res.total);

          // Prefetch next 120-row window silently if more rows exist
          if ((page + 1) * WINDOW_LIMIT < res.total) {
            const nextParams = buildQueryParams(page + 1);
            const nextKey = JSON.stringify(nextParams);
            ipc
              .playersQuery(nextParams)
              .then((nextRes) => {
                if (!cancelled) {
                  prefetchCacheRef.current = {
                    key: nextKey,
                    rows: nextRes.rows,
                    total: nextRes.total,
                  };
                }
              })
              .catch(() => {});
          }
        })
        .catch((err) => {
          if (!cancelled) toast.error(String(err));
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }

    return () => {
      cancelled = true;
    };
  }, [activeSnapshotId, page, buildQueryParams, reloadNonce]);

  const scrollParentRef = React.useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  const handleSort = (field: SortField) => {
    if (sortBy === field) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortBy(field);
      setSortDir(
        field === "name" || field === "clubName" || field === "nationality" || field === "position"
          ? "asc"
          : "desc"
      );
    }
  };

  const handleShortlistRow = async (e: React.MouseEvent, row: PlayerRowDto) => {
    e.stopPropagation();
    const careerKey = activeSave?.careerKey ?? "default";
    const nextState = !row.isShortlisted;
    setRows((prev) =>
      prev.map((r) => (r.uid === row.uid ? { ...r, isShortlisted: nextState } : r))
    );
    try {
      const res = await ipc.playerShortlistToggle(careerKey, row.uid);
      setRows((prev) =>
        prev.map((r) => (r.uid === row.uid ? { ...r, isShortlisted: res.shortlisted } : r))
      );
    } catch (err) {
      setRows((prev) =>
        prev.map((r) => (r.uid === row.uid ? { ...r, isShortlisted: !nextState } : r))
      );
      toast.error(String(err));
    }
  };

  const toggleCompareUid = (e: React.MouseEvent, uid: number) => {
    e.stopPropagation();
    setCompareUids((prev) => {
      if (prev.includes(uid)) return prev.filter((x) => x !== uid);
      if (prev.length >= 2) return [prev[1], uid];
      return [...prev, uid];
    });
  };

  const handleCompareFromSheet = (profile: PlayerProfileDto) => {
    setCompareUids((prev) => {
      if (prev.length === 1 && prev[0] !== profile.uid) {
        const next = [prev[0], profile.uid];
        closeAllDrawers();
        setCompareOpen(true);
        return next;
      }
      if (prev.includes(profile.uid) && prev.length === 2) {
        closeAllDrawers();
        setCompareOpen(true);
        return prev;
      }
      toast.info(
        tr(
          `Selected ${profile.name} for comparison. Pick a second player in the table.`,
          `${profile.name} selecionado para comparação. Escolhe um segundo jogador na tabela.`
        )
      );
      return [profile.uid];
    });
  };

  const [syncingShortlist, setSyncingShortlist] = React.useState(false);
  const handleSyncLiveShortlist = async () => {
    if (activeSnapshotId == null || !activeSave?.careerKey || syncingShortlist) return;
    setSyncingShortlist(true);
    try {
      const res = await ipc.playerShortlistSyncLive(activeSave.careerKey, activeSnapshotId);
      toast.success(
        tr(
          `Live Shortlist synced: ${res.matched} matched, ${res.added} newly added.`,
          `Shortlist Live sincronizada: ${res.matched} correspondência(s), ${res.added} novo(s).`
        )
      );
      setReloadNonce((n) => n + 1);
    } catch (err) {
      toast.error(
        tr(
          `Live Shortlist sync unavailable: ${String(err)}`,
          `Sync Shortlist Live indisponível: ${String(err)}`
        )
      );
    } finally {
      setSyncingShortlist(false);
    }
  };

  const handleExportCsv = async () => {
    if (activeSnapshotId == null || exporting) return;
    setExporting(true);
    try {
      const res = await ipc.playersExportCsv({
        ...buildQueryParams(0),
        offset: 0,
        limit: Math.min(total || 1000, 10000),
      });
      toast.success(
        tr(
          `Exported ${res.rowCount.toLocaleString()} players to ${res.path}`,
          `Exportados ${res.rowCount.toLocaleString()} jogadores para ${res.path}`
        )
      );
    } catch (err) {
      toast.error(String(err));
    } finally {
      setExporting(false);
    }
  };

  const handleSaveFilter = async () => {
    const name = newFilterName.trim();
    if (!name || savingFilter) return;
    setSavingFilter(true);
    try {
      const saved = await ipc.savedFilterSave({
        name,
        kind: "players",
        params: filters as unknown as Record<string, unknown>,
      });
      setSavedFilters((prev) => [saved, ...prev]);
      setNewFilterName("");
      toast.success(tr(`Saved filter "${name}"`, `Filtro "${name}" guardado`));
    } catch (err) {
      toast.error(String(err));
    } finally {
      setSavingFilter(false);
    }
  };

  const handleDeleteFilter = async (id: string) => {
    try {
      await ipc.savedFilterDelete(id);
      setSavedFilters((prev) => prev.filter((f) => f.id !== id));
    } catch (err) {
      toast.error(String(err));
    }
  };

  const applySavedFilter = (f: SavedFilterDto) => {
    const p = f.params;
    setFilters({
      search: String(p.search ?? ""),
      club: String(p.club ?? ""),
      position: String(p.position ?? ""),
      nationality: String(p.nationality ?? ""),
      minAge: p.minAge != null ? String(p.minAge) : "",
      maxAge: p.maxAge != null ? String(p.maxAge) : "",
      minCa: p.minCa != null ? String(p.minCa) : "",
      maxCa: p.maxCa != null ? String(p.maxCa) : "",
      minPa: p.minPa != null ? String(p.minPa) : "",
      maxPa: p.maxPa != null ? String(p.maxPa) : "",
      maxWage: p.maxWage != null ? String(p.maxWage) : "",
      maxValue: p.maxValue != null ? String(p.maxValue) : "",
      roleCode: String(p.roleCode ?? ""),
      minRoleScore: p.minRoleScore != null ? String(p.minRoleScore) : "",
      myClubOnly: Boolean(p.myClubOnly),
      shortlistedOnly: Boolean(p.shortlistedOnly),
      expiringSoon: Boolean(p.expiringSoon),
      freeAgentsOnly: Boolean(p.freeAgentsOnly),
      wonderkidsOnly: Boolean(p.wonderkidsOnly),
      sameGenderOnly: Boolean(p.sameGenderOnly),
    });
    toast.success(tr(`Applied "${f.name}"`, `Filtro "${f.name}" aplicado`));
  };

  const isHighPotentialActive = filters.minPa === "150";

  const activeAdvancedCount = [
    filters.nationality,
    filters.minAge,
    filters.maxAge,
    filters.minCa,
    filters.maxCa,
    filters.minPa,
    filters.maxPa,
    filters.maxWage,
    filters.maxValue,
    filters.minRoleScore,
  ].filter((v) => v.trim() !== "").length;

  const hasAnyFilter =
    activeAdvancedCount > 0 ||
    filters.search.trim() !== "" ||
    filters.club.trim() !== "" ||
    filters.position.trim() !== "" ||
    filters.roleCode.trim() !== "" ||
    filters.myClubOnly ||
    filters.shortlistedOnly ||
    filters.expiringSoon ||
    filters.freeAgentsOnly ||
    filters.wonderkidsOnly ||
    filters.sameGenderOnly;

  const totalPages = Math.max(1, Math.ceil(total / WINDOW_LIMIT));
  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  if (!activeSave || activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-2xl flex-col items-center justify-center gap-4 p-8 text-center">
        <div className="flex size-12 items-center justify-center rounded-2xl border border-border bg-[var(--bg-surface)] text-emerald-600 dark:text-emerald-400">
          <Users className="size-6" />
        </div>
        <div>
          <h2 className="text-base font-semibold text-foreground">{t("saves.noCareer")}</h2>
          <p className="mt-1 text-xs text-muted-foreground">
            {tr(
              "Select and import a Football Manager save to browse and scout players.",
              "Seleciona e importa uma gravação de Football Manager para pesquisar jogadores."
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

  const renderSortIcon = (field: SortField) => {
    if (sortBy !== field) {
      return <ArrowUpDown className="size-3 opacity-35" />;
    }
    return sortDir === "desc" ? (
      <ArrowDown className="size-3 text-emerald-600 dark:text-emerald-400" />
    ) : (
      <ArrowUp className="size-3 text-emerald-600 dark:text-emerald-400" />
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-4 lg:p-5">
      {/* Header & Top Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <h1 className="text-lg font-semibold tracking-tight text-foreground">
            {t("view.players")}
          </h1>
          <Badge
            variant="secondary"
            className="border border-border/80 bg-[var(--bg-surface)] px-2 text-xs font-semibold tabular-nums text-emerald-700 dark:text-emerald-400"
          >
            {total.toLocaleString()} {tr("players", "jogadores")}
          </Badge>
          {loading && <Loader2 className="size-3.5 animate-spin text-muted-foreground" />}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {/* Compare Pill */}
          {compareUids.length > 0 && (
            <div className="flex items-center gap-1 rounded-lg border border-sky-500/35 bg-sky-500/10 px-2 py-1 text-xs">
              <Button
                type="button"
                size="xs"
                variant="ghost"
                disabled={compareUids.length < 2}
                onClick={() => setCompareOpen(true)}
                className="h-5 gap-1 px-1.5 text-sky-700 hover:bg-sky-500/20 hover:text-sky-900 dark:text-sky-300 dark:hover:text-sky-100"
              >
                <GitCompareArrows className="size-3" />
                {compareUids.length === 2
                  ? tr("Compare (2)", "Comparar (2)")
                  : tr("Pick 1 more...", "Escolhe +1...")}
              </Button>
              <button
                type="button"
                onClick={() => setCompareUids([])}
                className="rounded p-0.5 text-sky-700/80 hover:text-sky-950 dark:text-sky-300/80 dark:hover:text-sky-100"
                title={tr("Clear selection", "Limpar seleção")}
              >
                <X className="size-3" />
              </button>
            </div>
          )}

          {/* Columns Picker Popover */}
          <Popover>
            <PopoverTrigger
              render={
                <Button type="button" size="sm" variant="outline" className="h-8 gap-1.5 text-xs" />
              }
            >
              <Columns3 className="size-3.5" />
              {tr("Columns", "Colunas")}
            </PopoverTrigger>
            <PopoverContent align="end" className="w-60 border border-border bg-[var(--bg-elevated)] p-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold text-foreground">
                  {tr("Visible Columns", "Colunas Visíveis")}
                </span>
                <button
                  type="button"
                  onClick={() => void updatePreferences({ playerColumns: [...DEFAULT_OPTIONAL_COLUMNS] })}
                  className="text-[11px] font-medium text-emerald-600 hover:underline dark:text-emerald-400"
                >
                  {tr("Reset", "Repor")}
                </button>
              </div>
              <div className="mt-2.5 space-y-1">
                {OPTIONAL_COLUMN_DEFS.map((col) => {
                  const checked = enabledColumns.has(col.key);
                  const forcedByRole = col.key === "best_role" && filters.roleCode.trim() !== "";
                  const isLastChecked = checked && enabledColumns.size <= 1;
                  return (
                    <button
                      key={col.key}
                      type="button"
                      disabled={isLastChecked}
                      onClick={() => toggleOptionalColumn(col.key)}
                      className={cn(
                        "flex w-full items-center justify-between rounded-md border px-2.5 py-1.5 text-left text-xs transition-colors",
                        checked || forcedByRole
                          ? "border-emerald-500/35 bg-emerald-500/10 text-foreground"
                          : "border-border/60 bg-[var(--bg-surface)] text-muted-foreground hover:text-foreground",
                        isLastChecked && "cursor-not-allowed opacity-60"
                      )}
                    >
                      <span className="truncate">{lang === "pt" ? col.pt : col.en}</span>
                      <span
                        className={cn(
                          "flex size-4 items-center justify-center rounded border",
                          checked || forcedByRole
                            ? "border-emerald-500 bg-emerald-500 text-white"
                            : "border-border bg-[var(--bg-canvas)]"
                        )}
                      >
                        {(checked || forcedByRole) && <Check className="size-3" />}
                      </span>
                    </button>
                  );
                })}
              </div>
            </PopoverContent>
          </Popover>

          {/* Saved Filters Popover */}
          <Popover>
            <PopoverTrigger
              render={
                <Button type="button" size="sm" variant="outline" className="h-8 gap-1.5 text-xs" />
              }
            >
              <Bookmark className="size-3.5" />
              {tr("Saved Filters", "Filtros")}
              {savedFilters.length > 0 && (
                <span className="rounded bg-muted px-1 text-[10px] tabular-nums">
                  {savedFilters.length}
                </span>
              )}
            </PopoverTrigger>
            <PopoverContent align="end" className="w-72 border border-border bg-[var(--bg-elevated)] p-3">
              <div className="text-xs font-semibold text-foreground">
                {tr("Saved Scouting Filters", "Filtros de Scouting Guardados")}
              </div>
              <div className="mt-2 flex gap-1.5">
                <Input
                  value={newFilterName}
                  onChange={(e) => setNewFilterName(e.target.value)}
                  placeholder={tr("Filter name...", "Nome do filtro...")}
                  className="h-7 bg-[var(--bg-canvas)] text-xs"
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void handleSaveFilter();
                  }}
                />
                <Button
                  type="button"
                  size="xs"
                  disabled={!newFilterName.trim() || savingFilter}
                  onClick={handleSaveFilter}
                  className="h-7 px-2.5"
                >
                  {tr("Save", "Guardar")}
                </Button>
              </div>
              <div className="mt-2.5 max-h-52 space-y-1 overflow-y-auto">
                {savedFilters.length === 0 ? (
                  <div className="py-3 text-center text-[11px] text-muted-foreground">
                    {tr("No saved filters yet.", "Ainda sem filtros guardados.")}
                  </div>
                ) : (
                  savedFilters.map((sf) => (
                    <div
                      key={sf.id}
                      className="flex items-center justify-between gap-1.5 rounded-md border border-border/60 bg-[var(--bg-surface)] px-2 py-1.5 text-xs"
                    >
                      <button
                        type="button"
                        onClick={() => applySavedFilter(sf)}
                        className="min-w-0 flex-1 truncate text-left font-medium text-foreground hover:text-emerald-600 dark:hover:text-emerald-400"
                      >
                        {sf.name}
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleDeleteFilter(sf.id)}
                        className="rounded p-1 text-muted-foreground hover:bg-rose-500/15 hover:text-rose-600 dark:hover:text-rose-400"
                        title={tr("Delete", "Eliminar")}
                      >
                        <Trash2 className="size-3" />
                      </button>
                    </div>
                  ))
                )}
              </div>
            </PopoverContent>
          </Popover>

          {/* Export CSV */}
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={syncingShortlist || activeSnapshotId == null}
            onClick={() => void handleSyncLiveShortlist()}
            className="h-8 gap-1.5 text-xs"
          >
            {syncingShortlist ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
            {tr("Sync Live Shortlist", "Sync Shortlist Live")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={exporting}
            onClick={handleExportCsv}
            className="h-8 gap-1.5 text-xs"
          >
            {exporting ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <Download className="size-3.5" />
            )}
            {tr("Export CSV", "Exportar CSV")}
          </Button>
        </div>
      </div>

      {/* Primary Search + Quick Inputs + Tactical Role + 1-Click Presets */}
      <div className="space-y-2.5 rounded-xl border border-border/80 bg-[var(--bg-surface)] p-3">
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-12">
          <div className="relative sm:col-span-4">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 size-3.5 text-muted-foreground" />
            <Input
              value={filters.search}
              onChange={(e) => setFilters((f) => ({ ...f, search: e.target.value }))}
              placeholder={tr("Search player name...", "Pesquisar nome do jogador...")}
              className="h-8 bg-[var(--bg-canvas)] pl-8 text-xs"
            />
          </div>
          <div className="sm:col-span-2">
            <Input
              value={filters.club}
              onChange={(e) =>
                setFilters((f) => ({ ...f, club: e.target.value, freeAgentsOnly: false }))
              }
              placeholder={tr("Club filter...", "Filtrar clube...")}
              className="h-8 bg-[var(--bg-canvas)] text-xs"
            />
          </div>
          <div className="sm:col-span-2">
            <Input
              value={filters.position}
              onChange={(e) => setFilters((f) => ({ ...f, position: e.target.value }))}
              placeholder={tr("Pos (e.g. D (C), ST)", "Pos (ex: D (C), ST)")}
              className="h-8 bg-[var(--bg-canvas)] text-xs"
            />
          </div>
          {/* Tactical Role Selector + Optional Min Role Score */}
          <div className="flex items-center gap-1.5 sm:col-span-2">
            <Select
              value={filters.roleCode || "__none__"}
              onValueChange={(val) => {
                const nextCode = !val || val === "__none__" ? "" : val;
                setFilters((f) => ({
                  ...f,
                  roleCode: nextCode,
                  minRoleScore: nextCode ? f.minRoleScore : "",
                }));
                if (nextCode) {
                  setSortBy("bestRoleScore");
                  setSortDir("desc");
                }
              }}
            >
              <SelectTrigger
                size="default"
                className="h-8 w-full min-w-0 bg-[var(--bg-canvas)] text-xs"
              >
                <SelectValue placeholder={tr("Any Role", "Qualquer Função")}>
                  {(() => {
                    if (!filters.roleCode) return tr("Any Role", "Qualquer Função");
                    const role = TACTICAL_ROLES.find((r) => r.code === filters.roleCode);
                    return role ? `${role.code} · ${lang === "pt" ? role.pt : role.en}` : filters.roleCode;
                  })()}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="__none__">
                  {tr("Any Role", "Qualquer Função")}
                </SelectItem>
                {TACTICAL_ROLES.map((r) => (
                  <SelectItem key={r.code} value={r.code}>
                    <span className="font-mono font-semibold">{r.code}</span>
                    <span className="ml-1.5 text-muted-foreground">
                      {lang === "pt" ? r.pt : r.en}
                    </span>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {filters.roleCode && (
              <Input
                type="number"
                min={0}
                max={100}
                value={filters.minRoleScore}
                onChange={(e) => setFilters((f) => ({ ...f, minRoleScore: e.target.value }))}
                placeholder={tr("≥Score", "≥Pts")}
                title={tr("Minimum role suitability score (0–100)", "Pontuação mínima da função (0–100)")}
                className="h-8 w-16 shrink-0 bg-[var(--bg-canvas)] px-2 text-xs tabular-nums"
              />
            )}
          </div>

          <div className="flex items-center gap-1.5 sm:col-span-2">
            <Button
              type="button"
              size="sm"
              variant={advancedOpen || activeAdvancedCount > 0 ? "secondary" : "outline"}
              onClick={() => setAdvancedOpen((o) => !o)}
              className="h-8 flex-1 gap-1.5 text-xs"
            >
              <SlidersHorizontal className="size-3.5" />
              {tr("Filters", "Avançado")}
              {activeAdvancedCount > 0 && (
                <span className="rounded-full bg-emerald-500/20 px-1.5 text-[10px] font-semibold tabular-nums text-emerald-700 dark:text-emerald-300">
                  {activeAdvancedCount}
                </span>
              )}
              <ChevronDown
                className={cn(
                  "ml-auto size-3 transition-transform",
                  advancedOpen && "rotate-180"
                )}
              />
            </Button>
            {hasAnyFilter && (
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                onClick={() => setFilters(EMPTY_FILTERS)}
                title={tr("Reset filters", "Limpar filtros")}
                className="h-8 w-8 shrink-0 text-muted-foreground hover:text-foreground"
              >
                <RotateCcw className="size-3.5" />
              </Button>
            )}
          </div>
        </div>

        {/* 1-Click Quick Scouting Presets */}
        <div className="flex flex-wrap items-center gap-1.5">
          {[
            {
              key: "myClub",
              label: tr("My Club", "Meu Clube"),
              active: filters.myClubOnly,
              onClick: () =>
                setFilters((f) => ({
                  ...f,
                  myClubOnly: !f.myClubOnly,
                  freeAgentsOnly: false,
                })),
            },
            {
              key: "shortlist",
              label: tr("Shortlist", "Preferenciais"),
              active: filters.shortlistedOnly,
              onClick: () =>
                setFilters((f) => ({ ...f, shortlistedOnly: !f.shortlistedOnly })),
            },
            {
              key: "wonderkids",
              label: tr("Wonderkids (≤21)", "Promessas (≤21)"),
              active: filters.wonderkidsOnly,
              onClick: () =>
                setFilters((f) => ({ ...f, wonderkidsOnly: !f.wonderkidsOnly })),
            },
            {
              key: "expiring",
              label: tr("Expiring ≤6m", "A expirar ≤6m"),
              active: filters.expiringSoon,
              onClick: () =>
                setFilters((f) => ({ ...f, expiringSoon: !f.expiringSoon })),
            },
            {
              key: "free",
              label: tr("Free Agents", "Jogadores Livres"),
              active: filters.freeAgentsOnly,
              onClick: () =>
                setFilters((f) => ({
                  ...f,
                  freeAgentsOnly: !f.freeAgentsOnly,
                  myClubOnly: false,
                  club: !f.freeAgentsOnly ? "" : f.club,
                })),
            },
            {
              key: "sameGender",
              label: tr("Same gender", "Mesmo género"),
              active: filters.sameGenderOnly,
              onClick: () =>
                setFilters((f) => ({ ...f, sameGenderOnly: !f.sameGenderOnly })),
            },
            {
              key: "highPa",
              label: tr("High Potential (PA ≥150)", "Alto Potencial (PA ≥150)"),
              active: isHighPotentialActive,
              onClick: () =>
                setFilters((f) => ({ ...f, minPa: f.minPa === "150" ? "" : "150" })),
            },
          ].map((preset) => (
            <button
              key={preset.key}
              type="button"
              onClick={preset.onClick}
              className={cn(
                "inline-flex h-6 items-center rounded-full border px-2.5 text-[11px] font-medium transition-colors",
                preset.active
                  ? "border-emerald-500/45 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : "border-border/80 bg-[var(--bg-canvas)] text-muted-foreground hover:border-border hover:text-foreground"
              )}
            >
              {preset.label}
            </button>
          ))}
        </div>

        {/* Collapsible Advanced Filters */}
        <Collapsible open={advancedOpen} onOpenChange={setAdvancedOpen}>
          <CollapsibleContent>
            <div className="grid grid-cols-2 gap-2 border-t border-border/70 pt-3 sm:grid-cols-3 lg:grid-cols-5">
              <div className="space-y-1">
                <label className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                  {tr("Age Min / Max", "Idade Min / Max")}
                </label>
                <div className="flex gap-1">
                  <Input
                    type="number"
                    placeholder="15"
                    value={filters.minAge}
                    onChange={(e) => setFilters((f) => ({ ...f, minAge: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                  <Input
                    type="number"
                    placeholder="40"
                    value={filters.maxAge}
                    onChange={(e) => setFilters((f) => ({ ...f, maxAge: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                  CA Min / Max
                </label>
                <div className="flex gap-1">
                  <Input
                    type="number"
                    placeholder="1"
                    value={filters.minCa}
                    onChange={(e) => setFilters((f) => ({ ...f, minCa: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                  <Input
                    type="number"
                    placeholder="200"
                    value={filters.maxCa}
                    onChange={(e) => setFilters((f) => ({ ...f, maxCa: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                  PA Min / Max
                </label>
                <div className="flex gap-1">
                  <Input
                    type="number"
                    placeholder="1"
                    value={filters.minPa}
                    onChange={(e) => setFilters((f) => ({ ...f, minPa: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                  <Input
                    type="number"
                    placeholder="200"
                    value={filters.maxPa}
                    onChange={(e) => setFilters((f) => ({ ...f, maxPa: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                  {tr("Max Value / Wage", "Valor / Salário Máx.")}
                </label>
                <div className="flex gap-1">
                  <Input
                    type="number"
                    placeholder={tr("Value", "Valor")}
                    value={filters.maxValue}
                    onChange={(e) => setFilters((f) => ({ ...f, maxValue: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                  <Input
                    type="number"
                    placeholder={tr("Wage", "Salário")}
                    value={filters.maxWage}
                    onChange={(e) => setFilters((f) => ({ ...f, maxWage: e.target.value }))}
                    className="h-7 bg-[var(--bg-canvas)] text-xs tabular-nums"
                  />
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
                  {tr("Nationality", "Nacionalidade")}
                </label>
                <Input
                  value={filters.nationality}
                  onChange={(e) => setFilters((f) => ({ ...f, nationality: e.target.value }))}
                  placeholder={tr("e.g. Portugal", "ex: Portugal")}
                  className="h-7 bg-[var(--bg-canvas)] text-xs"
                />
              </div>
            </div>
          </CollapsibleContent>
        </Collapsible>
      </div>

      {/* Virtualized Scouting Data Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border/80 bg-[var(--bg-surface)]">
        {/* Sticky Table Header (No backdrop-blur for smooth scrolling; right-padded for scrollbar clearance) */}
        <div
          style={{ gridTemplateColumns }}
          className="grid items-center gap-2 border-b border-border/80 bg-[var(--bg-elevated)] py-2 pl-3 pr-5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground select-none"
        >
          <span className="text-center" title={tr("Shortlist", "Preferencial")}>
            <Star className="mx-auto size-3" />
          </span>
          <span className="text-center" title={tr("Compare", "Comparar")}>
            <GitCompareArrows className="mx-auto size-3" />
          </span>
          <button
            type="button"
            onClick={() => handleSort("name")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            {tr("Player", "Jogador")} {renderSortIcon("name")}
          </button>
          <button
            type="button"
            onClick={() => handleSort("clubName")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            {tr("Club", "Clube")} {renderSortIcon("clubName")}
          </button>
          {showNationalityCol && (
            <button
              type="button"
              onClick={() => handleSort("nationality")}
              className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
            >
              {tr("Nation", "País")} {renderSortIcon("nationality")}
            </button>
          )}
          <button
            type="button"
            onClick={() => handleSort("position")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            {tr("Pos", "Pos")} {renderSortIcon("position")}
          </button>
          <button
            type="button"
            onClick={() => handleSort("age")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            {tr("Age", "Id.")} {renderSortIcon("age")}
          </button>
          <button
            type="button"
            onClick={() => handleSort("ca")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            CA {renderSortIcon("ca")}
          </button>
          <button
            type="button"
            onClick={() => handleSort("pa")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            PA {renderSortIcon("pa")}
          </button>
          {showRoleCol && (
            <button
              type="button"
              onClick={() => handleSort("bestRoleScore")}
              className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
            >
              {filters.roleCode
                ? `${tr("Role", "Função")} (${filters.roleCode})`
                : tr("Best Role", "Função")}{" "}
              {renderSortIcon("bestRoleScore")}
            </button>
          )}
          {showValueCol && (
            <button
              type="button"
              onClick={() => handleSort("value")}
              className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
            >
              {tr("Value", "Valor")} {renderSortIcon("value")}
            </button>
          )}
          {showEstValueCol && (
            <button
              type="button"
              onClick={() => handleSort("estValue")}
              className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
            >
              {tr("Est. Val", "Val. Est.")} {renderSortIcon("estValue")}
            </button>
          )}
          {showWageCol && (
            <button
              type="button"
              onClick={() => handleSort("wage")}
              className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
            >
              {tr("Wage", "Salário")} {renderSortIcon("wage")}
            </button>
          )}
          <button
            type="button"
            onClick={() => handleSort("contractEnd")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            {tr("Expires", "Contrato")} {renderSortIcon("contractEnd")}
          </button>
        </div>

        {/* Virtual Scroll Viewport */}
        <div
          ref={scrollParentRef}
          className="min-h-0 flex-1 overflow-auto scrollbar-thin"
        >
          {loading && rows.length === 0 ? (
            <div className="space-y-1.5 p-3">
              {Array.from({ length: 12 }).map((_, idx) => (
                <Skeleton key={idx} className="h-9 w-full rounded-md" />
              ))}
            </div>
          ) : rows.length === 0 ? (
            <div className="flex h-52 flex-col items-center justify-center gap-2 text-center text-xs text-muted-foreground">
              <p>
                {tr(
                  "No players match your active scouting filters.",
                  "Nenhum jogador corresponde aos filtros ativos."
                )}
              </p>
              {hasAnyFilter && (
                <Button size="xs" variant="outline" onClick={() => setFilters(EMPTY_FILTERS)}>
                  {tr("Clear all filters", "Limpar filtros")}
                </Button>
              )}
            </div>
          ) : (
            <div
              style={{
                height: `${virtualizer.getTotalSize()}px`,
                position: "relative",
                width: "100%",
              }}
            >
              {virtualizer.getVirtualItems().map((vRow) => {
                const row = rows[vRow.index];
                if (!row) return null;
                const isSelectedCompare = compareUids.includes(row.uid);
                const isActiveDrawer = activePlayerUid === row.uid;
                const displayRole = row.bestRole || (filters.roleCode ? filters.roleCode : null);
                return (
                  <div
                    key={row.uid}
                    role="button"
                    tabIndex={0}
                    onClick={() => openPlayerDrawer(row.uid)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        openPlayerDrawer(row.uid);
                      }
                    }}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${ROW_HEIGHT}px`,
                      transform: `translateY(${vRow.start}px)`,
                      gridTemplateColumns,
                    }}
                    className={cn(
                      "grid cursor-pointer items-center gap-2 border-b border-border/50 pl-3 pr-5 text-xs transition-colors hover:bg-muted/45 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-emerald-500/70",
                      row.isMyClub && "border-l-2 border-l-emerald-500 bg-emerald-500/[0.04]",
                      isActiveDrawer && "bg-emerald-500/12",
                      isSelectedCompare && "bg-sky-500/[0.08]"
                    )}
                  >
                    {/* Shortlist Star */}
                    <button
                      type="button"
                      onClick={(e) => void handleShortlistRow(e, row)}
                      className="flex items-center justify-center rounded p-1 text-muted-foreground hover:text-amber-500 dark:hover:text-amber-300"
                      title={tr("Toggle Shortlist", "Alternar Preferencial")}
                    >
                      <Star
                        className={cn(
                          "size-3.5",
                          row.isShortlisted && "fill-amber-400 text-amber-500 dark:text-amber-400"
                        )}
                      />
                    </button>

                    {/* Compare Select */}
                    <button
                      type="button"
                      onClick={(e) => toggleCompareUid(e, row.uid)}
                      className={cn(
                        "flex items-center justify-center rounded p-1 transition-colors",
                        isSelectedCompare
                          ? "bg-sky-500/20 text-sky-700 dark:text-sky-300"
                          : "text-muted-foreground/60 hover:bg-muted hover:text-foreground"
                      )}
                      title={tr("Select for Compare", "Selecionar para comparar")}
                    >
                      <GitCompareArrows className="size-3.5" />
                    </button>

                    {/* Player Name + Portrait */}
                    <div className="flex min-w-0 items-center gap-2">
                      <RowAvatar uniqueId={row.uniqueId} name={row.name} />
                      <div className="min-w-0">
                        <div className="truncate font-medium text-foreground">{row.name}</div>
                        {!showNationalityCol && row.nationality && (
                          <div className="truncate text-[10px] text-muted-foreground">
                            {row.nationality}
                          </div>
                        )}
                      </div>
                    </div>

                    {/* Club */}
                    <div className="truncate text-muted-foreground">
                      {row.clubName || tr("Free Agent", "Livre")}
                    </div>

                    {/* Optional Nationality Column */}
                    {showNationalityCol && (
                      <div className="truncate text-muted-foreground">
                        {row.nationality || "—"}
                      </div>
                    )}

                    {/* Position */}
                    <div className="truncate font-mono text-[11px] text-foreground/90">
                      {row.position}
                    </div>

                    {/* Age */}
                    <div className="text-right tabular-nums text-muted-foreground">
                      {row.age}
                    </div>

                    {/* CA */}
                    <div className="flex justify-end">
                      <span
                        className={cn(
                          "inline-flex min-w-9 justify-center rounded border border-border/60 bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] tabular-nums",
                          abilityColorClass(row.ca)
                        )}
                      >
                        {row.ca ?? "—"}
                      </span>
                    </div>

                    {/* PA */}
                    <div className="flex justify-end">
                      <span
                        className={cn(
                          "inline-flex min-w-9 justify-center rounded border border-border/60 bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] tabular-nums",
                          preferences.fogOfWar
                            ? "text-muted-foreground"
                            : abilityColorClass(row.pa)
                        )}
                      >
                        {preferences.fogOfWar ? "?" : (row.pa ?? "—")}
                      </span>
                    </div>

                    {/* Optional Role Score / Suitability Column */}
                    {showRoleCol && (
                      <div className="flex min-w-0 items-center gap-1">
                        {displayRole && row.bestRoleScore != null ? (
                          <>
                            <span className="truncate font-mono text-[11px] text-foreground/90">
                              {displayRole}
                            </span>
                            <span
                              className={cn(
                                "shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold tabular-nums",
                                row.bestRoleScore >= 82
                                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                  : row.bestRoleScore >= 72
                                    ? "bg-sky-500/15 text-sky-700 dark:text-sky-300"
                                    : "bg-muted text-muted-foreground"
                              )}
                            >
                              {Math.round(row.bestRoleScore)}
                            </span>
                          </>
                        ) : row.bestRole ? (
                          <span className="truncate text-[11px] text-foreground/85">
                            {row.bestRole}
                          </span>
                        ) : (
                          <span className="truncate text-[11px] text-muted-foreground">
                            {row.position || "—"}
                          </span>
                        )}
                      </div>
                    )}

                    {/* Optional Value */}
                    {showValueCol && (
                      <div className="text-right tabular-nums text-foreground/90">
                        {formatMoney(row.value ?? row.estValue, moneyOpts)}
                      </div>
                    )}

                    {/* Optional Estimated Value */}
                    {showEstValueCol && (
                      <div className="text-right tabular-nums text-muted-foreground">
                        {formatMoney(row.estValue, moneyOpts)}
                      </div>
                    )}

                    {/* Optional Wage */}
                    {showWageCol && (
                      <div className="text-right tabular-nums text-muted-foreground">
                        {formatWage(row.wage, preferences.wagePeriod, moneyOpts)}
                      </div>
                    )}

                    {/* Contract End */}
                    <div className="text-right text-[11px] tabular-nums text-muted-foreground">
                      {formatGameDate(row.contractEnd, preferences.dateStyle)}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Windowed Pagination Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/80 bg-[var(--bg-elevated)]/60 px-3 py-2 text-xs text-muted-foreground">
          <div className="tabular-nums">
            {total === 0
              ? tr("0 players", "0 jogadores")
              : tr(
                  `Showing ${(page * WINDOW_LIMIT + 1).toLocaleString()}–${Math.min(
                    (page + 1) * WINDOW_LIMIT,
                    total
                  ).toLocaleString()} of ${total.toLocaleString()}`,
                  `A mostrar ${(page * WINDOW_LIMIT + 1).toLocaleString()}–${Math.min(
                    (page + 1) * WINDOW_LIMIT,
                    total
                  ).toLocaleString()} de ${total.toLocaleString()}`
                )}
          </div>
          <div className="flex items-center gap-1.5">
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={page === 0 || loading}
              onClick={() => setPage((p) => Math.max(0, p - 1))}
              className="gap-1"
            >
              <ChevronLeft className="size-3.5" />
              {tr("Prev", "Anterior")}
            </Button>
            <span className="px-2 text-[11px] font-medium tabular-nums text-foreground">
              {page + 1} / {totalPages}
            </span>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={page + 1 >= totalPages || loading}
              onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
              className="gap-1"
            >
              {tr("Next", "Seguinte")}
              <ChevronRight className="size-3.5" />
            </Button>
          </div>
        </div>
      </div>

      {/* Synced Player Profile Sheet */}
      <PlayerProfileSheet
        uid={activePlayerUid}
        open={activePlayerUid != null}
        onOpenChange={(open) => {
          if (!open) closeAllDrawers();
        }}
        onCompareWith={handleCompareFromSheet}
        onShortlistChanged={(uid, shortlisted) => {
          setRows((prev) =>
            prev.map((r) => (r.uid === uid ? { ...r, isShortlisted: shortlisted } : r))
          );
        }}
        onSavedEdit={() => setReloadNonce((n) => n + 1)}
      />

      {/* Side-by-Side Comparison Sheet */}
      <PlayerCompareSheet
        playerAUid={compareUids[0] ?? null}
        playerBUid={compareUids[1] ?? null}
        open={compareOpen && compareUids.length === 2}
        onOpenChange={setCompareOpen}
        onSwap={() =>
          setCompareUids((prev) => (prev.length === 2 ? [prev[1], prev[0]] : prev))
        }
      />
    </div>
  );
}
