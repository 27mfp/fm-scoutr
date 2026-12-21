import * as React from "react";
import { toast } from "sonner";
import {
  AlertTriangle,
  Bot,
  Building2,
  Check,
  Copy,
  GitCompareArrows,
  Loader2,
  Pencil,
  Save,
  Search,
  Star,
} from "lucide-react";
import {
  CartesianGrid,
  Line,
  LineChart,
  XAxis,
  YAxis,
} from "recharts";
import { AttributeRadar } from "@/components/players/AttributeRadar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from "@/components/ui/chart";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import {
  ipc,
  playerPortraitUrl,
  type PlayerEditPatchDto,
  type PlayerHistoryDto,
  type PlayerProfileDto,
  type PlayerProgressionDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  attrBadgeClass,
  attrColorClass,
  formatGameDate,
  formatMoney,
  initialsFor,
  ratingColorClass,
  wagePeriodSuffix,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

export interface PlayerProfileSheetProps {
  uid: number | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCompareWith?: (profile: PlayerProfileDto) => void;
  onShortlistChanged?: (uid: number, shortlisted: boolean) => void;
  onSavedEdit?: () => void;
}

function PlayerPortrait({
  uniqueId,
  name,
  sizeClass = "size-14 text-base",
}: {
  uniqueId: number | null;
  name: string;
  sizeClass?: string;
}) {
  const [failed, setFailed] = React.useState(false);
  const src = playerPortraitUrl(uniqueId);

  React.useEffect(() => {
    setFailed(false);
  }, [uniqueId]);

  if (src && !failed) {
    return (
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className={cn(
          "shrink-0 rounded-xl border border-border/80 bg-[var(--bg-elevated)] object-cover",
          sizeClass
        )}
      />
    );
  }

  return (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center rounded-xl border border-border/80 bg-[var(--bg-elevated)] font-semibold tracking-tight text-emerald-400",
        sizeClass
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

function roleScoreClass(score: number): string {
  if (score >= 85) return "border-emerald-500/35 bg-emerald-500/15 text-emerald-300";
  if (score >= 75) return "border-sky-500/35 bg-sky-500/15 text-sky-300";
  if (score >= 65) return "border-amber-500/35 bg-amber-500/15 text-amber-300";
  return "border-border bg-muted/40 text-muted-foreground";
}

function AttributeGroupTable({
  title,
  entries,
}: {
  title: string;
  entries: [string, number][];
}) {
  if (entries.length === 0) return null;
  return (
    <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-2.5">
      <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
        {title}
      </div>
      <div className="space-y-1">
        {entries.map(([key, val]) => (
          <div
            key={key}
            className="flex items-center justify-between gap-2 rounded px-1 py-0.5 text-xs hover:bg-muted/40"
          >
            <span className="truncate text-foreground/90">{key}</span>
            <span
              className={cn(
                "inline-flex min-w-7 items-center justify-center rounded border px-1.5 py-0.5 text-[11px] tabular-nums",
                attrBadgeClass(val)
              )}
            >
              {val}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

export function PlayerProfileSheet({
  uid,
  open,
  onOpenChange,
  onCompareWith,
  onShortlistChanged,
  onSavedEdit,
}: PlayerProfileSheetProps) {
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const activeSavePath = useAppStore((s) => s.activeSavePath);
  const preferences = useAppStore((s) => s.preferences);
  const filterPlayersByClub = useAppStore((s) => s.filterPlayersByClub);
  const activeSave = useActiveSave();

  const [tab, setTab] = React.useState<string>("attributes");
  const [profile, setProfile] = React.useState<PlayerProfileDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  const [history, setHistory] = React.useState<PlayerHistoryDto | null>(null);
  const [progression, setProgression] = React.useState<PlayerProgressionDto | null>(null);
  const [historyLoading, setHistoryLoading] = React.useState(false);

  const [noteDraft, setNoteDraft] = React.useState("");
  const [savingNote, setSavingNote] = React.useState(false);
  const [togglingShortlist, setTogglingShortlist] = React.useState(false);

  const [fieldSearch, setFieldSearch] = React.useState("");
  const [copiedKey, setCopiedKey] = React.useState<string | null>(null);

  // Edit form state
  const [editCa, setEditCa] = React.useState("");
  const [editPa, setEditPa] = React.useState("");
  const [editWage, setEditWage] = React.useState("");
  const [editContractEnd, setEditContractEnd] = React.useState("");
  const [editCondition, setEditCondition] = React.useState("");
  const [editSharpness, setEditSharpness] = React.useState("");
  const [editMorale, setEditMorale] = React.useState("");
  const [editHealInjury, setEditHealInjury] = React.useState(false);
  const [applyingEdit, setApplyingEdit] = React.useState(false);

  React.useEffect(() => {
    if (!open || uid == null || activeSnapshotId == null) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    setHistory(null);
    setProgression(null);
    setTab("attributes");

    ipc
      .playerProfileGet(activeSnapshotId, uid)
      .then((dto) => {
        if (cancelled) return;
        setProfile(dto);
        setNoteDraft(dto.note ?? "");
        setEditCa(dto.ca != null ? String(dto.ca) : "");
        setEditPa(dto.pa != null ? String(dto.pa) : "");
        setEditWage(dto.wage != null ? String(dto.wage) : "");
        setEditContractEnd(dto.contractEnd ?? "");
        setEditCondition("");
        setEditSharpness("");
        setEditMorale("");
        setEditHealInjury(false);
      })
      .catch((err) => {
        if (cancelled) return;
        setError(String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [open, uid, activeSnapshotId]);

  React.useEffect(() => {
    if (!open || tab !== "history" || uid == null || activeSnapshotId == null) return;
    if (history !== null || progression !== null) return;
    let cancelled = false;
    setHistoryLoading(true);
    const careerKey = activeSave?.careerKey ?? "default";
    Promise.all([
      ipc.playerHistoryGet(activeSnapshotId, uid).catch(() => ({ available: false, rows: [] })),
      ipc.playerProgressionGet(careerKey, uid).catch(() => ({ points: [] })),
    ])
      .then(([histRes, progRes]) => {
        if (cancelled) return;
        setHistory(histRes);
        setProgression(progRes);
      })
      .finally(() => {
        if (!cancelled) setHistoryLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [open, tab, uid, activeSnapshotId, activeSave?.careerKey, history, progression]);

  const handleShortlistToggle = async () => {
    if (!profile || togglingShortlist) return;
    const careerKey = activeSave?.careerKey ?? "default";
    const nextOptimistic = !profile.isShortlisted;
    setTogglingShortlist(true);
    setProfile({ ...profile, isShortlisted: nextOptimistic });
    try {
      const res = await ipc.playerShortlistToggle(careerKey, profile.uid);
      setProfile((prev) => (prev ? { ...prev, isShortlisted: res.shortlisted } : prev));
      onShortlistChanged?.(profile.uid, res.shortlisted);
      toast.success(
        res.shortlisted
          ? tr(`Added ${profile.name} to shortlist`, `${profile.name} adicionado à lista preferencial`)
          : tr(`Removed ${profile.name} from shortlist`, `${profile.name} removido da lista preferencial`)
      );
    } catch (err) {
      setProfile((prev) => (prev ? { ...prev, isShortlisted: !nextOptimistic } : prev));
      toast.error(String(err));
    } finally {
      setTogglingShortlist(false);
    }
  };

  const handleSaveNote = async () => {
    if (!profile || savingNote) return;
    const careerKey = activeSave?.careerKey ?? "default";
    setSavingNote(true);
    try {
      await ipc.playerNoteSave(careerKey, profile.uid, noteDraft);
      setProfile((prev) => (prev ? { ...prev, note: noteDraft } : prev));
      toast.success(tr("Manager note saved", "Nota do treinador guardada"));
    } catch (err) {
      toast.error(String(err));
    } finally {
      setSavingNote(false);
    }
  };

  const handleAskOpenCode = async () => {
    if (!profile) return;
    const chat = useChatStore.getState();
    const app = useAppStore.getState();
    chat.setOpen(true);
    const pill = {
      id: `player-${profile.uid}`,
      kind: "player" as const,
      label: `${profile.name} (${profile.positions[0] ?? ""})`,
      removable: true,
    };
    chat.attachContext(pill);
    await chat.ensureSession(activeSave?.careerKey ?? null);
    const prompt =
      lang === "pt"
        ? `Faz uma análise completa de scouting e encaixe tático de ${profile.name} (${profile.clubName}, ${profile.age} anos, ${profile.positions.join(", ")}, CA ${profile.ca ?? "?"}/PA ${profile.pa ?? "?"}). Quais são os seus pontos fortes, fraquezas, melhor função e se vale a pena contratar/renovar?`
        : `Give me a concise scouting & tactical fit report on ${profile.name} (${profile.clubName}, age ${profile.age}, ${profile.positions.join(", ")}, CA ${profile.ca ?? "?"}/PA ${profile.pa ?? "?"}). Cover strengths, weaknesses, best role/duty, and transfer/contract advice.`;
    await chat.sendMessage(prompt, {
      savePath: app.activeSavePath,
      snapshotId: app.activeSnapshotId,
      clubName: activeSave?.clubName ?? null,
      gameDate: activeSave?.gameDate ?? null,
      activeView: app.activeView,
      selectedPlayerUid: profile.uid,
      attachedLabels: [pill.label],
    });
  };

  const handleApplyEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!profile || !activeSavePath || applyingEdit) return;
    const patch: PlayerEditPatchDto = {
      savePath: activeSavePath,
      playerUid: profile.uid,
    };
    const parseNum = (s: string) => {
      const trimmed = s.trim();
      if (!trimmed) return undefined;
      const n = Number(trimmed);
      return Number.isFinite(n) ? n : undefined;
    };
    const ca = parseNum(editCa);
    const pa = parseNum(editPa);
    const wage = parseNum(editWage);
    const cond = parseNum(editCondition);
    const sharp = parseNum(editSharpness);
    const morale = parseNum(editMorale);
    if (ca !== undefined && ca !== profile.ca) patch.ca = Math.min(200, Math.max(1, Math.round(ca)));
    if (pa !== undefined && pa !== profile.pa) patch.pa = Math.min(200, Math.max(1, Math.round(pa)));
    if (wage !== undefined && wage !== profile.wage) patch.wage = Math.max(0, Math.round(wage));
    if (editContractEnd.trim() && editContractEnd.trim() !== (profile.contractEnd ?? "")) {
      patch.contractEnd = editContractEnd.trim();
    }
    if (cond !== undefined) patch.condition = Math.min(100, Math.max(0, Math.round(cond)));
    if (sharp !== undefined) patch.sharpness = Math.min(100, Math.max(0, Math.round(sharp)));
    if (morale !== undefined) patch.morale = Math.min(100, Math.max(0, Math.round(morale)));
    if (editHealInjury) patch.healInjury = true;

    setApplyingEdit(true);
    try {
      const res = await ipc.playerEditApply(patch);
      if (res.applied) {
        toast.success(
          res.backupPath
            ? tr(
                `Save edit applied (backup: ${res.backupPath})`,
                `Edição aplicada (backup: ${res.backupPath})`
              )
            : tr("Save edit applied", "Edição aplicada com sucesso")
        );
        onSavedEdit?.();
      } else {
        toast.error(tr("Edit was not applied", "A edição não foi aplicada"));
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setApplyingEdit(false);
    }
  };

  const progressionData = React.useMemo(() => {
    return (progression?.points ?? []).map((pt) => ({
      date: formatGameDate(pt.gameDate, preferences.dateStyle),
      ca: pt.ca ?? 0,
      pa: pt.pa ?? 0,
    }));
  }, [progression, preferences.dateStyle]);

  const progressionConfig = React.useMemo<ChartConfig>(
    () => ({
      ca: { label: "CA", color: "#10b981" },
      pa: { label: "PA", color: "#38bdf8" },
    }),
    []
  );

  const filteredFields = React.useMemo(() => {
    if (!profile) return [];
    const q = fieldSearch.trim().toLowerCase();
    return Object.entries(profile.allFields ?? {}).filter(([k, v]) => {
      if (!q) return true;
      return k.toLowerCase().includes(q) || String(v ?? "").toLowerCase().includes(q);
    });
  }, [profile, fieldSearch]);

  const sortedRoles = React.useMemo(() => {
    if (!profile) return [];
    return [...profile.roles].sort((a, b) => b.score - a.score).slice(0, 6);
  }, [profile]);

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="flex h-full w-full flex-col gap-0 overflow-hidden bg-[var(--bg-canvas)] p-0 sm:max-w-[580px] data-[side=right]:sm:max-w-[580px]"
      >
        <SheetHeader className="border-b border-border/80 bg-[var(--bg-surface)] px-5 py-4 pr-12">
          {loading || !profile ? (
            <div className="flex items-center gap-3">
              <Skeleton className="size-14 rounded-xl" />
              <div className="flex-1 space-y-2">
                <Skeleton className="h-5 w-44" />
                <Skeleton className="h-3.5 w-64" />
              </div>
            </div>
          ) : (
            <div className="space-y-3">
              <div className="flex items-start gap-3.5">
                <PlayerPortrait uniqueId={profile.uniqueId} name={profile.name} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <SheetTitle
                      title={profile.fullName}
                      className="truncate text-base font-semibold tracking-tight text-foreground"
                    >
                      {profile.name}
                    </SheetTitle>
                    {profile.isMyClub && (
                      <Badge className="border border-emerald-500/30 bg-emerald-500/15 text-[10px] text-emerald-300">
                        {tr("My Club", "Meu Clube")}
                      </Badge>
                    )}
                  </div>
                  <SheetDescription className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                    {profile.clubName ? (
                      <button
                        type="button"
                        onClick={() => {
                          onOpenChange(false);
                          filterPlayersByClub(profile.clubName);
                        }}
                        className="inline-flex items-center gap-1 font-medium text-emerald-400 hover:underline"
                      >
                        <Building2 className="size-3" />
                        {profile.clubName}
                      </button>
                    ) : (
                      <span>{tr("Free Agent", "Livre")}</span>
                    )}
                    <span>·</span>
                    <span>
                      {profile.nationality}
                      {profile.secondNationality ? ` / ${profile.secondNationality}` : ""}
                    </span>
                    <span>·</span>
                    <span className="tabular-nums">
                      {profile.age} {tr("yrs", "anos")}
                    </span>
                    {profile.heightCm && (
                      <>
                        <span>·</span>
                        <span className="tabular-nums">{profile.heightCm} cm</span>
                      </>
                    )}
                  </SheetDescription>

                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {profile.positions.map((pos) => (
                      <Badge
                        key={pos}
                        variant="secondary"
                        className="h-5 border border-border/70 bg-[var(--bg-elevated)] px-1.5 text-[10px] font-semibold"
                      >
                        {pos}
                      </Badge>
                    ))}
                    <div className="ml-auto flex items-center gap-1.5 tabular-nums">
                      <Badge
                        variant="outline"
                        className={cn(
                          "h-5 border-border/80 bg-[var(--bg-elevated)] px-2 text-[11px]",
                          abilityColorClass(profile.ca)
                        )}
                      >
                        CA {profile.ca ?? "—"}
                      </Badge>
                      {!preferences.fogOfWar && (
                        <Badge
                          variant="outline"
                          className={cn(
                            "h-5 border-border/80 bg-[var(--bg-elevated)] px-2 text-[11px]",
                            abilityColorClass(profile.pa)
                          )}
                        >
                          PA {profile.pa ?? "—"}
                        </Badge>
                      )}
                    </div>
                  </div>
                </div>
              </div>

              {/* Action Strip */}
              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  type="button"
                  size="sm"
                  variant={profile.isShortlisted ? "secondary" : "outline"}
                  disabled={togglingShortlist}
                  onClick={handleShortlistToggle}
                  className={cn(
                    "h-7 gap-1.5 text-xs",
                    profile.isShortlisted &&
                      "border-amber-400/40 bg-amber-500/15 text-amber-300 hover:bg-amber-500/25"
                  )}
                >
                  <Star
                    className={cn(
                      "size-3.5",
                      profile.isShortlisted && "fill-amber-400 text-amber-400"
                    )}
                  />
                  {profile.isShortlisted
                    ? tr("Shortlisted", "Preferencial")
                    : tr("Shortlist", "Preferencial")}
                </Button>

                {onCompareWith && (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    onClick={() => onCompareWith(profile)}
                    className="h-7 gap-1.5 text-xs"
                  >
                    <GitCompareArrows className="size-3.5" />
                    {tr("Compare", "Comparar")}
                  </Button>
                )}

                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={handleAskOpenCode}
                  className="h-7 gap-1.5 border-emerald-500/35 bg-emerald-500/10 text-xs text-emerald-300 hover:bg-emerald-500/20"
                >
                  <Bot className="size-3.5" />
                  {tr("Ask OpenCode", "Perguntar ao OpenCode")}
                </Button>

                <Button
                  type="button"
                  size="sm"
                  variant={tab === "edit" ? "default" : "ghost"}
                  onClick={() => setTab(tab === "edit" ? "attributes" : "edit")}
                  className="ml-auto h-7 gap-1 text-xs"
                >
                  <Pencil className="size-3" />
                  {tr("Edit", "Editar")}
                </Button>
              </div>
            </div>
          )}
        </SheetHeader>

        <ScrollArea className="min-h-0 flex-1">
          <div className="space-y-4 p-5">
            {error && (
              <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-300">
                {error}
              </div>
            )}

            {loading && !profile && (
              <div className="space-y-3">
                <Skeleton className="h-52 w-full rounded-xl" />
                <div className="grid grid-cols-3 gap-2">
                  <Skeleton className="h-44 rounded-lg" />
                  <Skeleton className="h-44 rounded-lg" />
                  <Skeleton className="h-44 rounded-lg" />
                </div>
              </div>
            )}

            {profile && (
              <>
                {/* Radar + Role Suitability Strip */}
                <div className="grid grid-cols-1 gap-3 rounded-xl border border-border/80 bg-[var(--bg-surface)] p-3 sm:grid-cols-12">
                  <div className="sm:col-span-6">
                    <AttributeRadar
                      primaryAttributes={profile.attributes}
                      primaryLabel={profile.name}
                      lang={lang}
                      className="max-h-[205px]"
                    />
                  </div>
                  <div className="flex flex-col justify-between gap-2.5 sm:col-span-6">
                    <div>
                      <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                        {tr("Top Role Suitability", "Melhores Funções")}
                      </div>
                      {sortedRoles.length === 0 ? (
                        <div className="text-xs text-muted-foreground">
                          {tr("No role ratings available.", "Sem avaliações de função.")}
                        </div>
                      ) : (
                        <div className="space-y-1.5">
                          {sortedRoles.map((r, i) => (
                            <div
                              key={`${r.role}-${r.duty}-${i}`}
                              className="flex items-center justify-between gap-2 rounded-md border border-border/60 bg-[var(--bg-elevated)]/60 px-2 py-1 text-xs"
                            >
                              <div className="min-w-0 truncate">
                                <span className="font-medium text-foreground">{r.role}</span>
                                {r.duty && (
                                  <span className="ml-1 text-[11px] text-muted-foreground">
                                    ({r.duty})
                                  </span>
                                )}
                              </div>
                              <div className="flex shrink-0 items-center gap-1.5">
                                <span className="text-[10px] text-muted-foreground">
                                  {r.position}
                                </span>
                                <span
                                  className={cn(
                                    "rounded border px-1.5 py-0.5 text-[11px] font-semibold tabular-nums",
                                    roleScoreClass(r.score)
                                  )}
                                >
                                  {Math.round(r.score)}%
                                </span>
                              </div>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>

                    <div className="grid grid-cols-2 gap-1.5 border-t border-border/70 pt-2 text-[11px]">
                      <div>
                        <div className="text-muted-foreground">{tr("Value", "Valor")}</div>
                        <div className="font-semibold tabular-nums text-foreground">
                          {formatMoney(profile.value, moneyOpts)}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">{tr("Wage", "Salário")}</div>
                        <div className="font-semibold tabular-nums text-foreground">
                          {formatMoney(profile.wage, {
                            ...moneyOpts,
                            suffix: wagePeriodSuffix(preferences.wagePeriod),
                          })}
                        </div>
                      </div>
                    </div>
                  </div>
                </div>

                {/* Detail Tabs */}
                <Tabs
                  value={tab}
                  onValueChange={(v) => setTab(String(v))}
                  className="w-full"
                >
                  <TabsList className="grid w-full grid-cols-5 bg-[var(--bg-surface)]">
                    <TabsTrigger value="attributes" className="text-xs">
                      {tr("Attributes", "Atributos")}
                    </TabsTrigger>
                    <TabsTrigger value="contract" className="text-xs">
                      {tr("Contract", "Contrato")}
                    </TabsTrigger>
                    <TabsTrigger value="history" className="text-xs">
                      {tr("History", "Histórico")}
                    </TabsTrigger>
                    <TabsTrigger value="edit" className="text-xs">
                      {tr("Edit", "Editar")}
                    </TabsTrigger>
                    <TabsTrigger value="fields" className="text-xs">
                      {tr("All Fields", "Campos")}
                    </TabsTrigger>
                  </TabsList>

                  {/* TAB 1: ATTRIBUTES */}
                  <TabsContent value="attributes" className="mt-3 space-y-3">
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                      <AttributeGroupTable
                        title={tr("Technical", "Técnicos")}
                        entries={Object.entries(profile.attributes.technical ?? {})}
                      />
                      <AttributeGroupTable
                        title={tr("Mental", "Mentais")}
                        entries={Object.entries(profile.attributes.mental ?? {})}
                      />
                      <AttributeGroupTable
                        title={tr("Physical", "Físicos")}
                        entries={Object.entries(profile.attributes.physical ?? {})}
                      />
                    </div>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      <AttributeGroupTable
                        title={tr("Goalkeeping", "Guarda-Redes")}
                        entries={Object.entries(profile.attributes.goalkeeping ?? {})}
                      />
                      <AttributeGroupTable
                        title={tr("Set Pieces", "Bolas Paradas")}
                        entries={Object.entries(profile.attributes.setPieces ?? {})}
                      />
                    </div>
                    {!preferences.fogOfWar &&
                      profile.attributes.hidden &&
                      Object.keys(profile.attributes.hidden).length > 0 && (
                        <AttributeGroupTable
                          title={tr("Hidden Attributes", "Atributos Ocultos")}
                          entries={Object.entries(profile.attributes.hidden)}
                        />
                      )}
                  </TabsContent>

                  {/* TAB 2: CONTRACT & INFO */}
                  <TabsContent value="contract" className="mt-3 space-y-3">
                    <div className="grid grid-cols-2 gap-2.5 rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3 text-xs">
                      <div>
                        <div className="text-muted-foreground">{tr("Wage", "Salário")}</div>
                        <div className="mt-0.5 font-semibold tabular-nums">
                          {formatMoney(profile.wage, {
                            ...moneyOpts,
                            suffix: wagePeriodSuffix(preferences.wagePeriod),
                          })}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">
                          {tr("Release Clause", "Cláusula de Rescisão")}
                        </div>
                        <div className="mt-0.5 font-semibold tabular-nums">
                          {profile.releaseClause
                            ? formatMoney(profile.releaseClause, moneyOpts)
                            : "—"}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">
                          {tr("Contract Start", "Início de Contrato")}
                        </div>
                        <div className="mt-0.5 font-medium tabular-nums">
                          {formatGameDate(profile.contractStart, preferences.dateStyle)}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">
                          {tr("Contract Expires", "Fim de Contrato")}
                        </div>
                        <div className="mt-0.5 font-medium tabular-nums">
                          {formatGameDate(profile.contractEnd, preferences.dateStyle)}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">
                          {tr("Personality", "Personalidade")}
                        </div>
                        <div className="mt-0.5 font-medium">
                          {profile.personality ?? "—"}
                        </div>
                      </div>
                      <div>
                        <div className="text-muted-foreground">
                          {tr("Reputation", "Reputação")}
                        </div>
                        <div className="mt-0.5 font-medium tabular-nums">
                          {profile.reputation != null
                            ? profile.reputation.toLocaleString()
                            : "—"}
                        </div>
                      </div>
                    </div>

                    {/* Preferred Feet */}
                    <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3 text-xs">
                      <div className="mb-2 flex items-center justify-between">
                        <span className="font-semibold text-foreground">
                          {tr("Preferred Foot", "Pé Preferido")}
                        </span>
                        <Badge variant="outline" className="text-[11px]">
                          {profile.preferredFoot || "—"}
                        </Badge>
                      </div>
                      <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-1">
                          <div className="flex justify-between text-[11px]">
                            <span className="text-muted-foreground">{tr("Left", "Esquerdo")}</span>
                            <span className={cn("tabular-nums", attrColorClass(profile.leftFoot))}>
                              {profile.leftFoot}/20
                            </span>
                          </div>
                          <Progress value={Math.min(100, (profile.leftFoot / 20) * 100)} />
                        </div>
                        <div className="space-y-1">
                          <div className="flex justify-between text-[11px]">
                            <span className="text-muted-foreground">{tr("Right", "Direito")}</span>
                            <span className={cn("tabular-nums", attrColorClass(profile.rightFoot))}>
                              {profile.rightFoot}/20
                            </span>
                          </div>
                          <Progress value={Math.min(100, (profile.rightFoot / 20) * 100)} />
                        </div>
                      </div>
                    </div>

                    {/* Traits */}
                    <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3 text-xs">
                      <div className="mb-2 font-semibold text-foreground">
                        {tr("Player Traits", "Traços de Jogo")}
                      </div>
                      {profile.traits.length === 0 ? (
                        <div className="text-muted-foreground">
                          {tr("No recorded traits.", "Sem traços registados.")}
                        </div>
                      ) : (
                        <div className="flex flex-wrap gap-1.5">
                          {profile.traits.map((trait) => (
                            <Badge
                              key={trait}
                              variant="secondary"
                              className="border border-border/70 bg-[var(--bg-elevated)] text-[11px]"
                            >
                              {trait}
                            </Badge>
                          ))}
                        </div>
                      )}
                    </div>

                    {/* Manager Note */}
                    <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3 text-xs">
                      <div className="mb-2 flex items-center justify-between">
                        <span className="font-semibold text-foreground">
                          {tr("Manager Note (Career)", "Nota do Treinador (Carreira)")}
                        </span>
                        <Button
                          type="button"
                          size="xs"
                          disabled={savingNote || noteDraft === (profile.note ?? "")}
                          onClick={handleSaveNote}
                          className="gap-1"
                        >
                          {savingNote ? (
                            <Loader2 className="size-3 animate-spin" />
                          ) : (
                            <Save className="size-3" />
                          )}
                          {tr("Save", "Guardar")}
                        </Button>
                      </div>
                      <Textarea
                        value={noteDraft}
                        onChange={(e) => setNoteDraft(e.target.value)}
                        rows={3}
                        placeholder={tr(
                          "Write scouting thoughts, role plans, or contract targets...",
                          "Escreve notas de scouting, planos táticos ou objetivos contratuais..."
                        )}
                        className="bg-[var(--bg-canvas)] text-xs"
                      />
                    </div>
                  </TabsContent>

                  {/* TAB 3: HISTORY & PROGRESSION */}
                  <TabsContent value="history" className="mt-3 space-y-3">
                    {historyLoading ? (
                      <div className="space-y-3">
                        <Skeleton className="h-44 w-full rounded-lg" />
                        <Skeleton className="h-32 w-full rounded-lg" />
                      </div>
                    ) : (
                      <>
                        {/* Progression Chart */}
                        <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3">
                          <div className="mb-2 text-xs font-semibold text-foreground">
                            {tr("CA / PA Progression Across Snapshots", "Evolução CA / PA entre Snapshots")}
                          </div>
                          {progressionData.length === 0 ? (
                            <div className="py-6 text-center text-xs text-muted-foreground">
                              {tr(
                                "Import more snapshots in this career to track progression.",
                                "Importa mais snapshots nesta carreira para acompanhar a evolução."
                              )}
                            </div>
                          ) : (
                            <ChartContainer
                              config={progressionConfig}
                              className="h-[180px] w-full aspect-auto"
                            >
                              <LineChart
                                data={progressionData}
                                margin={{ top: 8, right: 12, left: -12, bottom: 0 }}
                              >
                                <CartesianGrid
                                  strokeDasharray="3 3"
                                  stroke="rgba(148,163,184,0.16)"
                                />
                                <XAxis
                                  dataKey="date"
                                  tick={{ fontSize: 10, fill: "var(--muted-foreground)" }}
                                  tickLine={false}
                                  axisLine={false}
                                />
                                <YAxis
                                  domain={["dataMin - 5", "dataMax + 5"]}
                                  tick={{ fontSize: 10, fill: "var(--muted-foreground)" }}
                                  tickLine={false}
                                  axisLine={false}
                                />
                                <ChartTooltip content={<ChartTooltipContent />} />
                                <Line
                                  type="monotone"
                                  dataKey="ca"
                                  stroke="var(--color-ca)"
                                  strokeWidth={2}
                                  dot={{ r: 3 }}
                                />
                                {!preferences.fogOfWar && (
                                  <Line
                                    type="monotone"
                                    dataKey="pa"
                                    stroke="var(--color-pa)"
                                    strokeWidth={2}
                                    strokeDasharray="4 4"
                                    dot={{ r: 2.5 }}
                                  />
                                )}
                              </LineChart>
                            </ChartContainer>
                          )}
                        </div>

                        {/* Season History Table */}
                        <div className="rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3">
                          <div className="mb-2 text-xs font-semibold text-foreground">
                            {tr("Career Season History", "Histórico de Épocas")}
                          </div>
                          {!history || history.rows.length === 0 ? (
                            <div className="py-5 text-center text-xs text-muted-foreground">
                              {tr("No season history recorded.", "Sem histórico de épocas registado.")}
                            </div>
                          ) : (
                            <Table className="text-xs">
                              <TableHeader>
                                <TableRow className="border-border/70">
                                  <TableHead className="h-8 text-[11px]">{tr("Season", "Época")}</TableHead>
                                  <TableHead className="h-8 text-[11px]">{tr("Club", "Clube")}</TableHead>
                                  <TableHead className="h-8 text-right text-[11px]">{tr("Apps", "Jogos")}</TableHead>
                                  <TableHead className="h-8 text-right text-[11px]">{tr("Gls", "Golos")}</TableHead>
                                  <TableHead className="h-8 text-right text-[11px]">{tr("Ast", "Ast")}</TableHead>
                                  <TableHead className="h-8 text-right text-[11px]">{tr("Avg", "Média")}</TableHead>
                                </TableRow>
                              </TableHeader>
                              <TableBody>
                                {history.rows.map((row, idx) => (
                                  <TableRow key={`${row.season}-${row.clubName}-${idx}`} className="border-border/60">
                                    <TableCell className="py-1.5 font-medium tabular-nums">
                                      {row.season}
                                    </TableCell>
                                    <TableCell className="max-w-[140px] truncate py-1.5">
                                      {row.clubName}
                                    </TableCell>
                                    <TableCell className="py-1.5 text-right tabular-nums">
                                      {row.appearances ?? "—"}
                                      {row.subAppearances ? ` (${row.subAppearances})` : ""}
                                    </TableCell>
                                    <TableCell className="py-1.5 text-right tabular-nums">
                                      {row.goals ?? "—"}
                                    </TableCell>
                                    <TableCell className="py-1.5 text-right tabular-nums">
                                      {row.assists ?? "—"}
                                    </TableCell>
                                    <TableCell
                                      className={cn(
                                        "py-1.5 text-right tabular-nums",
                                        ratingColorClass(row.avgRating)
                                      )}
                                    >
                                      {row.avgRating != null ? row.avgRating.toFixed(2) : "—"}
                                    </TableCell>
                                  </TableRow>
                                ))}
                              </TableBody>
                            </Table>
                          )}
                        </div>
                      </>
                    )}
                  </TabsContent>

                  {/* TAB 4: SAFE SAVE EDIT */}
                  <TabsContent value="edit" className="mt-3">
                    <form
                      onSubmit={handleApplyEdit}
                      className="space-y-3 rounded-lg border border-border/80 bg-[var(--bg-surface)] p-3.5 text-xs"
                    >
                      <div className="flex items-start gap-2 rounded-md border border-amber-500/35 bg-amber-500/10 p-2.5 text-amber-200">
                        <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-400" />
                        <div>
                          <div className="font-semibold">
                            {tr("Safe Fixed-Width Save Editor", "Editor Seguro de Gravação")}
                          </div>
                          <p className="mt-0.5 text-[11px] text-amber-200/80">
                            {tr(
                              "Creates an automatic backup before patching the active save. Leave fields blank to keep existing values.",
                              "Cria um backup automático antes de aplicar alterações à gravação ativa. Deixa em branco para manter o valor atual."
                            )}
                          </p>
                        </div>
                      </div>

                      <div className="grid grid-cols-2 gap-3">
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">CA (1–200)</span>
                          <Input
                            type="number"
                            min={1}
                            max={200}
                            value={editCa}
                            onChange={(e) => setEditCa(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">PA (1–200)</span>
                          <Input
                            type="number"
                            min={1}
                            max={200}
                            value={editPa}
                            onChange={(e) => setEditPa(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">
                            {tr("Wage (raw)", "Salário (bruto)")}
                          </span>
                          <Input
                            type="number"
                            min={0}
                            value={editWage}
                            onChange={(e) => setEditWage(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">
                            {tr("Contract End (YYYY-MM-DD)", "Fim de Contrato (AAAA-MM-DD)")}
                          </span>
                          <Input
                            type="text"
                            placeholder="2030-06-30"
                            value={editContractEnd}
                            onChange={(e) => setEditContractEnd(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">
                            {tr("Condition %", "Condição %")}
                          </span>
                          <Input
                            type="number"
                            min={0}
                            max={100}
                            placeholder={tr("Unchanged", "Manter")}
                            value={editCondition}
                            onChange={(e) => setEditCondition(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">
                            {tr("Sharpness %", "Ritmo %")}
                          </span>
                          <Input
                            type="number"
                            min={0}
                            max={100}
                            placeholder={tr("Unchanged", "Manter")}
                            value={editSharpness}
                            onChange={(e) => setEditSharpness(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[11px] text-muted-foreground">
                            {tr("Morale (0–100)", "Moral (0–100)")}
                          </span>
                          <Input
                            type="number"
                            min={0}
                            max={100}
                            placeholder={tr("Unchanged", "Manter")}
                            value={editMorale}
                            onChange={(e) => setEditMorale(e.target.value)}
                            className="h-8 bg-[var(--bg-canvas)] tabular-nums"
                          />
                        </label>
                        <div className="flex items-center justify-between rounded-md border border-border/70 bg-[var(--bg-canvas)] px-2.5 py-1.5">
                          <span className="text-[11px] text-foreground">
                            {tr("Heal Injury", "Curar Lesão")}
                          </span>
                          <Switch
                            checked={editHealInjury}
                            onCheckedChange={(checked) => setEditHealInjury(Boolean(checked))}
                          />
                        </div>
                      </div>

                      <Separator />

                      <div className="flex items-center justify-end gap-2">
                        <Button
                          type="submit"
                          size="sm"
                          disabled={applyingEdit || !activeSavePath}
                          className="gap-1.5"
                        >
                          {applyingEdit ? (
                            <Loader2 className="size-3.5 animate-spin" />
                          ) : (
                            <Save className="size-3.5" />
                          )}
                          {tr("Apply Save Edit", "Aplicar Edição na Gravação")}
                        </Button>
                      </div>
                    </form>
                  </TabsContent>

                  {/* TAB 5: ALL FIELDS INSPECTOR */}
                  <TabsContent value="fields" className="mt-3 space-y-2.5">
                    <div className="relative">
                      <Search className="pointer-events-none absolute top-2 left-2.5 size-3.5 text-muted-foreground" />
                      <Input
                        value={fieldSearch}
                        onChange={(e) => setFieldSearch(e.target.value)}
                        placeholder={tr("Filter raw fields...", "Filtrar campos...")}
                        className="h-8 bg-[var(--bg-surface)] pl-8 text-xs"
                      />
                    </div>
                    <div className="divide-y divide-border/60 rounded-lg border border-border/80 bg-[var(--bg-surface)] text-xs">
                      {filteredFields.length === 0 ? (
                        <div className="p-4 text-center text-muted-foreground">
                          {tr("No matching fields.", "Nenhum campo encontrado.")}
                        </div>
                      ) : (
                        filteredFields.map(([k, v]) => {
                          const formatted =
                            v == null
                              ? "null"
                              : typeof v === "object"
                                ? JSON.stringify(v)
                                : String(v);
                          return (
                            <div
                              key={k}
                              className="flex items-center justify-between gap-3 px-3 py-1.5 hover:bg-muted/40"
                            >
                              <span className="font-mono text-[11px] text-muted-foreground">
                                {k}
                              </span>
                              <div className="flex min-w-0 items-center gap-1.5">
                                <span className="truncate font-mono text-[11px] tabular-nums text-foreground">
                                  {formatted}
                                </span>
                                <button
                                  type="button"
                                  onClick={() => {
                                    void navigator.clipboard?.writeText(formatted);
                                    setCopiedKey(k);
                                    window.setTimeout(() => setCopiedKey(null), 1200);
                                  }}
                                  className="rounded p-0.5 text-muted-foreground hover:text-foreground"
                                  title={tr("Copy value", "Copiar valor")}
                                >
                                  {copiedKey === k ? (
                                    <Check className="size-3 text-emerald-400" />
                                  ) : (
                                    <Copy className="size-3" />
                                  )}
                                </button>
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </TabsContent>
                </Tabs>
              </>
            )}
          </div>
        </ScrollArea>
      </SheetContent>
    </Sheet>
  );
}
