import {
  AlertTriangle,
  Bot,
  Download,
  Loader2,
  Radio,
  Search,
} from "lucide-react";
import { SidebarTrigger } from "@/components/ui/sidebar";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { ALL_NAV_ITEMS } from "@/components/layout/nav";
import { useActiveSave, useAppStore, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";
import { formatGameDate } from "@/lib/theme";
import { cn } from "@/lib/utils";

export function Topbar() {
  const t = useT();
  const activeView = useAppStore((s) => s.activeView);
  const setView = useAppStore((s) => s.setView);
  const activeSave = useActiveSave();
  const importProgress = useAppStore((s) => s.importProgress);
  const startImport = useAppStore((s) => s.startImport);
  const liveStatus = useAppStore((s) => s.liveStatus);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const dateStyle = useAppStore((s) => s.preferences.dateStyle);

  const chatOpen = useChatStore((s) => s.open);
  const toggleChat = useChatStore((s) => s.toggleOpen);
  const chatStreaming = useChatStore((s) => s.streaming);

  const currentNav = ALL_NAV_ITEMS.find((i) => i.id === activeView);
  const Icon = currentNav?.icon;

  const connected = Boolean(liveStatus?.connected);
  const inLiveMatch = Boolean(liveStatus?.inLiveMatch);
  const blockerCount = liveStatus?.blockers.length ?? 0;

  const needsImport = Boolean(
    activeSave && (activeSave.snapshotId == null || activeSave.isStale)
  );

  return (
    <header className="flex h-11 shrink-0 items-center justify-between gap-2 border-b border-border bg-[var(--bg-surface)] px-3">
      {/* Left: Sidebar trigger + Breadcrumb + Save Freshness */}
      <div className="flex min-w-0 items-center gap-2">
        <SidebarTrigger className="size-7 text-muted-foreground hover:text-foreground" />
        <div className="h-4 w-px bg-border" />
        <div className="flex min-w-0 items-center gap-1.5">
          {Icon && <Icon className="size-3.5 shrink-0 text-emerald-400" />}
          <h1 className="truncate text-xs font-semibold tracking-tight text-foreground">
            {currentNav ? t(currentNav.labelKey) : activeView}
          </h1>
          {activeSave && (
            <span className="hidden truncate text-[11px] tabular-nums text-muted-foreground sm:inline">
              · {activeSave.clubName} · {formatGameDate(activeSave.gameDate, dateStyle)}
            </span>
          )}
        </div>

        {importProgress ? (
          <div className="ml-1 flex items-center gap-1.5 rounded-md border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[11px] text-emerald-300">
            <Loader2 className="size-3 animate-spin" />
            <span className="tabular-nums">
              {importProgress.tableName ?? t("saves.importing")} {importProgress.percent}%
            </span>
          </div>
        ) : needsImport && activeSave ? (
          <Button
            size="xs"
            variant="outline"
            onClick={() => void startImport(activeSave.path)}
            className="ml-1 h-6 gap-1 border-amber-500/35 bg-amber-500/10 px-2 text-[11px] text-amber-200 hover:bg-amber-500/20 hover:text-amber-100"
          >
            <Download className="size-3" />
            <span>
              {activeSave.snapshotId == null ? t("saves.import") : t("saves.updateData")}
            </span>
          </Button>
        ) : null}
      </div>

      {/* Right: Global Live Bridge Pill + Ctrl+K + Ctrl+J */}
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          onClick={() => setView("manage")}
          title={
            connected
              ? `${liveStatus?.gameVersion ?? "FM"} · ${liveStatus?.screenName ?? ""}`
              : t("live.disconnected")
          }
          className={cn(
            "flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-[11px] font-medium transition-colors",
            inLiveMatch
              ? "border-rose-500/40 bg-rose-500/12 text-rose-200 hover:bg-rose-500/20"
              : connected
                ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200 hover:bg-emerald-500/15"
                : "border-border bg-[var(--bg-elevated)] text-muted-foreground hover:text-foreground"
          )}
        >
          {inLiveMatch ? (
            <Radio className="size-3 animate-pulse text-rose-400" />
          ) : (
            <span
              className={cn(
                "size-1.5 rounded-full",
                connected ? "bg-emerald-400" : "bg-zinc-500"
              )}
            />
          )}
          <span className="hidden sm:inline">
            {inLiveMatch
              ? t("live.match")
              : connected
                ? t("live.connected")
                : t("live.disconnected")}
          </span>
          {connected && blockerCount > 0 && (
            <Badge
              variant="outline"
              className="ml-0.5 h-4 gap-0.5 border-amber-500/40 bg-amber-500/15 px-1 text-[10px] tabular-nums text-amber-300"
            >
              <AlertTriangle className="size-2.5" />
              {blockerCount}
            </Badge>
          )}
        </button>

        <Button
          variant="outline"
          size="xs"
          onClick={() => setCommandPaletteOpen(true)}
          className="h-7 gap-2 border-border bg-[var(--bg-elevated)] px-2 text-xs text-muted-foreground hover:text-foreground"
        >
          <Search className="size-3.5" />
          <span className="hidden md:inline">{t("topbar.search")}</span>
          <kbd className="rounded border border-border bg-[var(--bg-canvas)] px-1 font-mono text-[10px] text-muted-foreground">
            Ctrl+K
          </kbd>
        </Button>

        <Button
          variant={chatOpen ? "secondary" : "outline"}
          size="xs"
          onClick={toggleChat}
          className={cn(
            "h-7 gap-1.5 px-2 text-xs",
            chatOpen
              ? "border border-emerald-500/35 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/20"
              : "border-border bg-[var(--bg-elevated)] text-muted-foreground hover:text-foreground"
          )}
        >
          <Bot className="size-3.5 text-emerald-400" />
          <span className="hidden sm:inline">{t("topbar.chat")}</span>
          {chatStreaming && (
            <span className="size-1.5 animate-pulse rounded-full bg-amber-400" />
          )}
        </Button>
      </div>
    </header>
  );
}
