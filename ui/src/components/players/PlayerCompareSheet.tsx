import * as React from "react";
import { ArrowLeftRight, Bot } from "lucide-react";
import { AttributeRadar, computeRadarAxes } from "@/components/players/AttributeRadar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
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
  ipc,
  playerPortraitUrl,
  type PlayerProfileDto,
} from "@/lib/ipc";
import {
  abilityColorClass,
  attrColorClass,
  formatMoney,
  initialsFor,
  wagePeriodSuffix,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

export interface PlayerCompareSheetProps {
  playerAUid: number | null;
  playerBUid: number | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSwap?: () => void;
}

function MiniPortrait({
  uniqueId,
  name,
  ringClass,
}: {
  uniqueId: number | null;
  name: string;
  ringClass: string;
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
          "size-11 shrink-0 rounded-lg border-2 bg-[var(--bg-elevated)] object-cover",
          ringClass
        )}
      />
    );
  }
  return (
    <div
      className={cn(
        "flex size-11 shrink-0 items-center justify-center rounded-lg border-2 bg-[var(--bg-elevated)] text-xs font-semibold",
        ringClass
      )}
    >
      {initialsFor(name)}
    </div>
  );
}

type AttrCategoryKey = "technical" | "mental" | "physical" | "setPieces" | "goalkeeping";

export function PlayerCompareSheet({
  playerAUid,
  playerBUid,
  open,
  onOpenChange,
  onSwap,
}: PlayerCompareSheetProps) {
  const lang = useLanguage();
  const tr = React.useCallback((en: string, pt: string) => (lang === "pt" ? pt : en), [lang]);

  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const activeSave = useActiveSave();

  const [playerA, setPlayerA] = React.useState<PlayerProfileDto | null>(null);
  const [playerB, setPlayerB] = React.useState<PlayerProfileDto | null>(null);
  const [loading, setLoading] = React.useState(false);
  const [diffOnly, setDiffOnly] = React.useState(false);

  React.useEffect(() => {
    if (!open || activeSnapshotId == null || playerAUid == null || playerBUid == null) return;
    let cancelled = false;
    setLoading(true);
    Promise.all([
      ipc.playerProfileGet(activeSnapshotId, playerAUid),
      ipc.playerProfileGet(activeSnapshotId, playerBUid),
    ])
      .then(([a, b]) => {
        if (cancelled) return;
        setPlayerA(a);
        setPlayerB(b);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [open, activeSnapshotId, playerAUid, playerBUid]);

  const radarDelta = React.useMemo(() => {
    if (!playerA || !playerB) return [];
    const axesA = computeRadarAxes(playerA.attributes, lang);
    const axesB = computeRadarAxes(playerB.attributes, lang);
    return axesA.map((pt, i) => ({
      axis: pt.axis,
      a: pt.primary,
      b: axesB[i]?.primary ?? 0,
      delta: pt.primary - (axesB[i]?.primary ?? 0),
    }));
  }, [playerA, playerB, lang]);

  const sections = React.useMemo(() => {
    if (!playerA || !playerB) return [];
    const defs: { key: AttrCategoryKey; label: string }[] = [
      { key: "technical", label: tr("Technical", "Técnicos") },
      { key: "mental", label: tr("Mental", "Mentais") },
      { key: "physical", label: tr("Physical", "Físicos") },
      { key: "setPieces", label: tr("Set Pieces", "Bolas Paradas") },
      { key: "goalkeeping", label: tr("Goalkeeping", "Guarda-Redes") },
    ];
    return defs
      .map((def) => {
        const mapA = playerA.attributes[def.key] ?? {};
        const mapB = playerB.attributes[def.key] ?? {};
        const allKeys = Array.from(new Set([...Object.keys(mapA), ...Object.keys(mapB)]));
        const rows = allKeys
          .map((attr) => {
            const valA = mapA[attr] ?? 0;
            const valB = mapB[attr] ?? 0;
            return { attr, valA, valB, delta: valA - valB };
          })
          .filter((r) => (!diffOnly ? true : r.delta !== 0));
        return { ...def, rows };
      })
      .filter((s) => s.rows.length > 0);
  }, [playerA, playerB, diffOnly, tr]);

  const moneyOpts = React.useMemo(
    () => ({
      currencyCode: preferences.currencyCode,
      scale: preferences.moneyScale,
    }),
    [preferences.currencyCode, preferences.moneyScale]
  );

  const handleAskOpenCodeCompare = async () => {
    if (!playerA || !playerB) return;
    const chat = useChatStore.getState();
    const app = useAppStore.getState();
    chat.setOpen(true);
    chat.attachContext({
      id: `player-${playerA.uid}`,
      kind: "player",
      label: playerA.name,
      removable: true,
    });
    chat.attachContext({
      id: `player-${playerB.uid}`,
      kind: "player",
      label: playerB.name,
      removable: true,
    });
    await chat.ensureSession(activeSave?.careerKey ?? null);
    const prompt =
      lang === "pt"
        ? `Compara ${playerA.name} (${playerA.clubName}, ${playerA.age} anos, CA ${playerA.ca ?? "?"}/PA ${playerA.pa ?? "?"}) com ${playerB.name} (${playerB.clubName}, ${playerB.age} anos, CA ${playerB.ca ?? "?"}/PA ${playerB.pa ?? "?"}). Quem encaixa melhor no nosso plantel considerando atributos, custo e potencial?`
        : `Compare ${playerA.name} (${playerA.clubName}, age ${playerA.age}, CA ${playerA.ca ?? "?"}/PA ${playerA.pa ?? "?"}) vs ${playerB.name} (${playerB.clubName}, age ${playerB.age}, CA ${playerB.ca ?? "?"}/PA ${playerB.pa ?? "?"}). Which one is the better fit for our squad considering attributes, cost, and upside?`;
    await chat.sendMessage(prompt, {
      savePath: app.activeSavePath,
      snapshotId: app.activeSnapshotId,
      clubName: activeSave?.clubName ?? null,
      gameDate: activeSave?.gameDate ?? null,
      activeView: app.activeView,
      selectedPlayerUid: playerA.uid,
      attachedLabels: [playerA.name, playerB.name],
    });
  };

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="flex h-full w-full flex-col gap-0 overflow-hidden bg-[var(--bg-canvas)] p-0 sm:max-w-[740px] data-[side=right]:sm:max-w-[740px]"
      >
        <SheetHeader className="border-b border-border/80 bg-[var(--bg-surface)] px-5 py-4 pr-12">
          <div className="flex items-center justify-between gap-2">
            <div>
              <SheetTitle className="text-base font-semibold">
                {tr("Player Comparison", "Comparação de Jogadores")}
              </SheetTitle>
              <SheetDescription className="text-xs">
                {tr(
                  "Overlaid 6-axis tactical radar and attribute delta breakdown.",
                  "Radar tático de 6 eixos sobreposto e diferenças de atributos."
                )}
              </SheetDescription>
            </div>
            <div className="flex items-center gap-1.5">
              {onSwap && (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={onSwap}
                  className="h-7 gap-1 text-xs"
                >
                  <ArrowLeftRight className="size-3.5" />
                  {tr("Swap", "Trocar")}
                </Button>
              )}
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={!playerA || !playerB}
                onClick={handleAskOpenCodeCompare}
                className="h-7 gap-1.5 border-emerald-500/35 bg-emerald-500/10 text-xs text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20"
              >
                <Bot className="size-3.5" />
                {tr("Ask OpenCode", "Perguntar ao OpenCode")}
              </Button>
            </div>
          </div>
        </SheetHeader>

        <ScrollArea className="min-h-0 flex-1">
          <div className="space-y-4 p-5">
            {loading || !playerA || !playerB ? (
              <div className="space-y-3">
                <div className="grid grid-cols-2 gap-3">
                  <Skeleton className="h-24 rounded-xl" />
                  <Skeleton className="h-24 rounded-xl" />
                </div>
                <Skeleton className="h-60 rounded-xl" />
                <Skeleton className="h-64 rounded-xl" />
              </div>
            ) : (
              <>
                {/* Side-by-side Header Cards */}
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  {[
                    {
                      p: playerA,
                      accent: "border-emerald-500/40 bg-emerald-500/[0.04]",
                      ring: "border-emerald-500/70 text-emerald-400",
                      dot: "bg-emerald-400",
                    },
                    {
                      p: playerB,
                      accent: "border-sky-500/40 bg-sky-500/[0.04]",
                      ring: "border-sky-500/70 text-sky-400",
                      dot: "bg-sky-400",
                    },
                  ].map(({ p, accent, ring, dot }) => (
                    <div
                      key={p.uid}
                      className={cn(
                        "rounded-xl border p-3 text-xs",
                        accent
                      )}
                    >
                      <div className="flex items-center gap-3">
                        <MiniPortrait uniqueId={p.uniqueId} name={p.name} ringClass={ring} />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <span className={cn("size-2 shrink-0 rounded-full", dot)} />
                            <span className="truncate text-sm font-semibold text-foreground">
                              {p.name}
                            </span>
                          </div>
                          <div className="truncate text-[11px] text-muted-foreground">
                            {p.clubName || tr("Free Agent", "Livre")} · {p.age} {tr("yrs", "anos")}
                          </div>
                          <div className="mt-1 flex flex-wrap items-center gap-1">
                            {p.positions.slice(0, 3).map((pos) => (
                              <Badge
                                key={pos}
                                variant="secondary"
                                className="h-4 bg-[var(--bg-elevated)] px-1 text-[10px]"
                              >
                                {pos}
                              </Badge>
                            ))}
                          </div>
                        </div>
                      </div>
                      <div className="mt-2.5 grid grid-cols-3 gap-1.5 border-t border-border/60 pt-2 tabular-nums">
                        <div>
                          <div className="text-[10px] text-muted-foreground">CA / PA</div>
                          <div className="font-semibold">
                            <span className={abilityColorClass(p.ca)}>{p.ca ?? "—"}</span>
                            {!preferences.fogOfWar && (
                              <>
                                <span className="mx-1 text-muted-foreground">/</span>
                                <span className={abilityColorClass(p.pa)}>{p.pa ?? "—"}</span>
                              </>
                            )}
                          </div>
                        </div>
                        <div>
                          <div className="text-[10px] text-muted-foreground">
                            {tr("Value", "Valor")}
                          </div>
                          <div className="font-semibold">{formatMoney(p.value, moneyOpts)}</div>
                        </div>
                        <div>
                          <div className="text-[10px] text-muted-foreground">
                            {tr("Wage", "Salário")}
                          </div>
                          <div className="font-semibold">
                            {formatMoney(p.wage, {
                              ...moneyOpts,
                              suffix: wagePeriodSuffix(preferences.wagePeriod),
                            })}
                          </div>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>

                {/* Overlaid Dual Radar + Axis Summary */}
                <div className="grid grid-cols-1 items-center gap-3 rounded-xl border border-border/80 bg-[var(--bg-surface)] p-4 sm:grid-cols-12">
                  <div className="sm:col-span-7">
                    <AttributeRadar
                      primaryAttributes={playerA.attributes}
                      primaryLabel={playerA.name}
                      secondaryAttributes={playerB.attributes}
                      secondaryLabel={playerB.name}
                      lang={lang}
                      className="max-h-[250px]"
                    />
                  </div>
                  <div className="space-y-2 sm:col-span-5">
                    <div className="flex items-center gap-3 text-[11px]">
                      <span className="inline-flex items-center gap-1.5 font-medium text-emerald-400">
                        <span className="size-2 rounded-full bg-emerald-400" />
                        <span className="max-w-[100px] truncate">{playerA.name}</span>
                      </span>
                      <span className="inline-flex items-center gap-1.5 font-medium text-sky-400">
                        <span className="size-2 rounded-full bg-sky-400" />
                        <span className="max-w-[100px] truncate">{playerB.name}</span>
                      </span>
                    </div>
                    <div className="space-y-1.5">
                      {radarDelta.map((item) => (
                        <div
                          key={item.axis}
                          className="flex items-center justify-between rounded-md border border-border/60 bg-[var(--bg-elevated)]/50 px-2.5 py-1 text-xs tabular-nums"
                        >
                          <span className="text-muted-foreground">{item.axis}</span>
                          <div className="flex items-center gap-2">
                            <span className="font-semibold text-emerald-400">{item.a}</span>
                            <span
                              className={cn(
                                "min-w-9 rounded px-1 py-0.5 text-center text-[10px] font-semibold",
                                item.delta > 0 && "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
                                item.delta < 0 && "bg-sky-500/15 text-sky-700 dark:text-sky-300",
                                item.delta === 0 && "bg-muted text-muted-foreground"
                              )}
                            >
                              {item.delta > 0 ? `+${item.delta}` : item.delta}
                            </span>
                            <span className="font-semibold text-sky-400">{item.b}</span>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                </div>

                {/* Attribute Diff Table */}
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                      {tr("Attribute Breakdown", "Diferenças por Atributo")}
                    </h3>
                    <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground">
                      <span>{tr("Differences only", "Só diferenças")}</span>
                      <Switch
                        size="sm"
                        checked={diffOnly}
                        onCheckedChange={(checked) => setDiffOnly(Boolean(checked))}
                      />
                    </label>
                  </div>

                  <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                    {sections.map((section) => (
                      <div
                        key={section.key}
                        className="rounded-xl border border-border/80 bg-[var(--bg-surface)] p-3"
                      >
                        <div className="mb-2 flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                          <span>{section.label}</span>
                          <span>A / Δ / B</span>
                        </div>
                        <div className="space-y-1">
                          {section.rows.map((r) => (
                            <div
                              key={r.attr}
                              className="grid grid-cols-[1fr_auto_auto_auto] items-center gap-2 rounded px-1.5 py-0.5 text-xs hover:bg-muted/40"
                            >
                              <span className="truncate text-foreground/90">{r.attr}</span>
                              <span
                                className={cn(
                                  "w-6 text-right tabular-nums",
                                  attrColorClass(r.valA)
                                )}
                              >
                                {r.valA || "—"}
                              </span>
                              <span
                                className={cn(
                                  "min-w-9 rounded px-1.5 py-0.5 text-center text-[10px] font-semibold tabular-nums",
                                  r.delta > 0 && "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
                                  r.delta < 0 && "bg-rose-500/15 text-rose-700 dark:text-rose-300",
                                  r.delta === 0 && "bg-muted/60 text-muted-foreground"
                                )}
                              >
                                {r.delta > 0 ? `+${r.delta}` : r.delta}
                              </span>
                              <span
                                className={cn(
                                  "w-6 text-right tabular-nums",
                                  attrColorClass(r.valB)
                                )}
                              >
                                {r.valB || "—"}
                              </span>
                            </div>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              </>
            )}
          </div>
        </ScrollArea>
      </SheetContent>
    </Sheet>
  );
}
