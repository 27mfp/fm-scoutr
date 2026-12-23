import {
  ArrowUpRight,
  Check,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

export interface ProposalConfirmationProps {
  tool: string;
  summary: string;
  argumentsJson: Record<string, unknown>;
  titleLabel?: string;
  actionLabel?: string;
  onOpenInManage: () => void;
  className?: string;
}

export function ProposalConfirmation({
  tool,
  summary,
  argumentsJson,
  titleLabel = "Proposed Manage Action",
  actionLabel = "Open in Manage",
  onOpenInManage,
  className,
}: ProposalConfirmationProps) {
  const entries = Object.entries(argumentsJson ?? {});

  return (
    <div
      className={cn(
        "my-1.5 rounded-lg border border-emerald-500/30 bg-emerald-500/[0.06] p-3 text-xs",
        className
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-semibold text-emerald-700 dark:text-emerald-300">
          <SlidersHorizontal className="size-3.5" />
          <span>{titleLabel}</span>
        </div>
        <Badge
          variant="outline"
          className="h-5 border-emerald-500/30 font-mono text-[10px] text-emerald-700 dark:text-emerald-300"
        >
          {tool}
        </Badge>
      </div>

      {summary && (
        <p className="mt-1.5 text-xs leading-relaxed text-foreground">{summary}</p>
      )}

      {entries.length > 0 && (
        <div className="mt-2 rounded-md border border-border bg-[var(--bg-canvas)]/80 px-2.5 py-2 font-mono text-[11px]">
          {entries.map(([key, val]) => (
            <div key={key} className="flex items-baseline justify-between gap-3 py-0.5">
              <span className="shrink-0 text-muted-foreground">{key}</span>
              <span className="truncate text-right text-emerald-800 dark:text-emerald-200">
                {typeof val === "object" ? JSON.stringify(val) : String(val)}
              </span>
            </div>
          ))}
        </div>
      )}

      <div className="mt-2.5 flex items-center justify-end">
        <Button
          size="xs"
          onClick={onOpenInManage}
          className="gap-1 bg-emerald-500 text-emerald-950 hover:bg-emerald-400"
        >
          <span>{actionLabel}</span>
          <ArrowUpRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}

export interface PermissionOptionItem {
  id: string;
  name: string;
  kind: "allow_once" | "allow_always" | "reject_once" | "reject_always";
}

export interface PermissionConfirmationProps {
  titleLabel?: string;
  tool: string;
  title: string;
  detail: string;
  options: PermissionOptionItem[];
  answered?: { name: string; allowed: boolean } | "cancelled" | null;
  onAnswer: (optionId: string) => void;
  className?: string;
}

export function PermissionConfirmation({
  titleLabel = "Permission Requested",
  tool,
  title,
  detail,
  options,
  answered,
  onAnswer,
  className,
}: PermissionConfirmationProps) {
  return (
    <div
      className={cn(
        "my-1.5 rounded-lg border border-amber-500/30 bg-amber-500/[0.06] p-3 text-xs",
        className
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-semibold text-amber-700 dark:text-amber-300">
          <ShieldCheck className="size-3.5" />
          <span>{titleLabel}</span>
        </div>
        <code className="rounded bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">
          {tool}
        </code>
      </div>

      <p className="mt-1.5 font-medium text-foreground">{title}</p>
      {detail && (
        <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
          {detail}
        </p>
      )}

      {answered ? (
        <div className="mt-2 flex items-center gap-1.5 text-[11px] text-muted-foreground">
          {answered === "cancelled" ? (
            <>
              <X className="size-3.5 text-rose-400" />
              <span>Cancelled</span>
            </>
          ) : (
            <>
              {answered.allowed ? (
                <Check className="size-3.5 text-emerald-400" />
              ) : (
                <X className="size-3.5 text-rose-400" />
              )}
              <span>{answered.name}</span>
            </>
          )}
        </div>
      ) : (
        <div className="mt-2.5 flex flex-wrap gap-1.5">
          {options.map((opt) => {
            const isAllow = opt.kind === "allow_once" || opt.kind === "allow_always";
            return (
              <Button
                key={opt.id}
                size="xs"
                variant={isAllow ? "default" : "outline"}
                onClick={() => onAnswer(opt.id)}
                className={cn(
                  "h-6 px-2 text-[11px]",
                  isAllow && "bg-emerald-500 text-emerald-950 hover:bg-emerald-400"
                )}
              >
                {opt.name}
              </Button>
            );
          })}
        </div>
      )}
    </div>
  );
}

export function ForeignBlockedBadge({
  title,
  state,
  label = "Blocked non-Scoutr tool",
}: {
  title: string;
  state: "attempted" | "blocked" | "ran";
  label?: string;
}) {
  return (
    <div className="my-1 flex items-center gap-2 rounded-md border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-700 dark:text-rose-300">
      <ShieldAlert className="size-3.5 shrink-0" />
      <span className="font-medium">{label}:</span>
      <code className="truncate font-mono text-[11px] text-rose-800 dark:text-rose-200">{title}</code>
      <Badge
        variant="outline"
        className="ml-auto h-4 border-rose-500/30 px-1.5 text-[10px] uppercase text-rose-700 dark:text-rose-300"
      >
        {state}
      </Badge>
    </div>
  );
}
