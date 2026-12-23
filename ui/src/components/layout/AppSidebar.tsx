import * as React from "react";
import {
  Bot,
  Check,
  ChevronsUpDown,
  Download,
  FolderOpen,
  RefreshCw,
} from "lucide-react";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
} from "@/components/ui/sidebar";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { NAV_GROUPS } from "@/components/layout/nav";
import { clubBadgeUrl } from "@/lib/ipc";
import { formatBytes, formatGameDate, formatRelativeTime, initialsFor } from "@/lib/theme";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";
import { cn } from "@/lib/utils";

function ClubCrest({
  uniqueId,
  name,
  size = "md",
}: {
  uniqueId: number | null | undefined;
  name: string;
  size?: "sm" | "md";
}) {
  const [failed, setFailed] = React.useState(false);
  React.useEffect(() => { setFailed(false); }, [uniqueId]);
  const url = failed ? null : clubBadgeUrl(uniqueId);
  const dims = size === "sm" ? "size-6 text-[10px]" : "size-7 text-[11px]";

  if (url) {
    return (
      <img
        src={url}
        alt={name}
        onError={() => setFailed(true)}
        className={cn(dims, "shrink-0 rounded-md object-contain")}
      />
    );
  }

  return (
    <span
      className={cn(
        dims,
        "flex shrink-0 items-center justify-center rounded-md border border-emerald-500/30 bg-emerald-500/12 font-semibold tracking-tight text-emerald-700 dark:border-emerald-500/25 dark:text-emerald-300"
      )}
    >
      {initialsFor(name)}
    </span>
  );
}

export function AppSidebar() {
  const t = useT();
  const lang = useLanguage();
  const activeView = useAppStore((s) => s.activeView);
  const setView = useAppStore((s) => s.setView);
  const careers = useAppStore((s) => s.careers);
  const activeSave = useActiveSave();
  const selectSave = useAppStore((s) => s.selectSave);
  const refreshSaves = useAppStore((s) => s.refreshSaves);
  const chooseSaveFolder = useAppStore((s) => s.chooseSaveFolder);
  const startImport = useAppStore((s) => s.startImport);
  const importProgress = useAppStore((s) => s.importProgress);
  const dateStyle = useAppStore((s) => s.preferences.dateStyle);
  const liveStatus = useAppStore((s) => s.liveStatus);

  const chatOpen = useChatStore((s) => s.open);
  const toggleChat = useChatStore((s) => s.toggleOpen);
  const activeAgent = useChatStore((s) => s.activeAgent);
  const agents = useChatStore((s) => s.agents);
  const chatStreaming = useChatStore((s) => s.streaming);

  const [switcherOpen, setSwitcherOpen] = React.useState(false);

  const agentMeta = React.useMemo(
    () => agents.find((a) => a.id === activeAgent),
    [agents, activeAgent]
  );

  const liveConnected = Boolean(liveStatus?.connected);
  const blockerCount = liveStatus?.blockers.length ?? 0;
  const saveNeedsAttention = Boolean(
    activeSave && (activeSave.isStale || activeSave.snapshotId == null)
  );

  return (
    <Sidebar collapsible="icon" className="border-r border-sidebar-border bg-sidebar">
      <SidebarHeader className="border-b border-sidebar-border p-2">
        <SidebarMenu>
          <SidebarMenuItem>
            <Popover open={switcherOpen} onOpenChange={setSwitcherOpen}>
              <PopoverTrigger
                render={
                  <SidebarMenuButton
                    size="lg"
                    tooltip={
                      activeSave
                        ? `${activeSave.careerName} · ${formatGameDate(activeSave.gameDate, dateStyle)}`
                        : t("saves.noCareer")
                    }
                    className="h-11 rounded-lg bg-[var(--bg-surface)]/80 px-2 ring-1 ring-border/70 hover:bg-[var(--bg-elevated)]"
                  />
                }
              >
                <div className="relative">
                  <ClubCrest
                    uniqueId={activeSave?.clubUniqueId}
                    name={activeSave?.clubName || "Scoutr"}
                  />
                  {saveNeedsAttention && (
                    <span
                      title={
                        activeSave?.snapshotId == null
                          ? t("saves.notImported")
                          : t("saves.stale")
                      }
                      className="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-amber-500 ring-2 ring-sidebar dark:bg-amber-400"
                    />
                  )}
                </div>
                <div className="grid min-w-0 flex-1 text-left leading-tight">
                  <span className="truncate text-xs font-semibold text-foreground">
                    {activeSave?.careerName ?? t("saves.noCareer")}
                  </span>
                  <span className="truncate text-[11px] tabular-nums text-muted-foreground">
                    {activeSave
                      ? formatGameDate(activeSave.gameDate, dateStyle)
                      : t("saves.chooseFolder")}
                  </span>
                </div>
                <ChevronsUpDown className="ml-auto size-3.5 shrink-0 text-muted-foreground" />
              </PopoverTrigger>

              <PopoverContent
                side="right"
                align="start"
                sideOffset={8}
                className="w-80 border border-border bg-[var(--bg-elevated)] p-0 shadow-2xl"
              >
                <div className="flex items-center justify-between border-b border-border px-3 py-2">
                  <span className="text-xs font-semibold text-foreground">
                    {t("saves.careers")}
                  </span>
                  <div className="flex items-center gap-1">
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      onClick={() => void refreshSaves()}
                      title={t("saves.refresh")}
                    >
                      <RefreshCw className="size-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      onClick={() => {
                        setSwitcherOpen(false);
                        void chooseSaveFolder();
                      }}
                      title={t("saves.chooseFolder")}
                    >
                      <FolderOpen className="size-3.5" />
                    </Button>
                  </div>
                </div>

                <div className="max-h-72 overflow-y-auto overscroll-contain p-1.5 scrollbar-thin">
                  {careers.length === 0 ? (
                    <div className="px-3 py-6 text-center text-xs text-muted-foreground">
                      {t("saves.noCareer")}
                    </div>
                  ) : (
                    careers.map((career) => (
                      <div key={career.careerKey} className="mb-2 last:mb-0">
                        <div className="flex items-center gap-2 px-2 py-1">
                          <ClubCrest
                            uniqueId={career.clubUniqueId}
                            name={career.clubName}
                            size="sm"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-1.5">
                              <span className="truncate text-xs font-semibold text-foreground">
                                {career.careerName}
                              </span>
                              {career.isLastPlayed && (
                                <span
                                  title={t("saves.lastPlayed")}
                                  className="size-1.5 shrink-0 rounded-full bg-emerald-500 dark:bg-emerald-400"
                                />
                              )}
                            </div>
                            <p className="text-[10px] tabular-nums text-muted-foreground">
                              {formatGameDate(career.latestGameDate, dateStyle)} ·{" "}
                              {t("saves.count", { count: career.saves.length })}
                            </p>
                          </div>
                        </div>

                        <div className="mt-0.5 space-y-0.5 pl-2">
                          {career.saves.map((save) => {
                            const selected = save.path === activeSave?.path;
                            return (
                              <button
                                key={save.path}
                                type="button"
                                onClick={() => {
                                  selectSave(save.path);
                                  setSwitcherOpen(false);
                                }}
                                className={cn(
                                  "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors",
                                  selected
                                    ? "bg-emerald-500/12 text-emerald-800 dark:bg-emerald-500/15 dark:text-emerald-200"
                                    : "text-foreground/90 hover:bg-accent/70"
                                )}
                              >
                                <div className="min-w-0 flex-1">
                                  <div className="flex items-center gap-1.5">
                                    <span className="truncate font-medium">
                                      {save.fileName}
                                    </span>
                                    {save.snapshotId == null ? (
                                      <Badge
                                        variant="outline"
                                        className="h-4 border-amber-500/40 bg-amber-500/10 px-1 text-[9px] text-amber-800 dark:text-amber-300"
                                      >
                                        {t("saves.notImported")}
                                      </Badge>
                                    ) : save.isStale ? (
                                      <Badge
                                        variant="outline"
                                        title={t("saves.stale")}
                                        className="h-4 border-amber-500/40 bg-amber-500/10 px-1 text-[9px] text-amber-800 dark:text-amber-300"
                                      >
                                        {lang === "pt" ? "Desatualizada" : "Stale"}
                                      </Badge>
                                    ) : null}
                                  </div>
                                  <p className="text-[10px] tabular-nums text-muted-foreground">
                                    {formatGameDate(save.gameDate, dateStyle)} ·{" "}
                                    {formatRelativeTime(save.modifiedAt, lang)} ·{" "}
                                    {formatBytes(save.sizeBytes)}
                                  </p>
                                </div>
                                <Check
                                  className={cn(
                                    "size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400",
                                    selected ? "opacity-100" : "opacity-0"
                                  )}
                                />
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    ))
                  )}
                </div>

                {activeSave && (
                  <div className="flex items-center justify-between gap-2 border-t border-border bg-[var(--bg-surface)]/70 p-2">
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() => {
                        setSwitcherOpen(false);
                        setView("saves");
                      }}
                      className="text-xs"
                    >
                      {t("view.saves")}
                    </Button>
                    <Button
                      size="xs"
                      disabled={importProgress != null}
                      onClick={() => {
                        setSwitcherOpen(false);
                        void startImport(activeSave.path);
                      }}
                      className="gap-1.5 bg-emerald-600 text-xs text-white hover:bg-emerald-500 dark:bg-emerald-500 dark:text-emerald-950 dark:hover:bg-emerald-400"
                    >
                      <Download className="size-3.5" />
                      <span>
                        {activeSave.snapshotId == null
                          ? t("saves.import")
                          : t("saves.updateData")}
                      </span>
                    </Button>
                  </div>
                )}
              </PopoverContent>
            </Popover>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>

      <SidebarContent className="scrollbar-thin">
        {NAV_GROUPS.map((group) => (
          <SidebarGroup key={group.id} className="py-1.5">
            <SidebarGroupLabel className="h-6 px-2 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground/75">
              {t(group.labelKey)}
            </SidebarGroupLabel>
            <SidebarGroupContent>
              <SidebarMenu>
                {group.items.map((item) => {
                  const Icon = item.icon;
                  const isActive = activeView === item.id;
                  const isManage = item.id === "manage";
                  return (
                    <SidebarMenuItem key={item.id}>
                      <SidebarMenuButton
                        isActive={isActive}
                        tooltip={
                          item.shortcut
                            ? `${t(item.labelKey)} (${item.shortcut})`
                            : t(item.labelKey)
                        }
                        onClick={() => setView(item.id)}
                        className={cn(
                          "h-8 text-xs font-medium",
                          isActive &&
                            "bg-emerald-500/12 text-emerald-800 hover:bg-emerald-500/15 hover:text-emerald-900 dark:text-emerald-300 dark:hover:text-emerald-200"
                        )}
                      >
                        <Icon
                          className={cn(
                            "size-4 shrink-0",
                            isActive ? "text-emerald-600 dark:text-emerald-400" : "text-muted-foreground"
                          )}
                        />
                        <span>{t(item.labelKey)}</span>
                        {isManage && (
                          <span
                            title={liveConnected ? t("live.connected") : t("live.disconnected")}
                            className={cn(
                              "ml-1 size-1.5 shrink-0 rounded-full",
                              liveConnected ? "bg-emerald-500 dark:bg-emerald-400" : "bg-zinc-400 dark:bg-zinc-600"
                            )}
                          />
                        )}
                      </SidebarMenuButton>
                      {isManage && blockerCount > 0 ? (
                        <SidebarMenuBadge
                          title={t("live.blockers", { count: blockerCount })}
                          className="rounded-full bg-amber-500/15 px-1.5 text-[10px] font-semibold tabular-nums text-amber-800 dark:text-amber-300"
                        >
                          {blockerCount}
                        </SidebarMenuBadge>
                      ) : item.shortcut ? (
                        <SidebarMenuBadge className="text-[10px] font-normal text-muted-foreground/75 dark:text-muted-foreground/55">
                          {item.shortcut}
                        </SidebarMenuBadge>
                      ) : null}
                    </SidebarMenuItem>
                  );
                })}
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        ))}
      </SidebarContent>

      <SidebarFooter className="border-t border-sidebar-border p-2">
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton
              isActive={chatOpen}
              tooltip={`${agentMeta?.name ?? "OpenCode"} (Ctrl+J)`}
              onClick={toggleChat}
              className={cn(
                "h-9 rounded-lg border border-border/80 bg-[var(--bg-surface)] px-2.5 text-xs font-medium",
                chatOpen &&
                  "border-emerald-500/35 bg-emerald-500/12 text-emerald-800 dark:text-emerald-200"
              )}
            >
              <Bot className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
              <div className="flex min-w-0 flex-1 items-center gap-1.5">
                <span className="truncate">{agentMeta?.name ?? "OpenCode"}</span>
                <span
                  className={cn(
                    "size-1.5 shrink-0 rounded-full",
                    chatStreaming
                      ? "animate-pulse bg-amber-500 dark:bg-amber-400"
                      : agentMeta?.available !== false
                        ? "bg-emerald-500 dark:bg-emerald-400"
                        : "bg-zinc-400 dark:bg-zinc-500"
                  )}
                />
              </div>
              <span className="text-[10px] text-muted-foreground">Ctrl+J</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
      <SidebarRail />
    </Sidebar>
  );
}
