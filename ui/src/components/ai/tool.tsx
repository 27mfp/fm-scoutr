import * as React from "react";
import { AlertCircle, CheckCircle2, Loader2, Wrench } from "lucide-react";
import {
  Trace,
  TraceCollapsible,
  TraceCollapsibleContent,
  TraceCollapsibleTrigger,
  TraceDescription,
  TraceIcon,
  TraceLine,
  TraceTitle,
} from "@/components/ui/trace";
import { cn } from "@/lib/utils";

export type ToolCallStatus = "running" | "done" | "failed";

export interface ToolCallView {
  id: string;
  tool: string;
  title: string;
  detail: string;
  state: ToolCallStatus;
}

export interface ToolGroupProps {
  calls: ToolCallView[];
  summaryLabel: string;
  defaultOpen?: boolean;
  className?: string;
}

export function ToolGroup({
  calls,
  summaryLabel,
  defaultOpen = false,
  className,
}: ToolGroupProps) {
  const [open, setOpen] = React.useState(defaultOpen);
  const hasRunning = calls.some((c) => c.state === "running");
  const hasError = calls.some((c) => c.state === "failed");

  const status = hasRunning ? "running" : hasError ? "error" : undefined;

  return (
    <Trace className={cn("my-1", className)}>
      <TraceCollapsible open={open} onOpenChange={setOpen}>
        <TraceCollapsibleTrigger>
          <TraceLine status={status}>
            <TraceIcon>
              {hasRunning ? (
                <Loader2 className="size-3.5 animate-spin text-emerald-400" />
              ) : hasError ? (
                <AlertCircle className="size-3.5 text-rose-400" />
              ) : (
                <Wrench className="size-3.5 text-emerald-400" />
              )}
            </TraceIcon>
            <TraceTitle className="text-xs font-medium">{summaryLabel}</TraceTitle>
            <TraceDescription className="text-[11px]">
              {hasRunning ? "running" : `${calls.length}`}
            </TraceDescription>
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="space-y-1.5">
          {calls.map((call) => (
            <ToolCallItem key={call.id} call={call} />
          ))}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  );
}

export function ToolCallItem({ call }: { call: ToolCallView }) {
  return (
    <div className="flex items-start gap-2 rounded-md border border-border/70 bg-[var(--bg-canvas)]/70 px-2.5 py-1.5 text-xs">
      <span className="mt-0.5 shrink-0">
        {call.state === "running" ? (
          <Loader2 className="size-3.5 animate-spin text-emerald-400" />
        ) : call.state === "failed" ? (
          <AlertCircle className="size-3.5 text-rose-400" />
        ) : (
          <CheckCircle2 className="size-3.5 text-emerald-400" />
        )}
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5">
          <span className="truncate font-medium text-foreground">{call.title || call.tool}</span>
          <code className="rounded bg-muted px-1 py-0.2 font-mono text-[10px] text-muted-foreground">
            {call.tool}
          </code>
        </div>
        {call.detail && (
          <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
            {call.detail}
          </p>
        )}
      </div>
    </div>
  );
}
