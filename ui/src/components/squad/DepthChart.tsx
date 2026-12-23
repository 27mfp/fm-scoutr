import * as React from "react";
import { AlertTriangle, CheckCircle2, ShieldAlert } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import type { SquadPlayerDto } from "@/lib/ipc";
import { abilityColorClass } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useLanguage } from "@/stores/appStore";

const POSITION_BUCKETS = [
  "GK",
  "DL",
  "DC",
  "DR",
  "DM",
  "MC",
  "AML",
  "AMC",
  "AMR",
  "ST",
] as const;

type PositionBucket = (typeof POSITION_BUCKETS)[number];

/**
 * Matches FM position strings like "D (RL)", "D/WB (L)", "M/AM (C)", "AM (RLC)", "DM", "ST (C)", "GK".
 */
function matchesBucket(player: SquadPlayerDto, bucket: PositionBucket): boolean {
  const tokens = [player.position, ...(player.positions ?? [])]
    .join(",")
    .split(",")
    .map((s) => s.trim().toUpperCase())
    .filter(Boolean);

  for (const tok of tokens) {
    if (bucket === "GK") {
      if (tok === "GK" || tok.startsWith("GK")) return true;
      continue;
    }
    if (bucket === "DM") {
      if (tok === "DM" || /\bDM\b/.test(tok)) return true;
      continue;
    }
    if (bucket === "ST") {
      if (tok.startsWith("ST") || /\bST\b/.test(tok)) return true;
      continue;
    }

    // Parse line + side (e.g. "D (RL)", "D/WB (L)", "AM (C)", "MC", "DL")
    if (tok === bucket) return true;

    const sideMatch = /\(([RLC]+)\)/.exec(tok);
    const sides = sideMatch ? sideMatch[1] : "";
    const linePart = tok.replace(/\([^)]*\)/g, "").trim();
    const lines = linePart.split(/[/\s]+/).filter(Boolean);

    const hasLine = (target: string) => lines.includes(target);

    switch (bucket) {
      case "DL":
        if ((hasLine("D") || hasLine("WB")) && sides.includes("L")) return true;
        break;
      case "DC":
        if (hasLine("D") && sides.includes("C")) return true;
        break;
      case "DR":
        if ((hasLine("D") || hasLine("WB")) && sides.includes("R")) return true;
        break;
      case "MC":
        if (hasLine("M") && (sides.includes("C") || sides === "")) return true;
        break;
      case "AML":
        if ((hasLine("AM") || hasLine("M")) && sides.includes("L")) return true;
        break;
      case "AMC":
        if (hasLine("AM") && sides.includes("C")) return true;
        break;
      case "AMR":
        if ((hasLine("AM") || hasLine("M")) && sides.includes("R")) return true;
        break;
    }
  }
  return false;
}

export interface DepthChartProps {
  players: SquadPlayerDto[];
  onPlayerClick: (uid: number) => void;
}

interface BucketAnalysis {
  bucket: PositionBucket;
  firstChoice: SquadPlayerDto | null;
  backups: SquadPlayerDto[];
  youth: SquadPlayerDto[];
  seniorCount: number;
  status: "critical" | "thin" | "healthy";
}

export function DepthChart({ players, onPlayerClick }: DepthChartProps) {
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const analysis = React.useMemo<BucketAnalysis[]>(() => {
    return POSITION_BUCKETS.map((bucket) => {
      const matched = players
        .filter((p) => matchesBucket(p, bucket))
        .sort((a, b) => (b.ca ?? 0) - (a.ca ?? 0));

      const seniors = matched.filter((p) => p.squadUnit === "senior" && p.age >= 20);
      const prospects = matched.filter((p) => p.squadUnit !== "senior" || p.age < 20);

      // If no seniors exist, promote best available prospect to 1st choice slot while keeping seniorCount accurate
      const firstChoice = seniors[0] ?? prospects[0] ?? null;
      const backups = firstChoice
        ? seniors.filter((p) => p.uid !== firstChoice.uid)
        : [];
      const youth = firstChoice
        ? prospects.filter((p) => p.uid !== firstChoice.uid)
        : prospects;

      const seniorCount = seniors.length;
      const status: BucketAnalysis["status"] =
        seniorCount === 0 ? "critical" : seniorCount < 2 ? "thin" : "healthy";

      return { bucket, firstChoice, backups, youth, seniorCount, status };
    });
  }, [players]);

  const thinBuckets = analysis.filter((b) => b.status !== "healthy");

  return (
    <div className="space-y-4">
      {/* Depth Health Summary Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/80 bg-[var(--bg-surface)] px-4 py-3 text-xs">
        <div className="flex items-center gap-2">
          {thinBuckets.length === 0 ? (
            <>
              <CheckCircle2 className="size-4 text-emerald-400" />
              <span className="font-medium text-emerald-700 dark:text-emerald-300">
                {tr(
                  "All 10 core positions have at least 2 senior options.",
                  "Todas as 10 posições base têm pelo menos 2 opções seniores."
                )}
              </span>
            </>
          ) : (
            <>
              <AlertTriangle className="size-4 text-amber-400" />
              <span className="font-medium text-foreground">
                {tr(
                  `${thinBuckets.length} position(s) need reinforcement (< 2 senior players):`,
                  `${thinBuckets.length} posição(ões) precisam de reforço (< 2 seniores):`
                )}
              </span>
              <div className="flex flex-wrap gap-1">
                {thinBuckets.map((b) => (
                  <Badge
                    key={b.bucket}
                    variant="outline"
                    className={cn(
                      "h-5 px-1.5 font-mono text-[10px] font-bold",
                      b.status === "critical"
                        ? "border-rose-500/45 bg-rose-500/15 text-rose-700 dark:text-rose-300"
                        : "border-amber-500/45 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                    )}
                  >
                    {b.bucket}
                  </Badge>
                ))}
              </div>
            </>
          )}
        </div>

        <div className="flex items-center gap-3 text-[11px] text-muted-foreground">
          <span className="inline-flex items-center gap-1">
            <span className="size-2 rounded-full bg-emerald-400" />
            {tr("2+ Senior", "2+ Seniores")}
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="size-2 rounded-full bg-amber-400" />
            {tr("1 Senior", "1 Sénior")}
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="size-2 rounded-full bg-rose-500" />
            {tr("0 Senior", "0 Seniores")}
          </span>
        </div>
      </div>

      {/* 10-Position Matrix */}
      <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-5">
        {analysis.map((item) => (
          <div
            key={item.bucket}
            className={cn(
              "flex flex-col rounded-xl border bg-[var(--bg-surface)] p-3",
              item.status === "critical" && "border-rose-500/40",
              item.status === "thin" && "border-amber-500/35",
              item.status === "healthy" && "border-border/80"
            )}
          >
            {/* Position Header */}
            <div className="mb-2.5 flex items-center justify-between gap-2 border-b border-border/60 pb-2">
              <span className="font-mono text-sm font-bold tracking-tight text-foreground">
                {item.bucket}
              </span>
              <Badge
                variant="outline"
                className={cn(
                  "h-5 gap-1 px-1.5 text-[10px] font-semibold tabular-nums",
                  item.status === "critical" &&
                    "border-rose-500/45 bg-rose-500/15 text-rose-700 dark:text-rose-300",
                  item.status === "thin" &&
                    "border-amber-500/45 bg-amber-500/15 text-amber-700 dark:text-amber-300",
                  item.status === "healthy" &&
                    "border-emerald-500/35 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                )}
              >
                {item.status !== "healthy" && <ShieldAlert className="size-2.5" />}
                {item.seniorCount} {tr("sr", "sr")}
              </Badge>
            </div>

            <div className="flex flex-1 flex-col gap-2.5 text-xs">
              {/* 1st Choice */}
              <div>
                <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-emerald-400/90">
                  {tr("1st Choice", "Titular")}
                </div>
                {item.firstChoice ? (
                  <PlayerDepthRow player={item.firstChoice} onClick={onPlayerClick} highlight />
                ) : (
                  <div className="rounded-md border border-dashed border-rose-500/35 bg-rose-500/[0.04] px-2 py-1.5 text-[11px] text-rose-700/90 dark:text-rose-300/80">
                    {tr("No natural cover", "Sem opção natural")}
                  </div>
                )}
              </div>

              {/* Backup */}
              <div>
                <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                  {tr("Backup", "Suplentes")}
                </div>
                {item.backups.length === 0 ? (
                  <div className="text-[11px] text-muted-foreground/60">—</div>
                ) : (
                  <div className="space-y-1">
                    {item.backups.map((p) => (
                      <PlayerDepthRow key={p.uid} player={p} onClick={onPlayerClick} />
                    ))}
                  </div>
                )}
              </div>

              {/* Youth & Prospects */}
              <div>
                <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-sky-400/80">
                  {tr("Youth & Prospects", "Jovens & Promessas")}
                </div>
                {item.youth.length === 0 ? (
                  <div className="text-[11px] text-muted-foreground/60">—</div>
                ) : (
                  <div className="space-y-1">
                    {item.youth.map((p) => (
                      <PlayerDepthRow key={p.uid} player={p} onClick={onPlayerClick} />
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

function PlayerDepthRow({
  player,
  onClick,
  highlight = false,
}: {
  player: SquadPlayerDto;
  onClick: (uid: number) => void;
  highlight?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={() => onClick(player.uid)}
      className={cn(
        "flex w-full items-center justify-between gap-1.5 rounded-md border px-2 py-1 text-left transition-colors hover:border-emerald-500/45",
        highlight
          ? "border-emerald-500/30 bg-emerald-500/[0.06]"
          : "border-border/60 bg-[var(--bg-elevated)]/55"
      )}
    >
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1">
          {player.injury && (
            <span className="size-1.5 shrink-0 rounded-full bg-rose-500" title={player.injury} />
          )}
          <span className="truncate text-[11px] font-medium text-foreground">
            {player.name}
          </span>
        </div>
        <div className="text-[10px] tabular-nums text-muted-foreground">{player.age}y</div>
      </div>
      <div className="flex shrink-0 items-center gap-1 tabular-nums text-[10px] font-semibold">
        <span className={abilityColorClass(player.ca)}>{player.ca ?? "—"}</span>
        {player.pa != null && player.age <= 22 && (
          <span className="text-muted-foreground">/ {player.pa}</span>
        )}
      </div>
    </button>
  );
}
