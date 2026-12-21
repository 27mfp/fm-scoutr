import { Plus, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Progress } from "@/components/ui/progress";
import { formatCompactNumber } from "@/lib/theme";
import { cn } from "@/lib/utils";

export interface ContextPillItem {
  id: string;
  kind: "save" | "club" | "view" | "player" | "staff" | "custom";
  label: string;
  removable?: boolean;
}

export function ContextPills({
  pills,
  onRemove,
  onAddClick,
  addLabel = "Add context",
  className,
}: {
  pills: ContextPillItem[];
  onRemove?: (id: string) => void;
  onAddClick?: () => void;
  addLabel?: string;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-wrap items-center gap-1", className)}>
      {pills.map((pill) => (
        <Badge
          key={pill.id}
          variant="secondary"
          className="h-5 gap-1 border border-border/80 bg-[var(--bg-elevated)] px-1.5 text-[10px] font-medium text-muted-foreground"
        >
          <span
            className={cn(
              "size-1.5 rounded-full",
              pill.kind === "save" && "bg-emerald-400",
              pill.kind === "club" && "bg-sky-400",
              pill.kind === "player" && "bg-amber-400",
              pill.kind === "view" && "bg-violet-400",
              (pill.kind === "staff" || pill.kind === "custom") && "bg-slate-400"
            )}
          />
          <span className="max-w-[130px] truncate text-foreground/90">{pill.label}</span>
          {pill.removable !== false && onRemove && (
            <button
              type="button"
              onClick={() => onRemove(pill.id)}
              className="ml-0.5 rounded-full p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground"
              aria-label={`Remove ${pill.label}`}
            >
              <X className="size-2.5" />
            </button>
          )}
        </Badge>
      ))}
      {onAddClick && (
        <Button
          type="button"
          variant="ghost"
          size="icon-xs"
          onClick={onAddClick}
          title={addLabel}
          className="h-5 w-5 rounded-full border border-dashed border-border text-muted-foreground hover:text-foreground"
        >
          <Plus className="size-3" />
        </Button>
      )}
    </div>
  );
}

export function ContextUsageMeter({
  used,
  size,
  label = "Context usage",
  className,
}: {
  used: number;
  size: number;
  label?: string;
  className?: string;
}) {
  const safeSize = Math.max(1, size);
  const pct = Math.min(100, Math.round((used / safeSize) * 100));
  const tone =
    pct >= 85
      ? "text-rose-400"
      : pct >= 65
        ? "text-amber-400"
        : "text-muted-foreground";

  return (
    <Popover>
      <PopoverTrigger
        render={
          <button
            type="button"
            className={cn(
              "inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 text-[11px] tabular-nums transition-colors hover:bg-accent",
              tone,
              className
            )}
          />
        }
      >
        <span className="relative flex size-2.5 items-center justify-center">
          <span
            className={cn(
              "size-1.5 rounded-full",
              pct >= 85
                ? "bg-rose-400"
                : pct >= 65
                  ? "bg-amber-400"
                  : "bg-emerald-400"
            )}
          />
        </span>
        <span>
          {formatCompactNumber(used)} / {formatCompactNumber(safeSize)}
        </span>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        side="top"
        sideOffset={6}
        className="w-60 border border-border bg-[var(--bg-elevated)] p-3 text-xs"
      >
        <div className="flex items-center justify-between font-medium">
          <span>{label}</span>
          <span className="tabular-nums text-emerald-400">{pct}%</span>
        </div>
        <Progress value={pct} className="mt-2 h-1.5" />
        <div className="mt-2 flex items-center justify-between text-[11px] tabular-nums text-muted-foreground">
          <span>{used.toLocaleString()} tokens</span>
          <span>{safeSize.toLocaleString()} max</span>
        </div>
      </PopoverContent>
    </Popover>
  );
}
