import * as React from "react";
import { Check, ChevronDown, Clock, Cpu, Search, Sparkles } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Badge } from "@/components/ui/badge";

export interface ModelOptionItem {
  id: string;
  label: string;
  provider?: string;
  description?: string;
  contextWindow?: number;
  reasoning?: boolean;
}

export interface ModelSelectorProps {
  value: string;
  options: ModelOptionItem[];
  recentIds?: string[];
  onSelect: (id: string) => void;
  disabled?: boolean;
  placeholder?: string;
  searchPlaceholder?: string;
  emptyLabel?: string;
  recentLabel?: string;
  className?: string;
}

function inferProvider(opt: ModelOptionItem): string {
  if (opt.provider && opt.provider.trim()) return opt.provider.trim();
  if (opt.id.includes("/")) {
    return opt.id.split("/")[0];
  }
  if (opt.label.includes("·")) {
    return opt.label.split("·")[0].trim();
  }
  return "Models";
}

export function ModelSelector({
  value,
  options,
  recentIds = [],
  onSelect,
  disabled,
  placeholder = "Select model",
  searchPlaceholder = "Search models or providers...",
  emptyLabel = "No models match.",
  recentLabel = "Recent",
  className,
}: ModelSelectorProps) {
  const [open, setOpen] = React.useState(false);
  const [query, setQuery] = React.useState("");
  const inputRef = React.useRef<HTMLInputElement>(null);

  const selected = React.useMemo(
    () => options.find((o) => o.id === value) ?? null,
    [options, value]
  );

  const normalizedQuery = query.trim().toLowerCase();

  const filtered = React.useMemo(() => {
    if (!normalizedQuery) return options;
    return options.filter((o) => {
      const provider = inferProvider(o).toLowerCase();
      return (
        o.label.toLowerCase().includes(normalizedQuery) ||
        o.id.toLowerCase().includes(normalizedQuery) ||
        provider.includes(normalizedQuery) ||
        (o.description?.toLowerCase().includes(normalizedQuery) ?? false)
      );
    });
  }, [options, normalizedQuery]);

  const recentOptions = React.useMemo(() => {
    if (normalizedQuery || recentIds.length === 0) return [];
    const byId = new Map(options.map((o) => [o.id, o]));
    return recentIds
      .map((id) => byId.get(id))
      .filter((x): x is ModelOptionItem => Boolean(x))
      .slice(0, 4);
  }, [options, recentIds, normalizedQuery]);

  const grouped = React.useMemo(() => {
    const map = new Map<string, ModelOptionItem[]>();
    for (const opt of filtered) {
      const provider = inferProvider(opt);
      const list = map.get(provider);
      if (list) list.push(opt);
      else map.set(provider, [opt]);
    }
    return Array.from(map.entries());
  }, [filtered]);

  React.useEffect(() => {
    if (open) {
      const id = window.setTimeout(() => inputRef.current?.focus(), 20);
      return () => window.clearTimeout(id);
    } else {
      setQuery("");
    }
  }, [open]);

  const handlePick = (id: string) => {
    onSelect(id);
    setOpen(false);
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button
            variant="outline"
            size="xs"
            disabled={disabled || options.length === 0}
            className={cn(
              "h-7 max-w-[230px] justify-between gap-1.5 border-border bg-[var(--bg-elevated)] px-2 text-xs font-medium text-foreground hover:bg-accent/80",
              className
            )}
          />
        }
      >
        <Cpu className="size-3.5 shrink-0 text-emerald-400" />
        <span className="truncate">{selected?.label ?? placeholder}</span>
        <ChevronDown className="size-3 shrink-0 opacity-60" />
      </PopoverTrigger>
      <PopoverContent
        align="start"
        side="bottom"
        sideOffset={6}
        className="w-80 border border-border bg-[var(--bg-elevated)] p-0 shadow-xl"
      >
        <div className="flex items-center gap-2 border-b border-border px-2.5 py-2">
          <Search className="size-3.5 shrink-0 text-muted-foreground" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={searchPlaceholder}
            className="w-full bg-transparent text-xs text-foreground placeholder:text-muted-foreground focus:outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => setQuery("")}
              className="text-[10px] text-muted-foreground hover:text-foreground"
            >
              ESC
            </button>
          )}
        </div>

        <div className="max-h-72 overflow-y-auto overscroll-contain p-1.5 scrollbar-thin">
          {recentOptions.length > 0 && (
            <div className="mb-1.5">
              <div className="flex items-center gap-1 px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                <Clock className="size-3" />
                <span>{recentLabel}</span>
              </div>
              {recentOptions.map((opt) => (
                <ModelRow
                  key={`recent-${opt.id}`}
                  opt={opt}
                  active={opt.id === value}
                  onPick={handlePick}
                />
              ))}
              <div className="my-1 h-px bg-border" />
            </div>
          )}

          {grouped.length === 0 ? (
            <div className="py-6 text-center text-xs text-muted-foreground">
              {emptyLabel}
            </div>
          ) : (
            grouped.map(([provider, items]) => (
              <div key={provider} className="mb-1.5 last:mb-0">
                <div className="flex items-center justify-between px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
                  <span className="truncate">{provider}</span>
                  <span className="tabular-nums opacity-60">{items.length}</span>
                </div>
                {items.map((opt) => (
                  <ModelRow
                    key={opt.id}
                    opt={opt}
                    active={opt.id === value}
                    onPick={handlePick}
                  />
                ))}
              </div>
            ))
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

function ModelRow({
  opt,
  active,
  onPick,
}: {
  opt: ModelOptionItem;
  active: boolean;
  onPick: (id: string) => void;
}) {
  return (
    <button
      type="button"
      onClick={() => onPick(opt.id)}
      className={cn(
        "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors",
        active
          ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
          : "text-foreground hover:bg-accent/70"
      )}
    >
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5">
          <span className="truncate font-medium">{opt.label}</span>
          {opt.reasoning && (
            <Sparkles className="size-3 shrink-0 text-amber-400" />
          )}
        </div>
        {opt.description && (
          <p className="truncate text-[11px] text-muted-foreground">
            {opt.description}
          </p>
        )}
      </div>
      {opt.contextWindow && (
        <Badge
          variant="secondary"
          className="h-4 px-1 text-[10px] font-normal tabular-nums text-muted-foreground"
        >
          {Math.round(opt.contextWindow / 1000)}k
        </Badge>
      )}
      <Check
        className={cn(
          "size-3.5 shrink-0 text-emerald-400",
          active ? "opacity-100" : "opacity-0"
        )}
      />
    </button>
  );
}
