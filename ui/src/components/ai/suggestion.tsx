import { Sparkles } from "lucide-react";
import { cn } from "@/lib/utils";

export function Suggestions({
  items,
  onSelect,
  className,
}: {
  items: string[];
  onSelect: (prompt: string) => void;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      {items.map((prompt) => (
        <Suggestion key={prompt} prompt={prompt} onSelect={onSelect} />
      ))}
    </div>
  );
}

export function Suggestion({
  prompt,
  onSelect,
}: {
  prompt: string;
  onSelect: (prompt: string) => void;
}) {
  return (
    <button
      type="button"
      onClick={() => onSelect(prompt)}
      className="group flex w-full items-center gap-2 rounded-lg border border-border bg-[var(--bg-surface)] px-3 py-2 text-left text-xs text-foreground/90 transition-colors hover:border-emerald-500/40 hover:bg-[var(--bg-elevated)]"
    >
      <Sparkles className="size-3.5 shrink-0 text-emerald-400/75 transition-colors group-hover:text-emerald-400" />
      <span className="leading-snug">{prompt}</span>
    </button>
  );
}
