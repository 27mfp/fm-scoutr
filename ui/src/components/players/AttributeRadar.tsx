import * as React from "react";
import {
  PolarAngleAxis,
  PolarGrid,
  PolarRadiusAxis,
  Radar,
  RadarChart,
} from "recharts";
import {
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from "@/components/ui/chart";
import type { Language } from "@/lib/i18n";
import type { PlayerProfileDto } from "@/lib/ipc";
import { cn } from "@/lib/utils";

export interface RadarAxisPoint {
  key: "attacking" | "technical" | "mental" | "physical" | "defending" | "speed";
  axis: string;
  primary: number;
  secondary?: number;
}

function normalizeAttrKey(raw: string): string {
  return raw.toLowerCase().replace(/[^a-z0-9]/g, "");
}

function buildFlatAttributeMap(
  attrs: PlayerProfileDto["attributes"]
): Map<string, number> {
  const map = new Map<string, number>();
  const groups = [
    attrs.technical,
    attrs.mental,
    attrs.physical,
    attrs.goalkeeping,
    attrs.setPieces,
  ];
  for (const group of groups) {
    if (!group) continue;
    for (const [k, v] of Object.entries(group)) {
      if (typeof v === "number" && Number.isFinite(v)) {
        map.set(normalizeAttrKey(k), v);
      }
    }
  }
  return map;
}

function avgNormalized(map: Map<string, number>, keys: string[], fallbackGroup?: Record<string, number>): number {
  const vals: number[] = [];
  for (const k of keys) {
    const v = map.get(normalizeAttrKey(k));
    if (v != null && v > 0) vals.push(v);
  }
  if (vals.length === 0 && fallbackGroup) {
    for (const v of Object.values(fallbackGroup)) {
      if (typeof v === "number" && Number.isFinite(v) && v > 0) vals.push(v);
    }
  }
  if (vals.length === 0) return 0;
  const mean = vals.reduce((acc, n) => acc + n, 0) / vals.length;
  return Math.min(100, Math.max(0, Math.round((mean / 20) * 100)));
}

export function computeRadarAxes(
  attrs: PlayerProfileDto["attributes"],
  lang: Language = "en"
): Omit<RadarAxisPoint, "secondary">[] {
  const flat = buildFlatAttributeMap(attrs);
  const labels =
    lang === "pt"
      ? {
          attacking: "Ataque",
          technical: "Técnica",
          mental: "Mental",
          physical: "Físico",
          defending: "Defesa",
          speed: "Velocidade",
        }
      : {
          attacking: "Attacking",
          technical: "Technical",
          mental: "Mental",
          physical: "Physical",
          defending: "Defending",
          speed: "Speed",
        };

  return [
    {
      key: "attacking",
      axis: labels.attacking,
      primary: avgNormalized(
        flat,
        ["finishing", "offtheball", "longshots", "flair", "composure", "heading", "kicking", "throwing"],
        attrs.technical
      ),
    },
    {
      key: "technical",
      axis: labels.technical,
      primary: avgNormalized(
        flat,
        ["passing", "firsttouch", "technique", "dribbling", "crossing", "vision", "handling", "passing"],
        attrs.technical
      ),
    },
    {
      key: "mental",
      axis: labels.mental,
      primary: avgNormalized(
        flat,
        [
          "decisions",
          "anticipation",
          "concentration",
          "determination",
          "workrate",
          "teamwork",
          "vision",
          "composure",
        ],
        attrs.mental
      ),
    },
    {
      key: "physical",
      axis: labels.physical,
      primary: avgNormalized(
        flat,
        ["stamina", "strength", "balance", "jumpingreach", "naturalfitness", "agility"],
        attrs.physical
      ),
    },
    {
      key: "defending",
      axis: labels.defending,
      primary: avgNormalized(
        flat,
        [
          "tackling",
          "marking",
          "positioning",
          "anticipation",
          "bravery",
          "concentration",
          "reflexes",
          "oneonones",
          "aerialreach",
        ],
        attrs.goalkeeping
      ),
    },
    {
      key: "speed",
      axis: labels.speed,
      primary: avgNormalized(
        flat,
        ["pace", "acceleration", "agility", "rushingout", "reflexes"],
        attrs.physical
      ),
    },
  ];
}

export interface AttributeRadarProps {
  primaryAttributes: PlayerProfileDto["attributes"];
  primaryLabel?: string;
  secondaryAttributes?: PlayerProfileDto["attributes"] | null;
  secondaryLabel?: string;
  lang?: Language;
  className?: string;
}

export function AttributeRadar({
  primaryAttributes,
  primaryLabel = "Player",
  secondaryAttributes,
  secondaryLabel = "Compare",
  lang = "en",
  className,
}: AttributeRadarProps) {
  const data = React.useMemo<RadarAxisPoint[]>(() => {
    const a = computeRadarAxes(primaryAttributes, lang);
    if (!secondaryAttributes) return a;
    const b = computeRadarAxes(secondaryAttributes, lang);
    return a.map((pt, idx) => ({
      ...pt,
      secondary: b[idx]?.primary ?? 0,
    }));
  }, [primaryAttributes, secondaryAttributes, lang]);

  const chartConfig = React.useMemo<ChartConfig>(() => {
    const cfg: ChartConfig = {
      primary: {
        label: primaryLabel,
        color: "#10b981",
      },
    };
    if (secondaryAttributes) {
      cfg.secondary = {
        label: secondaryLabel,
        color: "#38bdf8",
      };
    }
    return cfg;
  }, [primaryLabel, secondaryAttributes, secondaryLabel]);

  return (
    <ChartContainer
      config={chartConfig}
      className={cn("mx-auto aspect-square max-h-[240px] w-full", className)}
    >
      <RadarChart
        data={data}
        cx="50%"
        cy="50%"
        outerRadius="60%"
        margin={{ top: 8, right: 24, bottom: 8, left: 24 }}
      >
        <PolarGrid stroke="rgba(148, 163, 184, 0.22)" />
        <PolarAngleAxis
          dataKey="axis"
          tick={{
            fill: "var(--muted-foreground)",
            fontSize: 10.5,
            fontWeight: 500,
          }}
        />
        <PolarRadiusAxis
          angle={30}
          domain={[0, 100]}
          tick={false}
          axisLine={false}
        />
        <ChartTooltip
          cursor={false}
          content={<ChartTooltipContent indicator="dot" />}
        />
        <Radar
          name={primaryLabel}
          dataKey="primary"
          stroke="var(--color-primary)"
          fill="var(--color-primary)"
          fillOpacity={0.28}
          strokeWidth={2}
          dot={{ r: 3, fill: "var(--color-primary)", strokeWidth: 0 }}
        />
        {secondaryAttributes && (
          <Radar
            name={secondaryLabel}
            dataKey="secondary"
            stroke="var(--color-secondary)"
            fill="var(--color-secondary)"
            fillOpacity={0.2}
            strokeWidth={2}
            dot={{ r: 3, fill: "var(--color-secondary)", strokeWidth: 0 }}
          />
        )}
      </RadarChart>
    </ChartContainer>
  );
}
