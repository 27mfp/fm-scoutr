import * as React from "react";
import {
  Bot,
  Check,
  ChevronDown,
  Download,
  Eye,
  EyeOff,
  History,
  Lock,
  Plus,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { ModelSelector } from "@/components/ai";
import { useActiveSave, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";
import { formatRelativeTime } from "@/lib/theme";
import { cn } from "@/lib/utils";

export function ChatHeader() {
  const t = useT();
  const lang = useLanguage();
  const activeSave = useActiveSave();

  const agents = useChatStore((s) => s.agents);
  const activeAgent = useChatStore((s) => s.activeAgent);
  const switchAgent = useChatStore((s) => s.switchAgent);
  const title = useChatStore((s) => s.title);
  const conversationId = useChatStore((s) => s.conversationId);
  const newConversation = useChatStore((s) => s.newConversation);
  const history = useChatStore((s) => s.history);
  const historyQuery = useChatStore((s) => s.historyQuery);
  const setHistoryQuery = useChatStore((s) => s.setHistoryQuery);
  const openConversation = useChatStore((s) => s.openConversation);
  const deleteConversation = useChatStore((s) => s.deleteConversation);
  const exportMarkdown = useChatStore((s) => s.exportMarkdown);
  const setOpen = useChatStore((s) => s.setOpen);
  const configOptions = useChatStore((s) => s.configOptions);
  const recentModels = useChatStore((s) => s.recentModels);
  const setConfigOption = useChatStore((s) => s.setConfigOption);
  const readOnly = useChatStore((s) => s.readOnly);
  const proposalsEnabled = useChatStore((s) => s.proposalsEnabled);
  const fogOfWar = useChatStore((s) => s.fogOfWar);
  const streaming = useChatStore((s) => s.streaming);
  const resumed = useChatStore((s) => s.resumed);

  const [historyOpen, setHistoryOpen] = React.useState(false);

  const currentAgent = agents.find((a) => a.id === activeAgent);
  const agentName = currentAgent?.name ?? "OpenCode";
  const trimmedTitle = title.trim();
  const isDuplicateAgentTitle =
    !trimmedTitle ||
    trimmedTitle.toLowerCase() === agentName.toLowerCase() ||
    trimmedTitle.toLowerCase() === activeAgent.toLowerCase();
  const displayTitle = isDuplicateAgentTitle ? t("chat.newConversation") : trimmedTitle;

  const modelOpt = configOptions.find((o) => o.category === "model");
  const effortOpt = configOptions.find((o) => o.category === "effort");
  const speedOpt = configOptions.find((o) => o.category === "speed");

  const filteredHistory = React.useMemo(() => {
    const q = historyQuery.trim().toLowerCase();
    if (!q) return history;
    return history.filter(
      (h) =>
        h.title.toLowerCase().includes(q) ||
        h.agent.toLowerCase().includes(q)
    );
  }, [history, historyQuery]);

  const handleExport = () => {
    const md = exportMarkdown();
    if (typeof navigator !== "undefined" && navigator.clipboard) {
      navigator.clipboard.writeText(md).catch(() => {});
    }
    const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `scoutr-chat-${Date.now()}.md`;
    a.click();
    URL.revokeObjectURL(url);
    toast.success(t("chat.exported"));
  };

  return (
    <div className="shrink-0 border-b border-border bg-[var(--bg-surface)]">
      {/* Row 1: Agent Switcher, Title, History, New, Export, Close */}
      <div className="flex h-11 items-center justify-between gap-1.5 px-2.5">
        <div className="flex min-w-0 items-center gap-1.5">
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="outline"
                  size="xs"
                  className="h-7 shrink-0 gap-1.5 border-border bg-[var(--bg-elevated)] px-2 text-xs font-semibold text-foreground hover:bg-accent"
                />
              }
            >
              <Bot className="size-3.5 text-emerald-600 dark:text-emerald-400" />
              <span>{agentName}</span>
              <span
                className={cn(
                  "size-1.5 rounded-full",
                  currentAgent?.available !== false
                    ? "bg-emerald-500 dark:bg-emerald-400"
                    : "bg-zinc-400 dark:bg-zinc-500"
                )}
              />
              <ChevronDown className="size-3 opacity-60" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="w-60 bg-[var(--bg-elevated)]">
              <DropdownMenuLabel>{t("chat.agent")}</DropdownMenuLabel>
              <DropdownMenuSeparator />
              {agents.map((ag) => (
                <DropdownMenuItem
                  key={ag.id}
                  onClick={() => void switchAgent(ag.id, activeSave?.careerKey ?? null)}
                  className="flex items-center justify-between gap-2 py-1.5 text-xs"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span
                      className={cn(
                        "size-2 shrink-0 rounded-full",
                        ag.available
                          ? "bg-emerald-500 dark:bg-emerald-400"
                          : "bg-zinc-400 dark:bg-zinc-600"
                      )}
                    />
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="font-medium text-foreground">{ag.name}</span>
                        {ag.version && (
                          <span className="font-mono text-[10px] text-muted-foreground">
                            v{ag.version}
                          </span>
                        )}
                      </div>
                      {ag.note && (
                        <p className="truncate text-[10px] text-muted-foreground">
                          {ag.note}
                        </p>
                      )}
                    </div>
                  </div>
                  {ag.id === activeAgent && (
                    <Check className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
                  )}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>

          <span className="truncate text-xs text-muted-foreground" title={displayTitle}>
            {displayTitle}
          </span>
          {resumed && (
            <Badge
              variant="outline"
              className="hidden h-4 shrink-0 border-emerald-500/35 bg-emerald-500/10 px-1.5 text-[9px] font-medium text-emerald-700 dark:text-emerald-300 sm:inline-flex"
            >
              {lang === "pt" ? "Retomada" : "Resumed"}
            </Badge>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-0.5">
          <Popover open={historyOpen} onOpenChange={setHistoryOpen}>
            <PopoverTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon-xs"
                  title={t("chat.history")}
                  aria-label={t("chat.history")}
                  className="text-muted-foreground hover:text-foreground"
                />
              }
            >
              <History className="size-3.5" />
            </PopoverTrigger>
            <PopoverContent
              align="end"
              sideOffset={6}
              className="w-72 border border-border bg-[var(--bg-elevated)] p-0 shadow-xl"
            >
              <div className="flex items-center gap-2 border-b border-border px-2.5 py-2">
                <Search className="size-3.5 text-muted-foreground" />
                <input
                  value={historyQuery}
                  onChange={(e) => setHistoryQuery(e.target.value)}
                  placeholder={t("chat.searchHistory")}
                  className="w-full bg-transparent text-xs text-foreground placeholder:text-muted-foreground focus:outline-none"
                />
              </div>
              <div className="max-h-64 overflow-y-auto p-1.5 scrollbar-thin">
                {filteredHistory.length === 0 ? (
                  <p className="py-6 text-center text-xs text-muted-foreground">
                    {t("chat.noHistory")}
                  </p>
                ) : (
                  filteredHistory.map((item) => (
                    <div
                      key={item.id}
                      className={cn(
                        "group flex items-center gap-1.5 rounded-md px-2 py-1.5 text-xs transition-colors focus-within:bg-accent/60",
                        item.id === conversationId
                          ? "bg-emerald-500/12 text-emerald-800 dark:bg-emerald-500/15 dark:text-emerald-200"
                          : "hover:bg-accent/70"
                      )}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          void openConversation(item.id);
                          setHistoryOpen(false);
                        }}
                        className="min-w-0 flex-1 text-left focus-visible:outline-none"
                      >
                        <div className="truncate font-medium text-foreground">
                          {item.title.trim().toLowerCase() === item.agent.toLowerCase()
                            ? t("chat.newConversation")
                            : item.title}
                        </div>
                        <div className="flex items-center gap-1.5 text-[10px] tabular-nums text-muted-foreground">
                          <span>{item.agent}</span>
                          <span>·</span>
                          <span>{formatRelativeTime(item.updatedAt, lang)}</span>
                        </div>
                      </button>
                      <div className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100 focus-within:opacity-100">
                        {item.id === conversationId && (
                          <button
                            type="button"
                            onClick={handleExport}
                            className="rounded p-1 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
                            title={t("chat.exportMarkdown")}
                            aria-label={t("chat.exportMarkdown")}
                          >
                            <Download className="size-3" />
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => void deleteConversation(item.id)}
                          className="rounded p-1 text-muted-foreground transition-colors hover:bg-destructive/15 hover:text-destructive focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring"
                          title={lang === "pt" ? "Eliminar" : "Delete"}
                          aria-label={lang === "pt" ? "Eliminar" : "Delete"}
                        >
                          <Trash2 className="size-3" />
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </PopoverContent>
          </Popover>

          <Button
            variant="ghost"
            size="icon-xs"
            onClick={() => void newConversation(activeSave?.careerKey ?? null)}
            title={t("chat.newConversation")}
            aria-label={t("chat.newConversation")}
            className="text-muted-foreground hover:text-foreground"
          >
            <Plus className="size-3.5" />
          </Button>

          <Button
            variant="ghost"
            size="icon-xs"
            onClick={handleExport}
            title={t("chat.exportMarkdown")}
            aria-label={t("chat.exportMarkdown")}
            className="text-muted-foreground hover:text-foreground"
          >
            <Download className="size-3.5" />
          </Button>

          <Button
            variant="ghost"
            size="icon-xs"
            onClick={() => setOpen(false)}
            title={`${t("chat.close")} (Ctrl+J)`}
            aria-label={t("chat.close")}
            className="text-muted-foreground hover:text-foreground"
          >
            <X className="size-3.5" />
          </Button>
        </div>
      </div>

      {/* Row 2: ModelSelector + Effort/Speed + Policy Status Badges */}
      <div className="flex flex-wrap items-center gap-1.5 border-t border-border/70 bg-[var(--bg-canvas)]/50 px-2.5 py-1.5">
        {modelOpt && (
          <ModelSelector
            value={modelOpt.currentValue}
            options={modelOpt.options}
            recentIds={recentModels}
            disabled={streaming}
            placeholder={t("chat.model")}
            searchPlaceholder={t("chat.searchModels")}
            emptyLabel={t("chat.noModels")}
            recentLabel={t("chat.recentModels")}
            onSelect={(id) => void setConfigOption(modelOpt.id, id)}
          />
        )}

        {effortOpt && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="outline"
                  size="xs"
                  disabled={streaming}
                  className="h-7 gap-1 border-border bg-[var(--bg-elevated)] px-2 text-[11px] text-muted-foreground hover:text-foreground"
                />
              }
            >
              <SlidersHorizontal className="size-3" />
              <span>
                {effortOpt.options.find((o) => o.id === effortOpt.currentValue)?.label ??
                  t("chat.effort")}
              </span>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="w-36 bg-[var(--bg-elevated)]">
              <DropdownMenuLabel>{t("chat.effort")}</DropdownMenuLabel>
              {effortOpt.options.map((o) => (
                <DropdownMenuItem
                  key={o.id}
                  onClick={() => void setConfigOption(effortOpt.id, o.id)}
                  className="justify-between text-xs"
                >
                  <span>{o.label}</span>
                  {o.id === effortOpt.currentValue && (
                    <Check className="size-3 text-emerald-600 dark:text-emerald-400" />
                  )}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}

        {speedOpt && (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="outline"
                  size="xs"
                  disabled={streaming}
                  className="h-7 gap-1 border-border bg-[var(--bg-elevated)] px-2 text-[11px] text-muted-foreground hover:text-foreground"
                />
              }
            >
              <span>
                {speedOpt.options.find((o) => o.id === speedOpt.currentValue)?.label ??
                  t("chat.speed")}
              </span>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="w-32 bg-[var(--bg-elevated)]">
              <DropdownMenuLabel>{t("chat.speed")}</DropdownMenuLabel>
              {speedOpt.options.map((o) => (
                <DropdownMenuItem
                  key={o.id}
                  onClick={() => void setConfigOption(speedOpt.id, o.id)}
                  className="justify-between text-xs"
                >
                  <span>{o.label}</span>
                  {o.id === speedOpt.currentValue && (
                    <Check className="size-3 text-emerald-600 dark:text-emerald-400" />
                  )}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}

        <div className="ml-auto flex items-center gap-1">
          <Badge
            variant="outline"
            className="h-5 gap-1 border-border/80 bg-[var(--bg-surface)] px-1.5 text-[10px] font-normal text-muted-foreground"
            title={proposalsEnabled ? t("chat.proposalsOn") : t("chat.readOnly")}
          >
            <Lock className="size-2.5 text-emerald-600 dark:text-emerald-400" />
            <span>{readOnly ? t("chat.readOnly") : "RW"}</span>
          </Badge>
          <Badge
            variant="outline"
            className={cn(
              "h-5 gap-1 border-border/80 bg-[var(--bg-surface)] px-1.5 text-[10px] font-normal",
              fogOfWar
                ? "border-amber-500/35 bg-amber-500/10 text-amber-800 dark:text-amber-300"
                : "text-muted-foreground"
            )}
          >
            {fogOfWar ? <EyeOff className="size-2.5" /> : <Eye className="size-2.5" />}
            <span>{fogOfWar ? t("chat.fogOn") : t("chat.fogOff")}</span>
          </Badge>
        </div>
      </div>
    </div>
  );
}
