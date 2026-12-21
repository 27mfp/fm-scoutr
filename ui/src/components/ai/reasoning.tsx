import * as React from "react";
import { BrainCircuit } from "lucide-react";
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

export interface ReasoningProps {
  text: string;
  streaming?: boolean;
  label?: string;
  defaultOpen?: boolean;
  className?: string;
}

export function Reasoning({
  text,
  streaming = false,
  label = "Reasoning",
  defaultOpen = false,
  className,
}: ReasoningProps) {
  const [open, setOpen] = React.useState(defaultOpen);
  const wordCount = React.useMemo(
    () => (text.trim() ? text.trim().split(/\s+/).length : 0),
    [text]
  );

  return (
    <Trace className={cn("my-1", className)}>
      <TraceCollapsible open={open} onOpenChange={setOpen}>
        <TraceCollapsibleTrigger>
          <TraceLine status={streaming ? "running" : undefined}>
            <TraceIcon>
              <BrainCircuit className="size-3.5 text-sky-400" />
            </TraceIcon>
            <TraceTitle className="text-xs font-medium">{label}</TraceTitle>
            {wordCount > 0 && (
              <TraceDescription className="text-[11px]">
                {streaming ? "…" : `${wordCount}w`}
              </TraceDescription>
            )}
          </TraceLine>
        </TraceCollapsibleTrigger>
        <TraceCollapsibleContent className="text-xs whitespace-pre-wrap text-muted-foreground/90">
          {text}
        </TraceCollapsibleContent>
      </TraceCollapsible>
    </Trace>
  );
}
