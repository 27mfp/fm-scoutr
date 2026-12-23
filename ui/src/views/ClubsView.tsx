import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bot,
  Building2,
  Check,
  Coins,
  Download,
  Handshake,
  Loader2,
  RefreshCw,
  Save,
  Search,
  Shield,
  Users,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import {
  clubBadgeUrl,
  ipc,
  type ClubProfileDto,
  type ClubRowDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  attrBadgeClass,
  formatCompactNumber,
  formatGameDate,
  formatMoney,
  formatWage,
  initialsFor,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type SortKey =
  | "name"
  | "nation"
  | "reputation"
  | "balance"
  | "transferBudget"
  | "wageBudget"
  | "stadiumCapacity";

type GenderFilter = "all" | "men" | "women";

function normalizeClubGender(raw: string | null | undefined): "men" | "women" | null {
  if (!raw) return null;
  const v = raw.trim().toLowerCase();
  if (v === "women" || v === "female" || v === "w" || v === "f" || v === "feminino") {
    return "women";
  }
  if (v === "men" || v === "male" || v === "m" || v === "masculino") {
    return "men";
  }
  return null;
}

function escapeCsvCell(val: string | number | null | undefined): string {
  if (val == null) return "";
  const s = String(val);
  if (/[",\n\r]/.test(s)) {
    return `"${s.replace(/"/g, '""')}"`;
  }
  return s;
}

function ClubCrest({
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
  const url = failed ? null : clubBadgeUrl(uniqueId);
  const dims = size === "lg" ? "size-11 text-sm rounded-xl" : "size-7 text-[10px] rounded-md";

  if (url) {
    return (
      <img
        src={url}
        alt={name}
        onError={() => setFailed(true)}
        className={cn(
          "shrink-0 border border-border/70 bg-[var(--bg-elevated)] object-contain p-0.5",
          dims
        )}
      />
    );
  }

  return (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center border border-emerald-500/25 bg-emerald-500/10 font-semibold tracking-tight text-emerald-700 dark:text-emerald-300",
        dims
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

const CLUBS_GRID_CLASS =
  "grid-cols-[minmax(220px,2.3fr)_minmax(100px,1fr)_76px_minmax(105px,1fr)_minmax(105px,1fr)_minmax(122px,1.1fr)_minmax(150px,1.4fr)]";

export default function ClubsView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const activeClubUid = useAppStore((s) => s.activeClubUid);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const openStaffDrawer = useAppStore((s) => s.openStaffDrawer);
  const openClubSquad = useAppStore((s) => s.openClubSquad);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const setView = useAppStore((s) => s.setView);
  const filterPlayersByClub = useAppStore((s) => s.filterPlayersByClub);

  const [search, setSearch] = React.useState("");
  const [debouncedSearch, setDebouncedSearch] = React.useState("");
  const [nation, setNation] = React.useState("");
  const [genderFilter, setGenderFilter] = React.useState<GenderFilter>("all");
  const [sortBy, setSortBy] = React.useState<SortKey>("reputation");
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("desc");
  const PAGE_SIZE = 200;
  const [page, setPage] = React.useState(0);
  const [rows, setRows] = React.useState<ClubRowDto[]>([]);
  const [total, setTotal] = React.useState(0);
  const [loading, setLoading] = React.useState(false);

  const [profile, setProfile] = React.useState<ClubProfileDto | null>(null);
  const [profileLoading, setProfileLoading] = React.useState(false);
  const [profileTab, setProfileTab] = React.useState("overview");
  const [noteDraft, setNoteDraft] = React.useState("");
  const [savingNote, setSavingNote] = React.useState(false);
  const [noteSaved, setNoteSaved] = React.useState(false);

  const parentRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    const id = window.setTimeout(() => setDebouncedSearch(search.trim()), 180);
    return () => window.clearTimeout(id);
  }, [search]);

  React.useEffect(() => {
    setPage(0);
  }, [activeSnapshotId, debouncedSearch, nation, genderFilter, sortBy, sortDir]);

  const fetchClubs = React.useCallback(async () => {
    if (activeSnapshotId == null) {
      setRows([]);
      setTotal(0);
      return;
    }
    setLoading(true);
    try {
      const res = await ipc.clubsQuery({
        snapshotId: activeSnapshotId,
        search: debouncedSearch || undefined,
        nation: nation.trim() || undefined,
        gender: genderFilter,
        sortBy,
        sortDir,
        offset: page * PAGE_SIZE,
        limit: PAGE_SIZE,
      });
      setRows(res.rows);
      setTotal(res.total);
      if (parentRef.current) {
        parentRef.current.scrollTop = 0;
      }
    } catch (err) {
      toast.error(`${L("Failed to load clubs", "Erro ao carregar clubes")}: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, [activeSnapshotId, debouncedSearch, nation, genderFilter, sortBy, sortDir, page]);

  React.useEffect(() => {
    void fetchClubs();
  }, [fetchClubs]);

  // Client-side fallback sort/filter for mock or partial server sorting
  const displayedRows = React.useMemo(() => {
    const q = debouncedSearch.toLowerCase();
    const nq = nation.trim().toLowerCase();
    let list = rows;
    if (q) {
      list = list.filter(
        (c) =>
          c.name.toLowerCase().includes(q) ||
          c.shortName.toLowerCase().includes(q) ||
          c.nation.toLowerCase().includes(q) ||
          (c.stadiumName ?? "").toLowerCase().includes(q)
      );
    }
    if (nq) {
      list = list.filter((c) => c.nation.toLowerCase().includes(nq));
    }
    if (genderFilter !== "all") {
      list = list.filter((c) => {
        const g = normalizeClubGender(c.gender);
        return g == null || g === genderFilter;
      });
    }
    const dir = sortDir === "asc" ? 1 : -1;
    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "name":
          return a.name.localeCompare(b.name) * dir;
        case "nation":
          return a.nation.localeCompare(b.nation) * dir;
        case "reputation":
          return ((a.reputation ?? -1) - (b.reputation ?? -1)) * dir;
        case "balance":
          return ((a.balance ?? -Infinity) - (b.balance ?? -Infinity)) * dir;
        case "transferBudget":
          return ((a.transferBudget ?? -Infinity) - (b.transferBudget ?? -Infinity)) * dir;
        case "wageBudget":
          return ((a.wageBudget ?? -Infinity) - (b.wageBudget ?? -Infinity)) * dir;
        case "stadiumCapacity":
          return ((a.stadiumCapacity ?? -1) - (b.stadiumCapacity ?? -1)) * dir;
      }
    });
  }, [rows, debouncedSearch, nation, genderFilter, sortBy, sortDir]);

  const virtualizer = useVirtualizer({
    count: displayedRows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 48,
    overscan: 12,
  });

  // Load club profile when activeClubUid changes
  React.useEffect(() => {
    if (activeClubUid == null || activeSnapshotId == null) {
      setProfile(null);
      return;
    }
    let cancelled = false;
    setProfileLoading(true);
    setNoteSaved(false);
    ipc
      .clubProfileGet(activeSnapshotId, activeClubUid)
      .then((dto) => {
        if (cancelled) return;
        setProfile(dto);
        setNoteDraft(dto.note ?? "");
      })
      .catch((err) => {
        if (cancelled) return;
        toast.error(
          `${L("Failed to load club profile", "Erro ao carregar perfil do clube")}: ${String(err)}`
        );
      })
      .finally(() => {
        if (!cancelled) setProfileLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeClubUid, activeSnapshotId]);

  const toggleSort = (key: SortKey) => {
    if (sortBy === key) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortBy(key);
      setSortDir(key === "name" || key === "nation" ? "asc" : "desc");
    }
  };

  const renderSortIcon = (key: SortKey) => {
    if (sortBy !== key) return <ArrowUpDown className="size-3 opacity-40" />;
    return sortDir === "asc" ? (
      <ArrowUp className="size-3 text-emerald-600 dark:text-emerald-400" />
    ) : (
      <ArrowDown className="size-3 text-emerald-600 dark:text-emerald-400" />
    );
  };

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const handleExportCsv = () => {
    if (displayedRows.length === 0) {
      toast.info(L("No clubs to export on this page.", "Sem clubes para exportar nesta página."));
      return;
    }
    const headers = [
      "UID",
      "Name",
      "Short Name",
      "Nation",
      "Gender",
      "Reputation",
      "Balance",
      "Transfer Budget",
      "Wage Budget",
      "Stadium",
      "Stadium Capacity",
    ];
    const csvLines = [
      headers.join(","),
      ...displayedRows.map((c) =>
        [
          c.uid,
          c.name,
          c.shortName,
          c.nation,
          normalizeClubGender(c.gender) ?? "",
          c.reputation,
          c.balance,
          c.transferBudget,
          c.wageBudget,
          c.stadiumName,
          c.stadiumCapacity,
        ]
          .map(escapeCsvCell)
          .join(",")
      ),
    ];
    const blob = new Blob([csvLines.join("\n")], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `clubs-page-${page + 1}.csv`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    toast.success(
      L(
        `Exported ${displayedRows.length.toLocaleString()} clubs to CSV`,
        `Exportados ${displayedRows.length.toLocaleString()} clubes para CSV`
      )
    );
  };

  const handleSaveNote = async () => {
    if (!profile) return;
    const careerKey = activeSave?.careerKey ?? "default";
    setSavingNote(true);
    try {
      await ipc.clubNoteSave(careerKey, profile.uid, noteDraft);
      setProfile((prev) => (prev ? { ...prev, note: noteDraft } : prev));
      setNoteSaved(true);
      toast.success(L("Club note saved", "Nota do clube guardada"));
    } catch (err) {
      toast.error(`${L("Failed to save note", "Erro ao guardar nota")}: ${String(err)}`);
    } finally {
      setSavingNote(false);
    }
  };

  const handleAskOpenCode = (club: ClubProfileDto) => {
    const chat = useChatStore.getState();
    chat.setOpen(true);
    chat.attachContext({
      id: `club-${club.uid}`,
      label: club.name,
      kind: "club",
    });
    const prompt = isPt
      ? `Analisa o clube ${club.name} (${club.nation}): situação financeira, infraestruturas, equipa técnica e possíveis oportunidades de mercado ou alvos.`
      : `Analyze ${club.name} (${club.nation}): financial health, facilities, staff setup, and potential squad/market opportunities.`;
    void chat.sendMessage(prompt, {
      savePath: activeSave?.path ?? null,
      snapshotId: activeSnapshotId,
      clubName: club.name,
      gameDate: activeSave?.gameDate ?? null,
      activeView: "clubs",
      selectedClubUid: club.uid,
    });
  };

  const handleViewSquad = (club: ClubProfileDto) => {
    openClubSquad(club.uid);
  };

  if (activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-4xl flex-col items-center justify-center gap-3 p-8 text-center">
        <Building2 className="size-10 text-muted-foreground/50" />
        <h2 className="text-base font-semibold text-foreground">
          {L("No Imported Snapshot", "Nenhum Snapshot Importado")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Select and import a Football Manager save to browse clubs, finances, facilities, and club notes.",
            "Seleciona e importa uma gravação do Football Manager para explorar clubes, finanças, infraestruturas e notas."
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
            {t("view.clubs")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Searchable clubs database with finances, stadiums, facilities, staff, and per-career notes.",
              "Base de dados pesquisável de clubes com finanças, estádios, infraestruturas, staff e notas por carreira."
            )}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline" className="tabular-nums text-xs text-muted-foreground">
            {total === 0
              ? `0 ${L("clubs", "clubes")}`
              : `${(page * PAGE_SIZE + 1).toLocaleString()}–${Math.min(
                  (page + 1) * PAGE_SIZE,
                  total
                ).toLocaleString()} / ${total.toLocaleString()} ${L("clubs", "clubes")}`}
          </Badge>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={handleExportCsv}
            disabled={displayedRows.length === 0}
            className="gap-1.5 text-xs"
          >
            <Download className="size-3.5" />
            {L("Export CSV", "Exportar CSV")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => void fetchClubs()}
            disabled={loading}
            className="gap-1.5 text-xs"
          >
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {L("Refresh", "Atualizar")}
          </Button>
        </div>
      </div>

      {/* Filter Bar */}
      <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border bg-[var(--bg-surface)] p-2.5">
        <div className="relative min-w-56 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={L("Search club name, short name, stadium...", "Pesquisar clube, sigla, estádio...")}
            className="h-8 pl-8 text-xs"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
            >
              <X className="size-3.5" />
            </button>
          )}
        </div>
        <div className="relative w-44">
          <Input
            value={nation}
            onChange={(e) => setNation(e.target.value)}
            placeholder={L("Filter nation...", "Filtrar país...")}
            className="h-8 text-xs"
          />
        </div>

        {/* Gender Segmented Filter */}
        <div
          role="group"
          aria-label={L("Club gender filter", "Filtro de género do clube")}
          className="inline-flex h-8 items-center rounded-lg border border-border bg-[var(--bg-canvas)] p-0.5 text-xs"
        >
          {(
            [
              { key: "all", label: L("All", "Todos") },
              { key: "men", label: L("Men", "Masculino") },
              { key: "women", label: L("Women", "Feminino") },
            ] as const
          ).map((opt) => (
            <button
              key={opt.key}
              type="button"
              onClick={() => setGenderFilter(opt.key)}
              className={cn(
                "h-7 rounded-md px-2.5 text-xs font-medium transition-colors",
                genderFilter === opt.key
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              {opt.label}
            </button>
          ))}
        </div>

        {(search || nation || genderFilter !== "all") && (
          <Button
            type="button"
            size="xs"
            variant="ghost"
            onClick={() => {
              setSearch("");
              setNation("");
              setGenderFilter("all");
            }}
          >
            {L("Clear", "Limpar")}
          </Button>
        )}
      </div>

      {/* Virtualized Clubs Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
        {/* Table Header */}
        <div
          className={cn(
            "grid shrink-0 items-center gap-3 border-b border-border bg-[var(--bg-elevated)] py-2 pl-3 pr-5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground select-none",
            CLUBS_GRID_CLASS
          )}
        >
          <button
            type="button"
            onClick={() => toggleSort("name")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Club", "Clube")}</span>
            {renderSortIcon("name")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("nation")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Nation", "País")}</span>
            {renderSortIcon("nation")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("reputation")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Rep", "Rep")}</span>
            {renderSortIcon("reputation")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("balance")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Balance", "Saldo")}</span>
            {renderSortIcon("balance")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("transferBudget")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Transfer", "Transf.")}</span>
            {renderSortIcon("transferBudget")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("wageBudget")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Wage Budget", "Orç. Salarial")}</span>
            {renderSortIcon("wageBudget")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("stadiumCapacity")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Stadium", "Estádio")}</span>
            {renderSortIcon("stadiumCapacity")}
          </button>
        </div>

        {/* Scroll Container */}
        <div ref={parentRef} className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
          {loading && displayedRows.length === 0 ? (
            <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-600 dark:text-emerald-400" />
              <span>{L("Loading clubs...", "A carregar clubes...")}</span>
            </div>
          ) : displayedRows.length === 0 ? (
            <div className="flex h-48 flex-col items-center justify-center gap-1 text-xs text-muted-foreground">
              <Building2 className="size-6 opacity-40" />
              <span>{L("No clubs match your filter.", "Nenhum clube corresponde ao filtro.")}</span>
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
                const club = displayedRows[vRow.index];
                const isSelected = activeClubUid === club.uid;
                const negBalance = (club.balance ?? 0) < 0;
                const gender = normalizeClubGender(club.gender);
                return (
                  <div
                    key={club.uid}
                    role="button"
                    tabIndex={0}
                    onClick={() => openClubDrawer(club.uid)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        openClubDrawer(club.uid);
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
                    className={cn(
                      "grid cursor-pointer items-center gap-3 border-b border-border/60 pl-3 pr-5 text-xs transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-emerald-500/70",
                      CLUBS_GRID_CLASS,
                      isSelected && "bg-emerald-500/10"
                    )}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <ClubCrest uniqueId={club.uniqueId} name={club.name} />
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <span className="truncate font-medium text-foreground">{club.name}</span>
                          {gender && (
                            <span
                              title={
                                gender === "women"
                                  ? L("Women's team", "Equipa feminina")
                                  : L("Men's team", "Equipa masculina")
                              }
                              className={cn(
                                "inline-flex shrink-0 items-center rounded border px-1 py-0 text-[9px] font-semibold leading-4 uppercase",
                                gender === "women"
                                  ? "border-fuchsia-500/35 bg-fuchsia-500/10 text-fuchsia-700 dark:text-fuchsia-300"
                                  : "border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                              )}
                            >
                              {gender === "women" ? L("W", "F") : "M"}
                            </span>
                          )}
                        </div>
                        {club.shortName && club.shortName !== club.name && (
                          <div className="truncate text-[10px] text-muted-foreground">
                            {club.shortName}
                          </div>
                        )}
                      </div>
                    </div>
                    <div className="truncate text-muted-foreground">{club.nation || "—"}</div>
                    <div className="text-right font-medium tabular-nums text-foreground">
                      {club.reputation != null ? club.reputation.toLocaleString() : "—"}
                    </div>
                    <div
                      className={cn(
                        "truncate text-right font-medium tabular-nums",
                        club.balance == null
                          ? "text-muted-foreground"
                          : negBalance
                            ? "text-rose-600 dark:text-rose-400"
                            : "text-emerald-600 dark:text-emerald-400"
                      )}
                    >
                      {formatMoney(club.balance, moneyOpts)}
                    </div>
                    <div className="truncate text-right tabular-nums text-foreground">
                      {formatMoney(club.transferBudget, moneyOpts)}
                    </div>
                    <div className="truncate text-right tabular-nums text-muted-foreground">
                      {formatWage(club.wageBudget, preferences.wagePeriod, moneyOpts)}
                    </div>
                    <div className="min-w-0">
                      <div className="truncate text-foreground">{club.stadiumName ?? "—"}</div>
                      {club.stadiumCapacity != null && (
                        <div className="truncate text-[10px] tabular-nums text-muted-foreground">
                          {formatCompactNumber(club.stadiumCapacity)} {L("seats", "lugares")}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
        {total > PAGE_SIZE && (
          <div className="flex shrink-0 items-center justify-between border-t border-border bg-[var(--bg-elevated)] px-3 py-1.5 text-xs text-muted-foreground">
            <span className="tabular-nums">
              {L("Page", "Página")} {page + 1} / {Math.max(1, Math.ceil(total / PAGE_SIZE))}
            </span>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={page === 0 || loading}
                onClick={() => setPage((p) => Math.max(0, p - 1))}
              >
                {L("Previous", "Anterior")}
              </Button>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={(page + 1) * PAGE_SIZE >= total || loading}
                onClick={() => setPage((p) => p + 1)}
              >
                {L("Next", "Seguinte")}
              </Button>
            </div>
          </div>
        )}
      </div>

      {/* Club Profile Sheet */}
      <Sheet
        open={activeClubUid != null}
        onOpenChange={(open) => {
          if (!open) closeAllDrawers();
        }}
      >
        <SheetContent
          side="right"
          className="flex w-full flex-col gap-0 overflow-hidden bg-[var(--bg-surface)] p-0 sm:max-w-xl"
        >
          {profileLoading || !profile ? (
            <div className="flex h-full items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-600 dark:text-emerald-400" />
              <span>{L("Loading club profile...", "A carregar perfil do clube...")}</span>
            </div>
          ) : (
            <>
              <SheetHeader className="border-b border-border bg-[var(--bg-elevated)] p-4 pr-10">
                <div className="flex items-start gap-3">
                  <ClubCrest uniqueId={profile.uniqueId} name={profile.name} size="lg" />
                  <div className="min-w-0 flex-1">
                    <SheetTitle className="truncate text-base font-semibold">
                      {profile.name}
                    </SheetTitle>
                    <SheetDescription className="mt-0.5 flex flex-wrap items-center gap-2 text-xs">
                      <span>{profile.nation}</span>
                      {profile.shortName && (
                        <>
                          <span>·</span>
                          <span>{profile.shortName}</span>
                        </>
                      )}
                      {profile.reputation != null && (
                        <Badge variant="outline" className="tabular-nums text-[10px]">
                          {L("Rep", "Rep")} {profile.reputation.toLocaleString()}
                        </Badge>
                      )}
                    </SheetDescription>
                  </div>
                </div>
                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <Button
                    type="button"
                    size="xs"
                    variant="default"
                    onClick={() => handleViewSquad(profile)}
                  >
                    <Shield className="size-3" />
                    {L("View Squad", "Ver Plantel")}
                  </Button>
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    onClick={() => {
                      closeAllDrawers();
                      filterPlayersByClub(profile.name);
                    }}
                  >
                    <Users className="size-3" />
                    {L("Club Players", "Jogadores")}
                  </Button>
                  <Button
                    type="button"
                    size="xs"
                    variant="secondary"
                    onClick={() => handleAskOpenCode(profile)}
                  >
                    <Bot className="size-3 text-emerald-600 dark:text-emerald-400" />
                    {L("Ask OpenCode", "Perguntar ao OpenCode")}
                  </Button>
                </div>
              </SheetHeader>

              <Tabs
                value={profileTab}
                onValueChange={(v) => setProfileTab(String(v))}
                className="flex min-h-0 flex-1 flex-col gap-0"
              >
                <div className="shrink-0 overflow-x-auto border-b border-border px-4 pt-2 pb-1.5">
                  <TabsList variant="line" className="h-7 gap-1">
                    <TabsTrigger value="overview" className="px-2 text-xs">
                      {L("Overview", "Resumo")}
                    </TabsTrigger>
                    <TabsTrigger value="finances" className="px-2 text-xs">
                      {L("Finances", "Finanças")}
                    </TabsTrigger>
                    <TabsTrigger value="facilities" className="px-2 text-xs">
                      {L("Facilities & Stadium", "Infraestruturas")}
                    </TabsTrigger>
                    <TabsTrigger value="staff" className="px-2 text-xs">
                      {L("Staff", "Staff")} ({profile.staff.length})
                    </TabsTrigger>
                    <TabsTrigger value="affiliates" className="px-2 text-xs">
                      {L("Affiliates & Sponsors", "Afiliados & Patrocínios")}
                    </TabsTrigger>
                  </TabsList>
                </div>

                <div className="min-h-0 flex-1 overflow-y-auto p-4">
                  {/* Overview + Notes */}
                  <TabsContent value="overview" className="mt-0 flex flex-col gap-4">
                    <div className="grid grid-cols-2 gap-2.5">
                      <Card size="sm" className="bg-[var(--bg-canvas)]">
                        <CardHeader className="pb-1">
                          <CardTitle className="text-[11px] font-normal text-muted-foreground">
                            {L("Balance", "Saldo")}
                          </CardTitle>
                        </CardHeader>
                        <CardContent
                          className={cn(
                            "text-sm font-semibold tabular-nums",
                            (profile.finances.balance ?? 0) < 0
                              ? "text-rose-600 dark:text-rose-400"
                              : "text-emerald-600 dark:text-emerald-400"
                          )}
                        >
                          {formatMoney(profile.finances.balance, moneyOpts)}
                        </CardContent>
                      </Card>
                      <Card size="sm" className="bg-[var(--bg-canvas)]">
                        <CardHeader className="pb-1">
                          <CardTitle className="text-[11px] font-normal text-muted-foreground">
                            {L("Transfer Budget", "Orç. Transferências")}
                          </CardTitle>
                        </CardHeader>
                        <CardContent className="text-sm font-semibold tabular-nums">
                          {formatMoney(profile.finances.transferBudget, moneyOpts)}
                        </CardContent>
                      </Card>
                      <Card size="sm" className="bg-[var(--bg-canvas)]">
                        <CardHeader className="pb-1">
                          <CardTitle className="text-[11px] font-normal text-muted-foreground">
                            {L("Wage Budget", "Orçamento Salarial")}
                          </CardTitle>
                        </CardHeader>
                        <CardContent className="text-sm font-semibold tabular-nums">
                          {formatWage(profile.finances.wageBudget, preferences.wagePeriod, moneyOpts)}
                        </CardContent>
                      </Card>
                      <Card size="sm" className="bg-[var(--bg-canvas)]">
                        <CardHeader className="pb-1">
                          <CardTitle className="text-[11px] font-normal text-muted-foreground">
                            {L("Main Stadium", "Estádio Principal")}
                          </CardTitle>
                        </CardHeader>
                        <CardContent className="truncate text-sm font-semibold">
                          {profile.stadiums[0]?.name ?? "—"}
                          {profile.stadiums[0]?.capacity != null && (
                            <span className="ml-1.5 text-xs font-normal tabular-nums text-muted-foreground">
                              ({formatCompactNumber(profile.stadiums[0].capacity)})
                            </span>
                          )}
                        </CardContent>
                      </Card>
                    </div>

                    <Separator />

                    {/* Editable per-career Club Notes */}
                    <div className="flex flex-col gap-2">
                      <div className="flex items-center justify-between">
                        <div>
                          <h3 className="text-xs font-semibold text-foreground">
                            {L("Club Notes (Per Career)", "Notas do Clube (Por Carreira)")}
                          </h3>
                          <p className="text-[11px] text-muted-foreground">
                            {L(
                              "Track scouting notes, rival weaknesses, or negotiation history.",
                              "Regista notas de scouting, pontos fracos de rivais ou histórico de negociações."
                            )}
                          </p>
                        </div>
                        {noteSaved && (
                          <Badge
                            variant="outline"
                            className="border-emerald-500/30 text-emerald-600 dark:text-emerald-400"
                          >
                            <Check className="size-3" />
                            {L("Saved", "Guardado")}
                          </Badge>
                        )}
                      </div>
                      <Textarea
                        value={noteDraft}
                        onChange={(e) => {
                          setNoteDraft(e.target.value);
                          setNoteSaved(false);
                        }}
                        rows={5}
                        placeholder={L(
                          "Write notes about this club...",
                          "Escreve notas sobre este clube..."
                        )}
                        className="bg-[var(--bg-canvas)] text-xs"
                      />
                      <div className="flex justify-end">
                        <Button
                          type="button"
                          size="xs"
                          onClick={() => void handleSaveNote()}
                          disabled={savingNote}
                        >
                          {savingNote ? (
                            <Loader2 className="size-3 animate-spin" />
                          ) : (
                            <Save className="size-3" />
                          )}
                          {L("Save Note", "Guardar Nota")}
                        </Button>
                      </div>
                    </div>
                  </TabsContent>

                  {/* Finances */}
                  <TabsContent value="finances" className="mt-0 flex flex-col gap-3">
                    <Card size="sm" className="bg-[var(--bg-canvas)]">
                      <CardHeader>
                        <CardTitle className="flex items-center gap-1.5 text-xs">
                          <Coins className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                          {L("Financial Overview", "Resumo Financeiro")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-2.5 text-xs">
                        {[
                          {
                            label: L("Club Balance", "Saldo do Clube"),
                            val: formatMoney(profile.finances.balance, moneyOpts),
                            tone:
                              (profile.finances.balance ?? 0) < 0
                                ? "text-rose-600 dark:text-rose-400"
                                : "text-emerald-600 dark:text-emerald-400",
                          },
                          {
                            label: L("Transfer Budget", "Orçamento de Transferências"),
                            val: formatMoney(profile.finances.transferBudget, moneyOpts),
                            tone: "text-foreground",
                          },
                          {
                            label: L("Wage Budget", "Orçamento Salarial"),
                            val: formatWage(
                              profile.finances.wageBudget,
                              preferences.wagePeriod,
                              moneyOpts
                            ),
                            tone: "text-foreground",
                          },
                          {
                            label: L("Monthly Income", "Receita Mensal"),
                            val: formatMoney(profile.finances.monthlyIncome, moneyOpts),
                            tone: "text-emerald-600 dark:text-emerald-400",
                          },
                          {
                            label: L("Monthly Expenditure", "Despesa Mensal"),
                            val: formatMoney(profile.finances.monthlyExpense, moneyOpts),
                            tone: "text-rose-600 dark:text-rose-400",
                          },
                        ].map((row) => (
                          <div
                            key={row.label}
                            className="flex items-center justify-between border-b border-border/50 pb-2 last:border-b-0 last:pb-0"
                          >
                            <span className="text-muted-foreground">{row.label}</span>
                            <span className={cn("font-semibold tabular-nums", row.tone)}>
                              {row.val}
                            </span>
                          </div>
                        ))}
                        {profile.finances.monthlyIncome != null &&
                          profile.finances.monthlyExpense != null && (
                            <div className="mt-1 flex items-center justify-between rounded-lg bg-[var(--bg-elevated)] px-3 py-2">
                              <span className="font-medium text-foreground">
                                {L("Net Monthly Cashflow", "Fluxo Mensal Líquido")}
                              </span>
                              <span
                                className={cn(
                                  "font-semibold tabular-nums",
                                  profile.finances.monthlyIncome - profile.finances.monthlyExpense >=
                                    0
                                    ? "text-emerald-600 dark:text-emerald-400"
                                    : "text-rose-600 dark:text-rose-400"
                                )}
                              >
                                {formatMoney(
                                  profile.finances.monthlyIncome - profile.finances.monthlyExpense,
                                  moneyOpts
                                )}
                              </span>
                            </div>
                          )}
                      </CardContent>
                    </Card>
                  </TabsContent>

                  {/* Facilities & Stadium */}
                  <TabsContent value="facilities" className="mt-0 flex flex-col gap-3">
                    <Card size="sm" className="bg-[var(--bg-canvas)]">
                      <CardHeader>
                        <CardTitle className="text-xs">
                          {L("Club Facilities (1–20)", "Infraestruturas (1–20)")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-3">
                        {(
                          [
                            [L("Training Facilities", "Instalações de Treino"), profile.facilities.training],
                            [L("Youth Facilities", "Instalações de Formação"), profile.facilities.youth],
                            [L("Junior Coaching", "Treino de Camadas Jovens"), profile.facilities.juniorCoaching],
                            [L("Youth Recruitment", "Recrutamento Jovem"), profile.facilities.youthRecruitment],
                            [L("Corporate Facilities", "Instalações Corporativas"), profile.facilities.corporate],
                          ] as [string, number | null][]
                        ).map(([label, val]) => (
                          <div key={label} className="flex flex-col gap-1">
                            <div className="flex items-center justify-between text-xs">
                              <span className="text-muted-foreground">{label}</span>
                              <span
                                className={cn(
                                  "rounded border px-1.5 py-0.5 text-[11px] tabular-nums",
                                  attrBadgeClass(val)
                                )}
                              >
                                {val ?? "—"} / 20
                              </span>
                            </div>
                            <Progress value={val != null ? Math.min(100, (val / 20) * 100) : 0} />
                          </div>
                        ))}
                      </CardContent>
                    </Card>

                    <Card size="sm" className="bg-[var(--bg-canvas)]">
                      <CardHeader>
                        <CardTitle className="text-xs">
                          {L("Stadiums", "Estádios")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-2">
                        {profile.stadiums.length === 0 ? (
                          <p className="text-xs text-muted-foreground">
                            {L("No stadium data recorded.", "Sem dados de estádio.")}
                          </p>
                        ) : (
                          profile.stadiums.map((st, idx) => (
                            <div
                              key={`${st.name}-${idx}`}
                              className="flex items-center justify-between rounded-lg border border-border/60 bg-[var(--bg-elevated)] px-3 py-2 text-xs"
                            >
                              <div>
                                <div className="font-medium text-foreground">{st.name}</div>
                                <div className="text-[11px] tabular-nums text-muted-foreground">
                                  {L("Capacity", "Capacidade")}:{" "}
                                  {st.capacity != null ? st.capacity.toLocaleString() : "—"}
                                </div>
                              </div>
                              <Badge variant={st.owned ? "secondary" : "outline"}>
                                {st.owned ? L("Owned", "Próprio") : L("Rented", "Alugado")}
                              </Badge>
                            </div>
                          ))
                        )}
                      </CardContent>
                    </Card>
                  </TabsContent>

                  {/* Staff */}
                  <TabsContent value="staff" className="mt-0 flex flex-col gap-2">
                    {profile.staff.length === 0 ? (
                      <p className="py-6 text-center text-xs text-muted-foreground">
                        {L("No staff linked to this club.", "Sem equipa técnica associada a este clube.")}
                      </p>
                    ) : (
                      profile.staff.map((st) => (
                        <button
                          key={st.uid}
                          type="button"
                          onClick={() => {
                            openStaffDrawer(st.uid);
                            setView("staff");
                          }}
                          className="flex items-center justify-between rounded-lg border border-border/60 bg-[var(--bg-canvas)] px-3 py-2 text-left text-xs transition-colors hover:bg-muted/50"
                        >
                          <div className="min-w-0">
                            <div className="truncate font-medium text-foreground">{st.name}</div>
                            <div className="truncate text-[11px] text-muted-foreground">{st.job}</div>
                          </div>
                          <div className="flex items-center gap-2">
                            <span className="text-[10px] text-muted-foreground">CA</span>
                            <span
                              className={cn(
                                "w-8 text-right tabular-nums",
                                abilityColorClass(st.ca)
                              )}
                            >
                              {st.ca ?? "—"}
                            </span>
                          </div>
                        </button>
                      ))
                    )}
                  </TabsContent>

                  {/* Affiliates & Sponsors */}
                  <TabsContent value="affiliates" className="mt-0 flex flex-col gap-3">
                    <Card size="sm" className="bg-[var(--bg-canvas)]">
                      <CardHeader>
                        <CardTitle className="flex items-center gap-1.5 text-xs">
                          <Coins className="size-3.5 text-sky-600 dark:text-sky-400" />
                          {L("Sponsorships", "Patrocínios")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-2 text-xs">
                        {profile.sponsorships.length === 0 ? (
                          <p className="text-muted-foreground">
                            {L("No active sponsorship records.", "Sem patrocínios ativos registados.")}
                          </p>
                        ) : (
                          profile.sponsorships.map((sp, i) => (
                            <div
                              key={`${sp.name}-${i}`}
                              className="flex items-center justify-between rounded-lg border border-border/60 bg-[var(--bg-elevated)] px-3 py-2"
                            >
                              <div>
                                <div className="font-medium text-foreground">{sp.name}</div>
                                <div className="text-[11px] tabular-nums text-muted-foreground">
                                  {L("Expires", "Termina")}:{" "}
                                  {formatGameDate(sp.expiresOn, preferences.dateStyle)}
                                </div>
                              </div>
                              <div className="font-semibold tabular-nums text-emerald-600 dark:text-emerald-400">
                                {formatMoney(sp.annualValue, moneyOpts)}/{L("yr", "ano")}
                              </div>
                            </div>
                          ))
                        )}
                      </CardContent>
                    </Card>

                    <Card size="sm" className="bg-[var(--bg-canvas)]">
                      <CardHeader>
                        <CardTitle className="flex items-center gap-1.5 text-xs">
                          <Handshake className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                          {L("Affiliate Clubs", "Clubes Afiliados")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-2 text-xs">
                        {profile.affiliates.length === 0 ? (
                          <p className="text-muted-foreground">
                            {L("No affiliate relationships found.", "Sem clubes afiliados registados.")}
                          </p>
                        ) : (
                          profile.affiliates.map((af, i) => (
                            <div
                              key={`${af.clubName}-${i}`}
                              className="flex items-center justify-between rounded-lg border border-border/60 bg-[var(--bg-elevated)] px-3 py-2"
                            >
                              <span className="font-medium text-foreground">{af.clubName}</span>
                              <Badge variant="outline" className="text-[10px]">
                                {af.relationship}
                              </Badge>
                            </div>
                          ))
                        )}
                      </CardContent>
                    </Card>
                  </TabsContent>
                </div>
              </Tabs>
            </>
          )}
        </SheetContent>
      </Sheet>
    </div>
  );
}
