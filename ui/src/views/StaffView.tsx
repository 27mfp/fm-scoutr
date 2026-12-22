import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bot,
  Briefcase,
  Download,
  Loader2,
  RefreshCw,
  Search,
  UserCog,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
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
  type StaffProfileDto,
  type StaffRowDto,
} from "@/lib/ipc";
import type { Language } from "@/lib/i18n";
import {
  abilityColorClass,
  attrBadgeClass,
  formatGameDate,
  formatWage,
  initialsFor,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type SortKey = "name" | "clubName" | "job" | "age" | "ca" | "pa" | "wage" | "contractEnd";

const STAFF_JOB_LABELS: Record<string, { en: string; pt: string }> = {
  manager: { en: "Manager", pt: "Treinador" },
  assistant_manager: { en: "Assistant Manager", pt: "Treinador Adjunto" },
  director_of_football: { en: "Director of Football", pt: "Diretor Desportivo" },
  managing_director: { en: "Managing Director", pt: "Diretor Geral" },
  technical_director: { en: "Technical Director", pt: "Diretor Técnico" },
  head_of_youth_development: { en: "Head of Youth Development", pt: "Diretor de Formação" },
  chief_scout: { en: "Chief Scout", pt: "Olheiro Chefe" },
  scout: { en: "Scout", pt: "Olheiro" },
  chief_doctor: { en: "Chief Doctor", pt: "Médico Chefe" },
  doctor: { en: "Doctor", pt: "Médico" },
  head_physio: { en: "Head Physio", pt: "Fisioterapeuta Chefe" },
  physio: { en: "Physio", pt: "Fisioterapeuta" },
  head_of_sports_science: { en: "Head of Sports Science", pt: "Chefe de Ciência Desportiva" },
  sports_scientist: { en: "Sports Scientist", pt: "Cientista Desportivo" },
  coach: { en: "Coach", pt: "Preparador" },
  first_team_coach: { en: "First Team Coach", pt: "Treinador Principal" },
  goalkeeping_coach: { en: "Goalkeeping Coach", pt: "Treinador de Guarda-Redes" },
  fitness_coach: { en: "Fitness Coach", pt: "Preparador Físico" },
  set_piece_coach: { en: "Set Piece Coach", pt: "Treinador de Bolas Paradas" },
  performance_analyst: { en: "Performance Analyst", pt: "Analista de Desempenho" },
  recruitment_analyst: { en: "Recruitment Analyst", pt: "Analista de Recrutamento" },
  head_performance_analyst: { en: "Head Performance Analyst", pt: "Analista de Desempenho Chefe" },
  loan_manager: { en: "Loan Manager", pt: "Gestor de Empréstimos" },
  reserve_manager: { en: "Reserve Manager", pt: "Treinador de Reservas" },
  b_team_manager: { en: "B Team Manager", pt: "Treinador da Equipa B" },
  u21_manager: { en: "U21 Manager", pt: "Treinador Sub-21" },
  u19_manager: { en: "U19 Manager", pt: "Treinador Sub-19" },
  u18_manager: { en: "U18 Manager", pt: "Treinador Sub-18" },
  youth_coach: { en: "Youth Coach", pt: "Treinador de Formação" },
  chairman: { en: "Chairman", pt: "Presidente" },
  president: { en: "President", pt: "Presidente" },
  owner: { en: "Owner", pt: "Proprietário" },
  director: { en: "Director", pt: "Diretor" },
};

function formatStaffJob(raw: string | null | undefined, lang: Language): string {
  if (!raw) return "—";
  const trimmed = raw.trim();
  if (!trimmed) return "—";
  const key = trimmed.toLowerCase().replace(/[\s-]+/g, "_");
  if (key === "unknown" || key === "none" || key === "unassigned") return "—";
  const mapped = STAFF_JOB_LABELS[key];
  if (mapped) return lang === "pt" ? mapped.pt : mapped.en;
  return trimmed
    .replace(/_/g, " ")
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1).toLowerCase())
    .join(" ");
}

function escapeCsvCell(val: string | number | null | undefined): string {
  if (val == null) return "";
  const s = String(val);
  if (/[",\n\r]/.test(s)) {
    return `"${s.replace(/"/g, '""')}"`;
  }
  return s;
}

function StaffAvatar({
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
        "flex shrink-0 items-center justify-center border border-sky-500/25 bg-sky-500/10 font-semibold text-sky-700 dark:text-sky-300",
        dims
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

const STAFF_GRID_CLASS =
  "grid-cols-[minmax(200px,2fr)_minmax(140px,1.3fr)_minmax(140px,1.3fr)_56px_60px_60px_minmax(100px,1fr)_96px]";

export default function StaffView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const activeStaffUid = useAppStore((s) => s.activeStaffUid);
  const openStaffDrawer = useAppStore((s) => s.openStaffDrawer);
  const closeAllDrawers = useAppStore((s) => s.closeAllDrawers);
  const setView = useAppStore((s) => s.setView);

  const [search, setSearch] = React.useState("");
  const [debouncedSearch, setDebouncedSearch] = React.useState("");
  const [clubFilter, setClubFilter] = React.useState("");
  const [jobFilter, setJobFilter] = React.useState("");
  const [sortBy, setSortBy] = React.useState<SortKey>("ca");
  const [sortDir, setSortDir] = React.useState<"asc" | "desc">("desc");
  const [rows, setRows] = React.useState<StaffRowDto[]>([]);
  const [total, setTotal] = React.useState(0);
  const [loading, setLoading] = React.useState(false);

  const [profile, setProfile] = React.useState<StaffProfileDto | null>(null);
  const [profileLoading, setProfileLoading] = React.useState(false);

  const parentRef = React.useRef<HTMLDivElement>(null);

  const PAGE_SIZE = 200;
  const [page, setPage] = React.useState(0);

  React.useEffect(() => {
    const id = window.setTimeout(() => setDebouncedSearch(search.trim()), 180);
    return () => window.clearTimeout(id);
  }, [search]);

  React.useEffect(() => {
    setPage(0);
  }, [activeSnapshotId, debouncedSearch, clubFilter, jobFilter, sortBy, sortDir]);

  const fetchStaff = React.useCallback(async () => {
    if (activeSnapshotId == null) {
      setRows([]);
      setTotal(0);
      return;
    }
    setLoading(true);
    try {
      const res = await ipc.staffQuery({
        snapshotId: activeSnapshotId,
        search: debouncedSearch || undefined,
        club: clubFilter.trim() || undefined,
        job: jobFilter.trim() || undefined,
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
      toast.error(
        `${L("Failed to load staff", "Erro ao carregar equipa técnica")}: ${String(err)}`
      );
    } finally {
      setLoading(false);
    }
  }, [activeSnapshotId, debouncedSearch, clubFilter, jobFilter, sortBy, sortDir, page]);

  React.useEffect(() => {
    void fetchStaff();
  }, [fetchStaff]);

  const displayedRows = React.useMemo(() => {
    const q = debouncedSearch.toLowerCase();
    const cq = clubFilter.trim().toLowerCase();
    const jq = jobFilter.trim().toLowerCase();
    let list = rows;
    if (q) {
      list = list.filter((s) => {
        const jobLabel = formatStaffJob(s.job, lang).toLowerCase();
        return (
          s.name.toLowerCase().includes(q) ||
          s.clubName.toLowerCase().includes(q) ||
          s.job.toLowerCase().includes(q) ||
          jobLabel.includes(q) ||
          s.nationality.toLowerCase().includes(q)
        );
      });
    }
    if (cq) {
      list = list.filter((s) => s.clubName.toLowerCase().includes(cq));
    }
    if (jq) {
      list = list.filter(
        (s) =>
          s.job.toLowerCase().includes(jq) ||
          formatStaffJob(s.job, lang).toLowerCase().includes(jq)
      );
    }
    const dir = sortDir === "asc" ? 1 : -1;
    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "name":
          return a.name.localeCompare(b.name) * dir;
        case "clubName":
          return a.clubName.localeCompare(b.clubName) * dir;
        case "job":
          return formatStaffJob(a.job, lang).localeCompare(formatStaffJob(b.job, lang)) * dir;
        case "age":
          return ((a.age ?? -1) - (b.age ?? -1)) * dir;
        case "ca":
          return ((a.ca ?? -1) - (b.ca ?? -1)) * dir;
        case "pa":
          return ((a.pa ?? -1) - (b.pa ?? -1)) * dir;
        case "wage":
          return ((a.wage ?? -1) - (b.wage ?? -1)) * dir;
        case "contractEnd":
          return (a.contractEnd ?? "").localeCompare(b.contractEnd ?? "") * dir;
      }
    });
  }, [rows, debouncedSearch, clubFilter, jobFilter, sortBy, sortDir, lang]);

  const virtualizer = useVirtualizer({
    count: displayedRows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 46,
    overscan: 12,
  });

  React.useEffect(() => {
    if (activeStaffUid == null || activeSnapshotId == null) {
      setProfile(null);
      return;
    }
    let cancelled = false;
    setProfileLoading(true);
    ipc
      .staffProfileGet(activeSnapshotId, activeStaffUid)
      .then((dto) => {
        if (!cancelled) setProfile(dto);
      })
      .catch((err) => {
        if (!cancelled) {
          toast.error(`${L("Failed to load staff profile", "Erro ao carregar perfil")}: ${String(err)}`);
        }
      })
      .finally(() => {
        if (!cancelled) setProfileLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeStaffUid, activeSnapshotId]);

  const toggleSort = (key: SortKey) => {
    if (sortBy === key) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortBy(key);
      setSortDir(key === "name" || key === "clubName" || key === "job" ? "asc" : "desc");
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
      toast.info(L("No staff to export on this page.", "Sem técnicos para exportar nesta página."));
      return;
    }
    const headers = [
      "UID",
      "Name",
      "Nationality",
      "Club",
      "Job",
      "Age",
      "CA",
      "PA",
      "Wage",
      "Contract End",
    ];
    const csvLines = [
      headers.join(","),
      ...displayedRows.map((s) =>
        [
          s.uid,
          s.name,
          s.nationality,
          s.clubName,
          formatStaffJob(s.job, lang),
          s.age,
          s.ca,
          preferences.fogOfWar ? "" : s.pa,
          s.wage,
          s.contractEnd,
        ]
          .map(escapeCsvCell)
          .join(",")
      ),
    ];
    const blob = new Blob([csvLines.join("\n")], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `staff-page-${page + 1}.csv`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    toast.success(
      L(
        `Exported ${displayedRows.length.toLocaleString()} staff members to CSV`,
        `Exportados ${displayedRows.length.toLocaleString()} técnicos para CSV`
      )
    );
  };

  const handleAskOpenCode = (staff: StaffProfileDto) => {
    const chat = useChatStore.getState();
    chat.setOpen(true);
    const jobLabel = formatStaffJob(staff.job, lang);
    const prompt = isPt
      ? `Avalia o membro de equipa técnica ${staff.name} (${jobLabel} em ${staff.clubName}): pontos fortes nos atributos, melhor papel de treino/scouting e se vale a pena contratar.`
      : `Evaluate staff member ${staff.name} (${jobLabel} at ${staff.clubName}): attribute strengths, ideal coaching/scouting role, and recruitment value.`;
    void chat.sendMessage(prompt, {
      savePath: activeSave?.path ?? null,
      snapshotId: activeSnapshotId,
      clubName: staff.clubName,
      gameDate: activeSave?.gameDate ?? null,
      activeView: "staff",
      selectedStaffUid: staff.uid,
    });
  };

  if (activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-4xl flex-col items-center justify-center gap-3 p-8 text-center">
        <UserCog className="size-10 text-muted-foreground/50" />
        <h2 className="text-base font-semibold text-foreground">
          {L("No Imported Snapshot", "Nenhum Snapshot Importado")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Import a Football Manager save to search coaches, scouts, medical staff, and directors.",
            "Importa uma gravação do Football Manager para pesquisar treinadores, olheiros, equipa médica e diretores."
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
            {t("view.staff")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Coaches, scouts, analysts, and backroom staff with CA/PA tiers and grouped attributes.",
              "Treinadores, olheiros, analistas e equipa técnica com níveis CA/PA e atributos agrupados."
            )}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline" className="tabular-nums text-xs text-muted-foreground">
            {total === 0
              ? `0 ${L("staff", "técnicos")}`
              : `${(page * PAGE_SIZE + 1).toLocaleString()}–${Math.min(
                  (page + 1) * PAGE_SIZE,
                  total
                ).toLocaleString()} / ${total.toLocaleString()} ${L("staff", "técnicos")}`}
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
            onClick={() => void fetchStaff()}
            disabled={loading}
            className="gap-1.5 text-xs"
          >
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {L("Refresh", "Atualizar")}
          </Button>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border bg-[var(--bg-surface)] p-2.5">
        <div className="relative min-w-52 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={L(
              "Search staff name or nationality...",
              "Pesquisar nome ou nacionalidade..."
            )}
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
        <Input
          value={clubFilter}
          onChange={(e) => setClubFilter(e.target.value)}
          placeholder={L("Club...", "Clube...")}
          className="h-8 w-40 text-xs"
        />
        <Input
          value={jobFilter}
          onChange={(e) => setJobFilter(e.target.value)}
          placeholder={L("Job / Role...", "Função...")}
          className="h-8 w-40 text-xs"
        />
        {(search || clubFilter || jobFilter) && (
          <Button
            type="button"
            size="xs"
            variant="ghost"
            onClick={() => {
              setSearch("");
              setClubFilter("");
              setJobFilter("");
            }}
          >
            {L("Clear", "Limpar")}
          </Button>
        )}
      </div>

      {/* Virtualized Staff Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
        <div
          className={cn(
            "grid shrink-0 items-center gap-2 border-b border-border bg-[var(--bg-elevated)] py-2 pl-3 pr-5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground select-none",
            STAFF_GRID_CLASS
          )}
        >
          <button
            type="button"
            onClick={() => toggleSort("name")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Name", "Nome")}</span>
            {renderSortIcon("name")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("clubName")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Club", "Clube")}</span>
            {renderSortIcon("clubName")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("job")}
            className="flex items-center gap-1 text-left whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Job", "Função")}</span>
            {renderSortIcon("job")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("age")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Age", "Idade")}</span>
            {renderSortIcon("age")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("ca")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>CA</span>
            {renderSortIcon("ca")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("pa")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>PA</span>
            {renderSortIcon("pa")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("wage")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Wage", "Salário")}</span>
            {renderSortIcon("wage")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("contractEnd")}
            className="flex items-center justify-end gap-1 whitespace-nowrap hover:text-foreground"
          >
            <span>{L("Expires", "Contrato")}</span>
            {renderSortIcon("contractEnd")}
          </button>
        </div>

        <div ref={parentRef} className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
          {loading && displayedRows.length === 0 ? (
            <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-600 dark:text-emerald-400" />
              <span>{L("Loading staff...", "A carregar equipa técnica...")}</span>
            </div>
          ) : displayedRows.length === 0 ? (
            <div className="flex h-48 flex-col items-center justify-center gap-1 text-xs text-muted-foreground">
              <Briefcase className="size-6 opacity-40" />
              <span>
                {L(
                  "No staff members match your filters.",
                  "Nenhum técnico corresponde aos filtros."
                )}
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
                const staff = displayedRows[vRow.index];
                const isSelected = activeStaffUid === staff.uid;
                const formattedJob = formatStaffJob(staff.job, lang);
                return (
                  <div
                    key={staff.uid}
                    role="button"
                    tabIndex={0}
                    onClick={() => openStaffDrawer(staff.uid)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        openStaffDrawer(staff.uid);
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
                      "grid cursor-pointer items-center gap-2 border-b border-border/60 pl-3 pr-5 text-xs transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-emerald-500/70",
                      STAFF_GRID_CLASS,
                      isSelected && "bg-emerald-500/10"
                    )}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <StaffAvatar uniqueId={staff.uniqueId} name={staff.name} />
                      <div className="min-w-0">
                        <div className="truncate font-medium text-foreground">{staff.name}</div>
                        <div className="truncate text-[10px] text-muted-foreground">
                          {staff.nationality || "—"}
                        </div>
                      </div>
                    </div>
                    <div className="truncate text-foreground">
                      {staff.clubName || L("Unemployed", "Sem clube")}
                    </div>
                    <div className="truncate">
                      {formattedJob === "—" ? (
                        <span className="text-muted-foreground">—</span>
                      ) : (
                        <Badge
                          variant="secondary"
                          className="max-w-full truncate text-[10px] font-normal"
                        >
                          {formattedJob}
                        </Badge>
                      )}
                    </div>
                    <div className="text-right tabular-nums text-muted-foreground">
                      {staff.age ?? "—"}
                    </div>
                    <div className={cn("text-right tabular-nums", abilityColorClass(staff.ca))}>
                      {staff.ca ?? "—"}
                    </div>
                    <div className={cn("text-right tabular-nums", abilityColorClass(staff.pa))}>
                      {preferences.fogOfWar ? "—" : (staff.pa ?? "—")}
                    </div>
                    <div className="text-right tabular-nums text-foreground">
                      {formatWage(staff.wage, preferences.wagePeriod, moneyOpts)}
                    </div>
                    <div className="text-right tabular-nums text-muted-foreground">
                      {formatGameDate(staff.contractEnd, preferences.dateStyle)}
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

      {/* Staff Profile Sheet */}
      <Sheet
        open={activeStaffUid != null}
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
              <span>{L("Loading staff profile...", "A carregar perfil...")}</span>
            </div>
          ) : (
            <>
              <SheetHeader className="border-b border-border bg-[var(--bg-elevated)] p-4 pr-10">
                <div className="flex items-start gap-3">
                  <StaffAvatar uniqueId={profile.uniqueId} name={profile.name} size="lg" />
                  <div className="min-w-0 flex-1">
                    <SheetTitle className="truncate text-base font-semibold">
                      {profile.name}
                    </SheetTitle>
                    <SheetDescription className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs">
                      <Badge variant="secondary" className="text-[10px]">
                        {formatStaffJob(profile.job, lang)}
                      </Badge>
                      <span>·</span>
                      <span>{profile.clubName || L("Unemployed", "Sem clube")}</span>
                      <span>·</span>
                      <span>{profile.nationality}</span>
                    </SheetDescription>
                  </div>
                </div>
                <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-xs">
                    <Badge variant="outline" className="tabular-nums">
                      {L("Age", "Idade")}: {profile.age ?? "—"}
                    </Badge>
                    <Badge variant="outline" className="tabular-nums">
                      CA:{" "}
                      <span className={cn("ml-1", abilityColorClass(profile.ca))}>
                        {profile.ca ?? "—"}
                      </span>
                    </Badge>
                    {!preferences.fogOfWar && (
                      <Badge variant="outline" className="tabular-nums">
                        PA:{" "}
                        <span className={cn("ml-1", abilityColorClass(profile.pa))}>
                          {profile.pa ?? "—"}
                        </span>
                      </Badge>
                    )}
                  </div>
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

              <div className="min-h-0 flex-1 overflow-y-auto p-4">
                <div className="flex flex-col gap-4">
                  {/* Person / Club / Contract Summary */}
                  <Card size="sm" className="bg-[var(--bg-canvas)]">
                    <CardHeader className="pb-1">
                      <CardTitle className="text-xs">
                        {L("Contract & Role Summary", "Resumo de Contrato e Função")}
                      </CardTitle>
                    </CardHeader>
                    <CardContent className="grid grid-cols-2 gap-x-4 gap-y-2 text-xs">
                      <div>
                        <div className="text-[11px] text-muted-foreground">{L("Club", "Clube")}</div>
                        <div className="font-medium text-foreground">
                          {profile.clubName || L("Unemployed", "Sem clube")}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">{L("Role", "Cargo")}</div>
                        <div className="font-medium text-foreground">
                          {formatStaffJob(profile.contract.role || profile.job, lang)}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">{L("Wage", "Salário")}</div>
                        <div className="font-medium tabular-nums text-foreground">
                          {formatWage(profile.contract.wage, preferences.wagePeriod, moneyOpts)}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Contract Expires", "Fim de Contrato")}
                        </div>
                        <div className="font-medium tabular-nums text-foreground">
                          {formatGameDate(profile.contract.contractEnd, preferences.dateStyle)}
                        </div>
                      </div>
                    </CardContent>
                  </Card>

                  {/* Grouped Attribute & Preference Cards */}
                  {Object.keys(profile.sections).length === 0 ? (
                    <p className="py-6 text-center text-xs text-muted-foreground">
                      {L("No attribute sections available.", "Sem secções de atributos disponíveis.")}
                    </p>
                  ) : (
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      {Object.entries(profile.sections).map(([sectionName, fields]) => (
                        <Card key={sectionName} size="sm" className="bg-[var(--bg-canvas)]">
                          <CardHeader className="pb-1.5">
                            <CardTitle className="text-xs font-semibold text-foreground">
                              {sectionName}
                            </CardTitle>
                          </CardHeader>
                          <CardContent className="flex flex-col gap-1.5 text-xs">
                            {Object.entries(fields).map(([label, rawVal]) => {
                              const num =
                                typeof rawVal === "number"
                                  ? rawVal
                                  : typeof rawVal === "string" && rawVal.trim() !== ""
                                    ? Number(rawVal)
                                    : NaN;
                              const isFmAttr = Number.isFinite(num) && num >= 1 && num <= 20;
                              return (
                                <div
                                  key={label}
                                  className="flex items-center justify-between gap-2 border-b border-border/40 pb-1 last:border-b-0 last:pb-0"
                                >
                                  <span className="truncate text-muted-foreground">{label}</span>
                                  {isFmAttr ? (
                                    <span
                                      className={cn(
                                        "min-w-7 rounded border px-1.5 py-0.5 text-center text-[11px] tabular-nums",
                                        attrBadgeClass(num)
                                      )}
                                    >
                                      {num}
                                    </span>
                                  ) : (
                                    <span className="truncate text-right font-medium tabular-nums text-foreground">
                                      {rawVal == null ? "—" : String(rawVal)}
                                    </span>
                                  )}
                                </div>
                              );
                            })}
                          </CardContent>
                        </Card>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </>
          )}
        </SheetContent>
      </Sheet>
    </div>
  );
}
