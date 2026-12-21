import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bot,
  ExternalLink,
  Image as ImageIcon,
  ImageOff,
  Loader2,
  RefreshCw,
  Search,
  Sparkles,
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
  type NewGenRowDto,
  type PlayerProfileDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  attrBadgeClass,
  formatGameDate,
  formatMoney,
  initialsFor,
  wagePeriodSuffix,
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
  React.useEffect(() => { setFailed(false); }, [uniqueId]);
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
        "flex shrink-0 items-center justify-center border border-emerald-500/25 bg-emerald-500/10 font-semibold text-emerald-300",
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
      <ArrowUp className="size-3 text-emerald-400" />
    ) : (
      <ArrowDown className="size-3 text-emerald-400" />
    );
  };

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const wageOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
      suffix: wagePeriodSuffix(preferences.wagePeriod),
    }),
    [preferences.currencyCode, preferences.moneyScale, preferences.wagePeriod]
  );

  const handleAskOpenCode = (player: PlayerProfileDto) => {
    const chat = useChatStore.getState();
    chat.setOpen(true);
    const prompt = isPt
      ? `Analisa o NewGen ${player.name} (${player.age} anos, ${player.positions.join(", ")}, ${player.clubName}): potencial de desenvolvimento, personalidade (${player.personality ?? "desconhecida"}) e plano de treino ideal.`
      : `Analyze NewGen ${player.name} (age ${player.age}, ${player.positions.join(", ")}, ${player.clubName}): development ceiling, personality (${player.personality ?? "unknown"}), and recommended training/loan pathway.`;
    void chat.sendMessage(prompt, {
      savePath: activeSave?.path ?? null,
      snapshotId: activeSnapshotId,
      clubName: player.clubName,
      gameDate: activeSave?.gameDate ?? null,
      activeView: "newgens",
      selectedPlayerUid: player.uid,
    });
  };

  if (activeSnapshotId == null) {
    return (
      <div className="mx-auto flex h-full max-w-4xl flex-col items-center justify-center gap-3 p-8 text-center">
        <Sparkles className="size-10 text-muted-foreground/50" />
        <h2 className="text-base font-semibold text-foreground">
          {L("No Imported Snapshot", "Nenhum Snapshot Importado")}
        </h2>
        <p className="max-w-md text-xs text-muted-foreground">
          {L(
            "Import a Football Manager save to scout NewGens, intake years, personalities, and portrait coverage.",
            "Importa uma gravação do Football Manager para explorar NewGens, anos de geração, personalidades e retratos."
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
            {t("view.newgens")}
          </h2>
          <p className="text-xs text-muted-foreground">
            {L(
              "Generated youth prospects with portrait coverage badges, intake year, personality, and instant profile inspection.",
              "Jovens gerados no jogo com estado de retrato, ano de entrada, personalidade e inspeção rápida de perfil."
            )}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Badge variant="outline" className="tabular-nums text-xs text-muted-foreground">
            {displayedRows.length.toLocaleString()} / {total.toLocaleString()} NewGens
          </Badge>
          <Button size="sm" variant="outline" onClick={() => void fetchNewgens()} disabled={loading}>
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {L("Refresh", "Atualizar")}
          </Button>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-[var(--bg-surface)] p-2.5">
        <div className="relative min-w-56 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={L(
              "Search name, club, nation, position, personality...",
              "Pesquisar nome, clube, país, posição, personalidade..."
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
        <div className="flex items-center gap-1.5">
          <Button
            size="xs"
            variant={faceFilter === "all" ? "default" : "outline"}
            onClick={() => setFaceFilter("all")}
            className="tabular-nums"
          >
            {L("All", "Todos")} ({rows.length})
          </Button>
          <Button
            size="xs"
            variant={faceFilter === "has_face" ? "default" : "outline"}
            onClick={() => setFaceFilter("has_face")}
            className="tabular-nums"
          >
            <ImageIcon className="size-3" />
            {L("Has Face", "Com Foto")} ({stats.withFace})
          </Button>
          <Button
            size="xs"
            variant={faceFilter === "no_face" ? "default" : "outline"}
            onClick={() => setFaceFilter("no_face")}
            className="tabular-nums"
          >
            <ImageOff className="size-3" />
            {L("Missing Face", "Sem Foto")} ({stats.withoutFace})
          </Button>
        </div>
      </div>

      {/* Virtualized Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
        <div className="grid shrink-0 grid-cols-[minmax(200px,2fr)_95px_minmax(100px,1fr)_52px_minmax(130px,1.2fr)_minmax(95px,1fr)_58px_58px_72px_minmax(115px,1.1fr)] items-center gap-2 border-b border-border bg-[var(--bg-elevated)] px-3 py-2 text-[11px] font-medium text-muted-foreground select-none">
          <button
            type="button"
            onClick={() => toggleSort("name")}
            className="flex items-center gap-1 text-left hover:text-foreground"
          >
            <span>{L("Player", "Jogador")}</span>
            {renderSortIcon("name")}
          </button>
          <div>{L("Portrait", "Retrato")}</div>
          <div>{L("Position", "Posição")}</div>
          <button
            type="button"
            onClick={() => toggleSort("age")}
            className="flex items-center justify-end gap-1 hover:text-foreground"
          >
            <span>{L("Age", "Id.")}</span>
            {renderSortIcon("age")}
          </button>
          <div>{L("Club", "Clube")}</div>
          <div>{L("Nation", "País")}</div>
          <button
            type="button"
            onClick={() => toggleSort("ca")}
            className="flex items-center justify-end gap-1 hover:text-foreground"
          >
            <span>CA</span>
            {renderSortIcon("ca")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("pa")}
            className="flex items-center justify-end gap-1 hover:text-foreground"
          >
            <span>PA</span>
            {renderSortIcon("pa")}
          </button>
          <button
            type="button"
            onClick={() => toggleSort("intakeYear")}
            className="flex items-center justify-end gap-1 hover:text-foreground"
          >
            <span>{L("Intake", "Ano")}</span>
            {renderSortIcon("intakeYear")}
          </button>
          <div>{L("Personality", "Personalidade")}</div>
        </div>

        <div ref={parentRef} className="min-h-0 flex-1 overflow-y-auto">
          {loading && displayedRows.length === 0 ? (
            <div className="flex h-48 items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-400" />
              <span>{L("Loading NewGens...", "A carregar NewGens...")}</span>
            </div>
          ) : displayedRows.length === 0 ? (
            <div className="flex h-48 flex-col items-center justify-center gap-1 text-xs text-muted-foreground">
              <Sparkles className="size-6 opacity-40" />
              <span>{L("No NewGens match your filter.", "Nenhum NewGen corresponde ao filtro.")}</span>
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
                const row = displayedRows[vRow.index];
                return (
                  <div
                    key={row.uid}
                    onClick={() => setSelectedUid(row.uid)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className={cn(
                      "grid cursor-pointer grid-cols-[minmax(200px,2fr)_95px_minmax(100px,1fr)_52px_minmax(130px,1.2fr)_minmax(95px,1fr)_58px_58px_72px_minmax(115px,1.1fr)] items-center gap-2 border-b border-border/60 px-3 text-xs transition-colors hover:bg-muted/50",
                      selectedUid === row.uid && "bg-emerald-500/10"
                    )}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <NewGenAvatar uniqueId={row.uniqueId} name={row.name} />
                      <span className="truncate font-medium text-foreground">{row.name}</span>
                    </div>
                    <div>
                      {row.hasFace ? (
                        <Badge
                          variant="outline"
                          className="border-emerald-500/35 bg-emerald-500/10 text-[10px] text-emerald-300"
                        >
                          <ImageIcon className="size-2.5" />
                          {L("Face", "Foto")}
                        </Badge>
                      ) : (
                        <Badge
                          variant="outline"
                          className="border-amber-500/35 bg-amber-500/10 text-[10px] text-amber-300"
                        >
                          <ImageOff className="size-2.5" />
                          {L("Missing", "Sem foto")}
                        </Badge>
                      )}
                    </div>
                    <div className="truncate font-mono text-[11px] text-muted-foreground">
                      {row.position}
                    </div>
                    <div className="text-right tabular-nums text-foreground">{row.age}</div>
                    <div className="truncate text-foreground">{row.clubName || "—"}</div>
                    <div className="truncate text-muted-foreground">{row.nationality || "—"}</div>
                    <div className={cn("text-right tabular-nums", abilityColorClass(row.ca))}>
                      {row.ca ?? "—"}
                    </div>
                    <div className={cn("text-right tabular-nums", abilityColorClass(row.pa))}>
                      {preferences.fogOfWar ? "—" : row.pa ?? "—"}
                    </div>
                    <div className="text-right tabular-nums text-muted-foreground">
                      {row.intakeYear ?? "—"}
                    </div>
                    <div className="truncate text-muted-foreground">{row.personality ?? "—"}</div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Player Profile Sheet */}
      <Sheet
        open={selectedUid != null}
        onOpenChange={(open) => {
          if (!open) setSelectedUid(null);
        }}
      >
        <SheetContent
          side="right"
          className="flex w-full flex-col gap-0 overflow-hidden bg-[var(--bg-surface)] p-0 sm:max-w-xl"
        >
          {profileLoading || !profile ? (
            <div className="flex h-full items-center justify-center gap-2 text-xs text-muted-foreground">
              <Loader2 className="size-4 animate-spin text-emerald-400" />
              <span>{L("Loading player profile...", "A carregar perfil do jogador...")}</span>
            </div>
          ) : (
            <>
              <SheetHeader className="border-b border-border bg-[var(--bg-elevated)] p-4 pr-10">
                <div className="flex items-start gap-3">
                  <NewGenAvatar uniqueId={profile.uniqueId} name={profile.name} size="lg" />
                  <div className="min-w-0 flex-1">
                    <SheetTitle className="truncate text-base font-semibold">
                      {profile.fullName || profile.name}
                    </SheetTitle>
                    <SheetDescription className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs">
                      <span>{profile.clubName}</span>
                      <span>·</span>
                      <span>{profile.nationality}</span>
                      <span>·</span>
                      <span className="tabular-nums">
                        {L("Age", "Idade")} {profile.age}
                      </span>
                    </SheetDescription>
                  </div>
                </div>
                <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-1.5">
                    {profile.positions.slice(0, 3).map((pos) => (
                      <Badge key={pos} variant="secondary" className="font-mono text-[10px]">
                        {pos}
                      </Badge>
                    ))}
                    <Badge variant="outline" className="tabular-nums">
                      CA{" "}
                      <span className={cn("ml-1", abilityColorClass(profile.ca))}>
                        {profile.ca ?? "—"}
                      </span>
                    </Badge>
                    {!preferences.fogOfWar && (
                      <Badge variant="outline" className="tabular-nums">
                        PA{" "}
                        <span className={cn("ml-1", abilityColorClass(profile.pa))}>
                          {profile.pa ?? "—"}
                        </span>
                      </Badge>
                    )}
                  </div>
                  <div className="flex items-center gap-1.5">
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() => {
                        const uid = profile.uid;
                        setSelectedUid(null);
                        openPlayerDrawer(uid);
                        setView("players");
                      }}
                    >
                      <ExternalLink className="size-3" />
                      {L("Full Profile", "Perfil Completo")}
                    </Button>
                    <Button
                      size="xs"
                      variant="secondary"
                      onClick={() => handleAskOpenCode(profile)}
                    >
                      <Bot className="size-3 text-emerald-400" />
                      {L("Ask OpenCode", "OpenCode")}
                    </Button>
                  </div>
                </div>
              </SheetHeader>

              <div className="min-h-0 flex-1 overflow-y-auto p-4">
                <div className="flex flex-col gap-3">
                  <Card size="sm" className="bg-[var(--bg-canvas)]">
                    <CardContent className="grid grid-cols-2 gap-x-4 gap-y-2 py-3 text-xs sm:grid-cols-3">
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Personality", "Personalidade")}
                        </div>
                        <div className="font-medium text-foreground">
                          {profile.personality ?? "—"}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Preferred Foot", "Pé Preferido")}
                        </div>
                        <div className="font-medium text-foreground">{profile.preferredFoot}</div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Value", "Valor")}
                        </div>
                        <div className="font-medium tabular-nums text-foreground">
                          {formatMoney(profile.value, moneyOpts)}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Wage", "Salário")}
                        </div>
                        <div className="font-medium tabular-nums text-foreground">
                          {formatMoney(profile.wage, wageOpts)}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Contract End", "Fim Contrato")}
                        </div>
                        <div className="font-medium tabular-nums text-foreground">
                          {formatGameDate(profile.contractEnd, preferences.dateStyle)}
                        </div>
                      </div>
                      <div>
                        <div className="text-[11px] text-muted-foreground">
                          {L("Height / Weight", "Altura / Peso")}
                        </div>
                        <div className="font-medium tabular-nums text-foreground">
                          {profile.heightCm ? `${profile.heightCm} cm` : "—"} /{" "}
                          {profile.weightKg ? `${profile.weightKg} kg` : "—"}
                        </div>
                      </div>
                    </CardContent>
                  </Card>

                  {(
                    [
                      [L("Technical", "Técnicos"), profile.attributes.technical],
                      [L("Mental", "Mentais"), profile.attributes.mental],
                      [L("Physical", "Físicos"), profile.attributes.physical],
                      [L("Goalkeeping", "Guarda-Redes"), profile.attributes.goalkeeping],
                    ] as [string, Record<string, number>][]
                  )
                    .filter(([, attrs]) => attrs && Object.keys(attrs).length > 0)
                    .map(([title, attrs]) => (
                      <Card key={title} size="sm" className="bg-[var(--bg-canvas)]">
                        <CardHeader className="pb-1.5">
                          <CardTitle className="text-xs">{title}</CardTitle>
                        </CardHeader>
                        <CardContent className="grid grid-cols-2 gap-x-4 gap-y-1.5 text-xs">
                          {Object.entries(attrs).map(([name, val]) => (
                            <div key={name} className="flex items-center justify-between gap-2">
                              <span className="truncate text-muted-foreground">{name}</span>
                              <span
                                className={cn(
                                  "min-w-6 rounded border px-1.5 py-0.5 text-center text-[11px] tabular-nums",
                                  attrBadgeClass(val)
                                )}
                              >
                                {val}
                              </span>
                            </div>
                          ))}
                        </CardContent>
                      </Card>
                    ))}
                </div>
              </div>
            </>
          )}
        </SheetContent>
      </Sheet>
    </div>
  );
}
