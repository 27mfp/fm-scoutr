import * as React from "react";
import { Loader2, RefreshCw, Trophy, Users } from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { clubBadgeUrl, ipc, type CompetitionsOverviewDto } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage } from "@/stores/appStore";

export function CompetitionsPanel({ snapshotId }: { snapshotId: number }) {
  const lang = useLanguage();
  const isPt = lang === "pt";
  const tr = (en: string, pt: string) => (isPt ? pt : en);

  const openClubSquad = useAppStore((s) => s.openClubSquad);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openManageProposal = useAppStore((s) => s.openManageProposal);

  const [data, setData] = React.useState<CompetitionsOverviewDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [selectedLeagueIdx, setSelectedLeagueIdx] = React.useState(0);
  const [leaderTab, setLeaderTab] = React.useState<"scorers" | "assists" | "rated">("scorers");

  const load = React.useCallback(async () => {
    setLoading(true);
    try {
      const res = await ipc.competitionsRead(snapshotId);
      setData(res);
      setSelectedLeagueIdx(0);
    } catch (err) {
      toast.error(`${tr("Failed to load competitions", "Erro ao carregar competições")}: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, [snapshotId]);

  React.useEffect(() => {
    void load();
  }, [load]);

  if (loading && !data) {
    return (
      <div className="flex h-64 items-center justify-center gap-2 text-xs text-muted-foreground">
        <Loader2 className="size-4 animate-spin" />
        {tr("Loading league tables & stat leaders...", "A carregar classificações e líderes estatísticos...")}
      </div>
    );
  }

  const tables = data?.tables ?? [];
  const activeTable = tables[selectedLeagueIdx] ?? tables[0] ?? null;
  const leaders =
    leaderTab === "scorers"
      ? data?.topScorers ?? []
      : leaderTab === "assists"
        ? data?.topAssists ?? []
        : data?.topRated ?? [];

  return (
    <div className="grid min-h-0 flex-1 grid-cols-1 gap-4 xl:grid-cols-12">
      {/* League Standings */}
      <Card className="flex min-h-0 flex-col border-border/80 bg-[var(--bg-surface)] xl:col-span-7">
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2 pb-3">
          <CardTitle className="flex items-center gap-2 text-sm">
            <Trophy className="size-4 text-amber-500 dark:text-amber-400" />
            {tr("League Standings", "Classificações de Liga")} ({tables.length})
          </CardTitle>
          <div className="flex flex-wrap items-center gap-2">
            {tables.length > 0 && (
              <Select
                value={String(selectedLeagueIdx)}
                onValueChange={(v) => setSelectedLeagueIdx(Number(v))}
              >
                <SelectTrigger className="h-8 w-56 text-xs">
                  <SelectValue>
                    {activeTable?.competitionName ?? tr("Competition", "Competição")}
                  </SelectValue>
                </SelectTrigger>
                <SelectContent className="max-h-72">
                  {tables.map((tbl, idx) => (
                    <SelectItem key={`${tbl.competitionId}-${idx}`} value={String(idx)} className="text-xs">
                      {tbl.containsManaged ? "★ " : ""}
                      {tbl.competitionName} ({tbl.clubCount})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Button
              size="sm"
              variant="outline"
              className="h-8 gap-1.5 text-xs"
              onClick={() => openManageProposal("game_standings_read", {})}
            >
              {tr("Live Standings", "Tabela Live")}
            </Button>
            <Button size="sm" variant="ghost" className="h-8 px-2" onClick={() => void load()}>
              <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            </Button>
          </div>
        </CardHeader>

        <CardContent className="min-h-0 flex-1 overflow-auto p-0">
          {!activeTable ? (
            <div className="flex h-48 items-center justify-center text-xs text-muted-foreground">
              {tr("No decoded league tables in this snapshot.", "Sem tabelas classificativas descodificadas neste snapshot.")}
            </div>
          ) : (
            <table className="w-full text-xs">
              <thead className="sticky top-0 border-b border-border/60 bg-muted/40 text-[10px] uppercase tracking-wider text-muted-foreground">
                <tr>
                  <th className="px-3 py-2 text-left">#</th>
                  <th className="px-2 py-2 text-left">{tr("Club", "Clube")}</th>
                  <th className="px-2 py-2 text-right">{tr("P", "J")}</th>
                  <th className="px-2 py-2 text-right">{tr("W", "V")}</th>
                  <th className="px-2 py-2 text-right">{tr("D", "E")}</th>
                  <th className="px-2 py-2 text-right">{tr("L", "D")}</th>
                  <th className="px-2 py-2 text-right">{tr("GD", "DG")}</th>
                  <th className="px-3 py-2 text-right">{tr("Pts", "Pts")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/40">
                {activeTable.rows.map((r) => {
                  const crest = clubBadgeUrl(r.clubUniqueId);
                  return (
                    <tr
                      key={`${r.position}-${r.clubName}`}
                      tabIndex={r.clubUid != null ? 0 : undefined}
                      onClick={() => r.clubUid != null && openClubSquad(r.clubUid)}
                      onKeyDown={(e) => {
                        if ((e.key === "Enter" || e.key === " ") && r.clubUid != null) {
                          e.preventDefault();
                          openClubSquad(r.clubUid);
                        }
                      }}
                      className={cn(
                        "transition-colors",
                        r.clubUid != null && "cursor-pointer hover:bg-muted/40",
                        r.isManaged && "bg-emerald-500/10 font-semibold"
                      )}
                    >
                      <td className="px-3 py-1.5 tabular-nums text-muted-foreground">{r.position}</td>
                      <td className="px-2 py-1.5">
                        <div className="flex items-center gap-2">
                          {crest && (
                            <img src={crest} alt="" className="size-4 shrink-0 object-contain" loading="lazy" />
                          )}
                          <span className="truncate text-foreground">{r.clubName}</span>
                          {r.isManaged && (
                            <Badge variant="outline" className="h-4 border-emerald-500/40 px-1 text-[9px] text-emerald-700 dark:text-emerald-300">
                              {tr("You", "Tu")}
                            </Badge>
                          )}
                        </div>
                      </td>
                      <td className="px-2 py-1.5 text-right tabular-nums">{r.played}</td>
                      <td className="px-2 py-1.5 text-right tabular-nums">{r.won}</td>
                      <td className="px-2 py-1.5 text-right tabular-nums">{r.drawn}</td>
                      <td className="px-2 py-1.5 text-right tabular-nums">{r.lost}</td>
                      <td className="px-2 py-1.5 text-right tabular-nums">
                        {r.goalDifference > 0 ? `+${r.goalDifference}` : r.goalDifference}
                      </td>
                      <td className="px-3 py-1.5 text-right font-semibold tabular-nums text-foreground">
                        {r.points}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </CardContent>
      </Card>

      {/* Stat Leaders */}
      <Card className="flex min-h-0 flex-col border-border/80 bg-[var(--bg-surface)] xl:col-span-5">
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-2 pb-3">
          <CardTitle className="flex items-center gap-2 text-sm">
            <Users className="size-4 text-emerald-500 dark:text-emerald-400" />
            {tr("Season Stat Leaders", "Líderes Estatísticos da Época")}
          </CardTitle>
          <div className="flex items-center gap-1 rounded-lg border border-border/60 bg-background/60 p-0.5 text-[11px]">
            {(
              [
                ["scorers", tr("Goals", "Golos")],
                ["assists", tr("Assists", "Assist.")],
                ["rated", tr("Avg Rating", "Classif.")],
              ] as const
            ).map(([k, lbl]) => (
              <button
                key={k}
                type="button"
                onClick={() => setLeaderTab(k)}
                className={cn(
                  "rounded px-2 py-0.5 font-medium",
                  leaderTab === k
                    ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                    : "text-muted-foreground hover:text-foreground"
                )}
              >
                {lbl}
              </button>
            ))}
          </div>
        </CardHeader>
        <CardContent className="min-h-0 flex-1 overflow-auto p-0">
          {leaders.length === 0 ? (
            <div className="flex h-48 items-center justify-center text-xs text-muted-foreground">
              {tr("No player season stats recorded yet (early preseason).", "Sem estatísticas de época registadas ainda (pré-época).")}
            </div>
          ) : (
            <div className="divide-y divide-border/40 text-xs">
              {leaders.map((p, idx) => (
                <div
                  key={`${p.playerUid}-${idx}`}
                  role="button"
                  tabIndex={0}
                  onClick={() => openPlayerDrawer(p.playerUid)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      openPlayerDrawer(p.playerUid);
                    }
                  }}
                  className="flex cursor-pointer items-center justify-between gap-2 px-4 py-2 transition-colors hover:bg-muted/40"
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className="w-5 text-right font-mono text-[11px] text-muted-foreground">
                      {idx + 1}
                    </span>
                    <div className="min-w-0">
                      <div className="truncate font-medium text-foreground">{p.name}</div>
                      <div className="truncate text-[10px] text-muted-foreground">
                        {p.club} · {p.position} · {p.appearances} {tr("apps", "jogos")}
                      </div>
                    </div>
                  </div>
                  <div className="shrink-0 text-right tabular-nums">
                    {leaderTab === "scorers" && (
                      <span className="font-semibold text-emerald-700 dark:text-emerald-300">
                        {p.goals} {tr("G", "G")}
                      </span>
                    )}
                    {leaderTab === "assists" && (
                      <span className="font-semibold text-sky-700 dark:text-sky-300">
                        {p.assists} {tr("A", "A")}
                      </span>
                    )}
                    {leaderTab === "rated" && (
                      <span className="font-semibold text-amber-700 dark:text-amber-300">
                        {p.avgRating != null ? p.avgRating.toFixed(2) : "—"}
                      </span>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
