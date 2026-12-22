import * as React from "react";
import { Bot, Loader2, Play, Users } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  playerPortraitUrl,
  type BestXiSlotDto,
  type SquadBestXiDto,
  type SquadPlayerDto,
} from "@/lib/ipc";
import { abilityColorClass, initialsFor } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useLanguage } from "@/stores/appStore";

export const SUPPORTED_FORMATIONS = [
  "4-3-3 DM",
  "4-2-3-1",
  "4-4-2",
  "3-5-2",
  "3-4-2-1",
  "4-1-4-1",
] as const;

interface FormationTemplateSlot {
  slot: string;
  role: string;
  x: number; // 0..100 (left to right)
  y: number; // 0..100 (top attacking to bottom GK)
  matchTokens: string[];
}

const FORMATION_TEMPLATES: Record<string, FormationTemplateSlot[]> = {
  "4-3-3 DM": [
    { slot: "GK", role: "SK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DL", role: "WB", x: 16, y: 73, matchTokens: ["DL", "D (L)", "WB (L)", "RL"] },
    { slot: "DCL", role: "BPD", x: 38, y: 75, matchTokens: ["DC", "D (C)"] },
    { slot: "DCR", role: "CD", x: 62, y: 75, matchTokens: ["DC", "D (C)"] },
    { slot: "DR", role: "IWB", x: 84, y: 73, matchTokens: ["DR", "D (R)", "WB (R)", "RL"] },
    { slot: "DM", role: "DLP", x: 50, y: 58, matchTokens: ["DM"] },
    { slot: "MCL", role: "MEZ", x: 32, y: 45, matchTokens: ["MC", "M (C)", "AM (C)"] },
    { slot: "MCR", role: "BBM", x: 68, y: 45, matchTokens: ["MC", "M (C)", "DM"] },
    { slot: "AML", role: "IF", x: 18, y: 26, matchTokens: ["AML", "AM (L)", "AM (RL)", "M (L)"] },
    { slot: "AMR", role: "IW", x: 82, y: 26, matchTokens: ["AMR", "AM (R)", "AM (RL)", "M (R)"] },
    { slot: "ST", role: "AF", x: 50, y: 15, matchTokens: ["ST"] },
  ],
  "4-2-3-1": [
    { slot: "GK", role: "SK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DL", role: "WB", x: 16, y: 74, matchTokens: ["DL", "D (L)", "WB (L)"] },
    { slot: "DCL", role: "BPD", x: 38, y: 76, matchTokens: ["DC", "D (C)"] },
    { slot: "DCR", role: "CD", x: 62, y: 76, matchTokens: ["DC", "D (C)"] },
    { slot: "DR", role: "FB", x: 84, y: 74, matchTokens: ["DR", "D (R)", "WB (R)"] },
    { slot: "DML", role: "DLP", x: 37, y: 56, matchTokens: ["DM", "M (C)"] },
    { slot: "DMR", role: "SV", x: 63, y: 56, matchTokens: ["DM", "M (C)"] },
    { slot: "AML", role: "IF", x: 18, y: 34, matchTokens: ["AML", "AM (L)", "AM (RL)"] },
    { slot: "AMC", role: "AP", x: 50, y: 34, matchTokens: ["AMC", "AM (C)", "M (C)"] },
    { slot: "AMR", role: "IW", x: 82, y: 34, matchTokens: ["AMR", "AM (R)", "AM (RL)"] },
    { slot: "ST", role: "AF", x: 50, y: 15, matchTokens: ["ST"] },
  ],
  "4-4-2": [
    { slot: "GK", role: "GK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DL", role: "FB", x: 16, y: 73, matchTokens: ["DL", "D (L)", "WB (L)"] },
    { slot: "DCL", role: "BPD", x: 38, y: 75, matchTokens: ["DC", "D (C)"] },
    { slot: "DCR", role: "CD", x: 62, y: 75, matchTokens: ["DC", "D (C)"] },
    { slot: "DR", role: "FB", x: 84, y: 73, matchTokens: ["DR", "D (R)", "WB (R)"] },
    { slot: "ML", role: "IW", x: 16, y: 47, matchTokens: ["M (L)", "AM (L)", "AM (RL)"] },
    { slot: "MCL", role: "DLP", x: 39, y: 50, matchTokens: ["M (C)", "DM"] },
    { slot: "MCR", role: "BBM", x: 61, y: 50, matchTokens: ["M (C)", "DM"] },
    { slot: "MR", role: "W", x: 84, y: 47, matchTokens: ["M (R)", "AM (R)", "AM (RL)"] },
    { slot: "STL", role: "AF", x: 38, y: 18, matchTokens: ["ST"] },
    { slot: "STR", role: "DLF", x: 62, y: 18, matchTokens: ["ST", "AM (C)"] },
  ],
  "3-5-2": [
    { slot: "GK", role: "SK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DCL", role: "WCB", x: 26, y: 74, matchTokens: ["DC", "D (C)", "D (L)"] },
    { slot: "DC", role: "BPD", x: 50, y: 76, matchTokens: ["DC", "D (C)"] },
    { slot: "DCR", role: "WCB", x: 74, y: 74, matchTokens: ["DC", "D (C)", "D (R)"] },
    { slot: "WBL", role: "CWB", x: 14, y: 51, matchTokens: ["WB (L)", "D (L)", "M (L)"] },
    { slot: "DM", role: "DLP", x: 50, y: 57, matchTokens: ["DM", "M (C)"] },
    { slot: "WBR", role: "CWB", x: 86, y: 51, matchTokens: ["WB (R)", "D (R)", "M (R)"] },
    { slot: "MCL", role: "MEZ", x: 35, y: 41, matchTokens: ["M (C)", "AM (C)"] },
    { slot: "MCR", role: "CAR", x: 65, y: 41, matchTokens: ["M (C)", "AM (C)"] },
    { slot: "STL", role: "AF", x: 38, y: 17, matchTokens: ["ST"] },
    { slot: "STR", role: "PF", x: 62, y: 17, matchTokens: ["ST", "AM (C)"] },
  ],
  "3-4-2-1": [
    { slot: "GK", role: "SK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DCL", role: "WCB", x: 26, y: 74, matchTokens: ["DC", "D (C)"] },
    { slot: "DC", role: "LIB", x: 50, y: 76, matchTokens: ["DC", "D (C)"] },
    { slot: "DCR", role: "WCB", x: 74, y: 74, matchTokens: ["DC", "D (C)"] },
    { slot: "WBL", role: "WB", x: 14, y: 52, matchTokens: ["WB (L)", "D (L)", "M (L)"] },
    { slot: "DML", role: "DLP", x: 38, y: 54, matchTokens: ["DM", "M (C)"] },
    { slot: "DMR", role: "BBM", x: 62, y: 54, matchTokens: ["DM", "M (C)"] },
    { slot: "WBR", role: "WB", x: 86, y: 52, matchTokens: ["WB (R)", "D (R)", "M (R)"] },
    { slot: "AMCL", role: "AM", x: 34, y: 31, matchTokens: ["AM (C)", "AM (L)", "AM (RL)"] },
    { slot: "AMCR", role: "SS", x: 66, y: 31, matchTokens: ["AM (C)", "AM (R)", "AM (RL)"] },
    { slot: "ST", role: "AF", x: 50, y: 15, matchTokens: ["ST"] },
  ],
  "4-1-4-1": [
    { slot: "GK", role: "SK", x: 50, y: 89, matchTokens: ["GK"] },
    { slot: "DL", role: "FB", x: 16, y: 74, matchTokens: ["D (L)", "WB (L)"] },
    { slot: "DCL", role: "BPD", x: 38, y: 76, matchTokens: ["D (C)"] },
    { slot: "DCR", role: "CD", x: 62, y: 76, matchTokens: ["D (C)"] },
    { slot: "DR", role: "FB", x: 84, y: 74, matchTokens: ["D (R)", "WB (R)"] },
    { slot: "DM", role: "A", x: 50, y: 60, matchTokens: ["DM"] },
    { slot: "ML", role: "IW", x: 16, y: 40, matchTokens: ["M (L)", "AM (L)", "AM (RL)"] },
    { slot: "MCL", role: "MEZ", x: 37, y: 42, matchTokens: ["M (C)", "AM (C)"] },
    { slot: "MCR", role: "CM", x: 63, y: 42, matchTokens: ["M (C)", "DM"] },
    { slot: "MR", role: "W", x: 84, y: 40, matchTokens: ["M (R)", "AM (R)", "AM (RL)"] },
    { slot: "ST", role: "PF", x: 50, y: 16, matchTokens: ["ST"] },
  ],
};

function normalizeCoord(val: number): number {
  const pct = val <= 1.05 ? val * 100 : val;
  return Math.min(91, Math.max(9, pct));
}

function buildFallbackBestXi(
  formation: string,
  players: SquadPlayerDto[]
): { starters: BestXiSlotDto[]; bench: SquadPlayerDto[]; averageScore: number } {
  const template = FORMATION_TEMPLATES[formation] ?? FORMATION_TEMPLATES["4-3-3 DM"];
  const available = [...players].sort((a, b) => (b.ca ?? 0) - (a.ca ?? 0));
  const used = new Set<number>();

  const starters: BestXiSlotDto[] = template.map((slotDef) => {
    const posMatch = available.find((p) => {
      if (used.has(p.uid)) return false;
      const haystack = `${p.position} ${p.positions.join(" ")}`.toUpperCase();
      return slotDef.matchTokens.some((tok) => haystack.includes(tok.toUpperCase()));
    });
    const fallback = posMatch ?? available.find((p) => !used.has(p.uid)) ?? null;
    if (fallback) used.add(fallback.uid);
    const suitability = fallback
      ? Math.round(
          fallback.bestRoleScore ??
            (posMatch ? Math.min(95, Math.max(62, ((fallback.ca ?? 120) / 200) * 100)) : 58)
        )
      : 0;
    return {
      slot: slotDef.slot,
      role: fallback?.bestRole ? fallback.bestRole.split(" ")[0] : slotDef.role,
      x: slotDef.x,
      y: slotDef.y,
      player: fallback,
      suitability,
    };
  });

  const bench = available.filter((p) => !used.has(p.uid)).slice(0, 12);
  const scored = starters.filter((s) => s.player != null);
  const avg =
    scored.length > 0
      ? scored.reduce((sum, s) => sum + s.suitability, 0) / scored.length
      : 0;

  return { starters, bench, averageScore: avg };
}

function suitabilityPillClass(score: number): string {
  if (score >= 82) return "border-emerald-400/50 bg-emerald-500/20 text-emerald-200";
  if (score >= 72) return "border-sky-400/50 bg-sky-500/20 text-sky-200";
  if (score >= 60) return "border-amber-400/50 bg-amber-500/20 text-amber-200";
  return "border-rose-400/50 bg-rose-500/20 text-rose-200";
}

function conditionDotClass(player: SquadPlayerDto): string {
  if (player.injury) return "bg-rose-500 ring-rose-500/40";
  if ((player.condition ?? 100) < 80) return "bg-amber-400 ring-amber-400/40";
  return "bg-emerald-400 ring-emerald-400/40";
}

function shortLastName(fullName: string): string {
  const parts = fullName.trim().split(/\s+/);
  if (parts.length <= 1) return fullName;
  const last = parts[parts.length - 1];
  return last.length >= 3 ? last : fullName;
}

function PitchAvatar({ uniqueId, name }: { uniqueId: number | null; name: string }) {
  const [failed, setFailed] = React.useState(false);
  React.useEffect(() => { setFailed(false); }, [uniqueId]);
  const src = playerPortraitUrl(uniqueId);

  if (src && !failed) {
    return (
      <img
        src={src}
        alt={name}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className="size-8 rounded-full border border-emerald-300/35 bg-[#091811] object-cover"
      />
    );
  }
  return (
    <div className="flex size-8 items-center justify-center rounded-full border border-emerald-300/35 bg-[#0c261b] text-[10px] font-bold text-emerald-300">
      {initialsFor(name)}
    </div>
  );
}

export interface TacticalPitch2DProps {
  formation: string;
  onFormationChange: (formation: string) => void;
  bestXi: SquadBestXiDto | null;
  squadPlayers: SquadPlayerDto[];
  loading: boolean;
  onPlayerClick: (uid: number) => void;
  onAskOpenCode: () => void;
  onApplyLive: () => void;
}

export function TacticalPitch2D({
  formation,
  onFormationChange,
  bestXi,
  squadPlayers,
  loading,
  onPlayerClick,
  onAskOpenCode,
  onApplyLive,
}: TacticalPitch2DProps) {
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const resolved = React.useMemo(() => {
    if (bestXi && bestXi.starters.length > 0) {
      return {
        starters: bestXi.starters.map((s) => ({
          ...s,
          x: normalizeCoord(s.x),
          y: normalizeCoord(s.y),
        })),
        bench: bestXi.bench,
        averageScore: bestXi.averageScore,
      };
    }
    return buildFallbackBestXi(formation, squadPlayers);
  }, [bestXi, formation, squadPlayers]);

  return (
    <div className="space-y-4">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-border/80 bg-[var(--bg-surface)] px-3.5 py-2.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="flex items-center gap-2">
            <span className="text-xs font-medium text-muted-foreground">
              {tr("Formation", "Formação")}
            </span>
            <Select
              value={formation}
              onValueChange={(val) => {
                if (val) onFormationChange(val);
              }}
            >
              <SelectTrigger size="sm" className="w-36 bg-[var(--bg-canvas)] text-xs font-medium">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {SUPPORTED_FORMATIONS.map((f) => (
                  <SelectItem key={f} value={f} className="text-xs">
                    {f}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <Badge
            variant="outline"
            className="border-emerald-500/35 bg-emerald-500/10 text-xs font-semibold tabular-nums text-emerald-700 dark:text-emerald-300"
          >
            {tr("XI Fit", "Adequação XI")}: {resolved.averageScore.toFixed(1)}%
          </Badge>

          {loading && <Loader2 className="size-3.5 animate-spin text-muted-foreground" />}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={onAskOpenCode}
            className="h-7 gap-1.5 border-emerald-500/35 bg-emerald-500/10 text-xs text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300"
          >
            <Bot className="size-3.5" />
            {tr("Ask OpenCode for Tactical Advice", "Pedir Conselho Tático ao OpenCode")}
          </Button>
          <Button
            type="button"
            size="sm"
            onClick={onApplyLive}
            className="h-7 gap-1.5 text-xs"
          >
            <Play className="size-3" />
            {tr("Apply in Live Game", "Aplicar no Jogo")}
          </Button>
        </div>
      </div>

      {/* 2D Tactical Pitch Container */}
      <div className="relative mx-auto w-full max-w-4xl overflow-hidden rounded-2xl border border-emerald-500/25 bg-[#081d14] shadow-inner">
        <div className="relative min-h-[530px] w-full sm:min-h-[570px]">
          {/* SVG Pitch Markings & Grass Stripes */}
          <svg
            viewBox="0 0 1000 680"
            preserveAspectRatio="none"
            className="pointer-events-none absolute inset-0 h-full w-full"
            aria-hidden="true"
          >
            {/* Grass Stripes */}
            {Array.from({ length: 10 }).map((_, idx) => (
              <rect
                key={idx}
                x={0}
                y={idx * 68}
                width={1000}
                height={68}
                fill={idx % 2 === 0 ? "#0b271b" : "#081f15"}
              />
            ))}

            {/* Pitch Lines */}
            <g
              fill="none"
              stroke="rgba(167, 243, 208, 0.22)"
              strokeWidth="2.5"
            >
              {/* Outer Touchline */}
              <rect x="28" y="22" width="944" height="636" rx="4" />
              {/* Halfway Line */}
              <line x1="28" y1="340" x2="972" y2="340" />
              {/* Center Circle & Spot */}
              <circle cx="500" cy="340" r="78" />
              <circle cx="500" cy="340" r="4" fill="rgba(167, 243, 208, 0.3)" />

              {/* Top Penalty Area (Attacking) */}
              <rect x="275" y="22" width="450" height="118" />
              <rect x="385" y="22" width="230" height="44" />
              <path d="M 435 140 A 74 74 0 0 0 565 140" />

              {/* Bottom Penalty Area (Defending / GK) */}
              <rect x="275" y="540" width="450" height="118" />
              <rect x="385" y="614" width="230" height="44" />
              <path d="M 435 540 A 74 74 0 0 1 565 540" />

              {/* Corner Arcs */}
              <path d="M 28 40 A 18 18 0 0 0 46 22" />
              <path d="M 954 22 A 18 18 0 0 0 972 40" />
              <path d="M 28 640 A 18 18 0 0 1 46 658" />
              <path d="M 954 658 A 18 18 0 0 1 972 640" />
            </g>
          </svg>

          {/* 11 Positioned Player Cards */}
          {resolved.starters.map((slot) => {
            const p = slot.player;
            return (
              <div
                key={`${slot.slot}-${slot.x}-${slot.y}`}
                style={{
                  left: `${slot.x}%`,
                  top: `${slot.y}%`,
                }}
                className="absolute -translate-x-1/2 -translate-y-1/2"
              >
                {p ? (
                  <Tooltip>
                    <TooltipTrigger
                      render={
                        <button
                          type="button"
                          onClick={() => onPlayerClick(p.uid)}
                          className="group flex w-[112px] flex-col items-center rounded-xl border border-emerald-400/25 bg-[#0c1614]/92 px-2 py-1.5 text-center shadow-md transition-transform hover:z-20 hover:scale-105 hover:border-emerald-400/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 sm:w-[122px]"
                        />
                      }
                    >
                      <div className="relative">
                        <PitchAvatar uniqueId={p.uniqueId} name={p.name} />
                        <span
                          className={cn(
                            "absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full ring-2 ring-[#0c1614]",
                            conditionDotClass(p)
                          )}
                        />
                      </div>
                      <div className="mt-1 w-full truncate text-[11px] font-semibold text-white group-hover:text-emerald-300">
                        {shortLastName(p.name)}
                      </div>
                      <div className="mt-0.5 flex items-center justify-center gap-1">
                        <span className="rounded bg-white/10 px-1 py-0.5 font-mono text-[9px] font-semibold text-emerald-100/90">
                          {slot.role || slot.slot}
                        </span>
                        <span
                          className={cn(
                            "rounded border px-1 py-0.5 text-[9px] font-bold tabular-nums",
                            suitabilityPillClass(slot.suitability)
                          )}
                        >
                          {Math.round(slot.suitability)}%
                        </span>
                      </div>
                    </TooltipTrigger>
                    <TooltipContent side="top" className="text-xs">
                      <div className="font-semibold">{p.name}</div>
                      <div className="mt-0.5 tabular-nums opacity-85">
                        {slot.slot} · CA {p.ca ?? "—"} / PA {p.pa ?? "—"} ·{" "}
                        {tr("Cond", "Cond")} {p.condition ?? "—"}%
                      </div>
                      {p.injury && (
                        <div className="mt-0.5 text-rose-400">{p.injury}</div>
                      )}
                    </TooltipContent>
                  </Tooltip>
                ) : (
                  <div className="flex w-[104px] flex-col items-center rounded-xl border border-dashed border-emerald-400/30 bg-[#0b1713]/75 px-2 py-2 text-center text-[10px] text-emerald-200/60">
                    <span className="font-mono font-semibold">{slot.slot}</span>
                    <span>{tr("Empty", "Vazio")}</span>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Compact Bench Strip */}
      <div className="rounded-xl border border-border/80 bg-[var(--bg-surface)] p-3">
        <div className="mb-2 flex items-center justify-between text-xs">
          <span className="flex items-center gap-1.5 font-semibold text-foreground">
            <Users className="size-3.5 text-emerald-400" />
            {tr("Substitutes & Reserves", "Banco & Suplentes")}
          </span>
          <span className="tabular-nums text-muted-foreground">
            {resolved.bench.length} {tr("players", "jogadores")}
          </span>
        </div>
        {resolved.bench.length === 0 ? (
          <div className="py-2 text-xs text-muted-foreground">
            {tr("No additional bench players in this squad snapshot.", "Sem suplentes adicionais neste snapshot.")}
          </div>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {resolved.bench.map((bp) => (
              <button
                key={bp.uid}
                type="button"
                onClick={() => onPlayerClick(bp.uid)}
                className="inline-flex items-center gap-2 rounded-lg border border-border/70 bg-[var(--bg-elevated)]/70 px-2.5 py-1.5 text-xs transition-colors hover:border-emerald-500/45 hover:bg-[var(--bg-elevated)]"
              >
                <span
                  className={cn("size-2 shrink-0 rounded-full", conditionDotClass(bp))}
                />
                <span className="font-mono text-[10px] text-muted-foreground">
                  {bp.positions[0] ?? bp.position}
                </span>
                <span className="font-medium text-foreground">{bp.name}</span>
                <span
                  className={cn(
                    "rounded bg-[var(--bg-surface)] px-1 py-0.5 text-[10px] font-semibold tabular-nums",
                    abilityColorClass(bp.ca)
                  )}
                >
                  {bp.ca ?? "—"}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
