import * as React from "react";
import { Building2, RotateCcw, Terminal, User } from "lucide-react";
import {
  ContextPills,
  ContextUsageMeter,
  PromptInput,
  type ContextPillItem,
} from "@/components/ai";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import type { MessageKey } from "@/lib/i18n";
import { useChatStore } from "@/stores/chatStore";
import type { ChatContextPayload } from "@/lib/ipc";

export function ChatComposer({
  draft,
  setDraft,
  onSend,
}: {
  draft: string;
  setDraft: (val: string) => void;
  onSend: (text: string, context: ChatContextPayload) => void;
}) {
  const t = useT();
  const lang = useLanguage();
  const activeSave = useActiveSave();
  const activeView = useAppStore((s) => s.activeView);
  const activePlayerUid = useAppStore((s) => s.activePlayerUid);
  const activeClubUid = useAppStore((s) => s.activeClubUid);
  const activeStaffUid = useAppStore((s) => s.activeStaffUid);
  const quickPlayers = useAppStore((s) => s.quickPlayers);
  const quickClubs = useAppStore((s) => s.quickClubs);

  const streaming = useChatStore((s) => s.streaming);
  const cancelTurn = useChatStore((s) => s.cancelTurn);
  const usage = useChatStore((s) => s.usage);
  const availableCommands = useChatStore((s) => s.availableCommands);
  const commandItems = useChatStore((s) => s.commandItems);
  const detachedContexts = useChatStore((s) => s.detachedContexts);
  const customContexts = useChatStore((s) => s.customContexts);
  const detachContext = useChatStore((s) => s.detachContext);
  const attachContext = useChatStore((s) => s.attachContext);
  const removeCustomContext = useChatStore((s) => s.removeCustomContext);
  const resetDetachedContexts = useChatStore((s) => s.resetDetachedContexts);
  const newConversation = useChatStore((s) => s.newConversation);

  const [mentionsOpen, setMentionsOpen] = React.useState(false);
  const [slashOpen, setSlashOpen] = React.useState(false);

  const basePills = React.useMemo<ContextPillItem[]>(() => {
    const list: ContextPillItem[] = [];
    if (activeSave) {
      list.push({ id: "ctx:save", kind: "save", label: activeSave.fileName });
      const fileStem = activeSave.fileName.replace(/\.fm$/i, "").trim().toLowerCase();
      const clubClean = (activeSave.clubName ?? "").trim();
      if (clubClean && clubClean.toLowerCase() !== fileStem) {
        list.push({ id: "ctx:club", kind: "club", label: clubClean });
      }
    }
    const viewLabel = t(`view.${activeView}` as MessageKey);
    list.push({
      id: "ctx:view",
      kind: "view",
      label: `${lang === "pt" ? "Vista" : "View"}: ${viewLabel}`,
    });
    if (activePlayerUid != null) {
      const p = quickPlayers.find((x) => x.uid === activePlayerUid);
      list.push({
        id: "ctx:player",
        kind: "player",
        label: p ? p.name : `${lang === "pt" ? "Jogador" : "Player"} #${activePlayerUid}`,
      });
    }
    if (activeClubUid != null) {
      const c = quickClubs.find((x) => x.uid === activeClubUid);
      list.push({
        id: "ctx:selected-club",
        kind: "club",
        label: c ? c.name : `${lang === "pt" ? "Clube" : "Club"} #${activeClubUid}`,
      });
    }
    return list.filter((p) => !detachedContexts.includes(p.id));
  }, [
    activeSave,
    activeView,
    activePlayerUid,
    activeClubUid,
    quickPlayers,
    quickClubs,
    detachedContexts,
    lang,
    t,
  ]);

  const allPills = React.useMemo(
    () => [...basePills, ...customContexts],
    [basePills, customContexts]
  );

  const buildPayload = (): ChatContextPayload => {
    const activeIds = new Set(allPills.map((p) => p.id));
    return {
      savePath: activeIds.has("ctx:save") ? (activeSave?.path ?? null) : null,
      snapshotId: activeIds.has("ctx:save") ? (activeSave?.snapshotId ?? null) : null,
      clubName: activeIds.has("ctx:club") ? (activeSave?.clubName ?? null) : null,
      gameDate: activeSave?.gameDate ?? null,
      activeView: activeIds.has("ctx:view") ? activeView : undefined,
      selectedPlayerUid: activeIds.has("ctx:player") ? activePlayerUid : null,
      selectedClubUid: activeIds.has("ctx:selected-club") ? activeClubUid : null,
      selectedStaffUid: activeStaffUid,
      attachedLabels: customContexts.map((c) => c.label),
    };
  };

  const handleRemovePill = (id: string) => {
    if (customContexts.some((c) => c.id === id)) {
      removeCustomContext(id);
    } else {
      detachContext(id);
    }
  };

  const handleSubmit = () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (trimmed === "/new") {
      setDraft("");
      void newConversation(activeSave?.careerKey ?? null);
      return;
    }
    onSend(trimmed, buildPayload());
    setDraft("");
  };

  const handleSlashPick = (cmd: string) => {
    setSlashOpen(false);
    if (cmd === "new") {
      void newConversation(activeSave?.careerKey ?? null);
      return;
    }
    setDraft(`/${cmd} `);
  };

  return (
    <div className="shrink-0 space-y-2 border-t border-border bg-[var(--bg-canvas)]/70 p-2.5">
      {/* Context Pills Row + @ Mention Popover */}
      <div className="flex min-w-0 items-center gap-1.5">
        <ContextPills
          pills={allPills}
          onRemove={handleRemovePill}
          onAddClick={() => setMentionsOpen(true)}
          addLabel={t("chat.addContext")}
          className="min-w-0 flex-1 flex-nowrap overflow-x-auto no-scrollbar py-0.5 [&>*]:shrink-0"
        />
      </div>

      {/* Hidden/anchored Popovers for @ mentions and / slash commands */}
      <div className="relative">
        <Popover open={mentionsOpen} onOpenChange={setMentionsOpen}>
          <PopoverTrigger render={<span className="sr-only" />} />
          <PopoverContent
            align="start"
            side="top"
            sideOffset={8}
            className="w-64 border border-border bg-[var(--bg-elevated)] p-1.5 shadow-xl"
          >
            <div className="flex items-center justify-between px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
              <span>{t("chat.addContext")}</span>
              {detachedContexts.length > 0 && (
                <button
                  type="button"
                  onClick={() => {
                    resetDetachedContexts();
                    setMentionsOpen(false);
                  }}
                  className="inline-flex items-center gap-1 text-emerald-600 hover:underline dark:text-emerald-400"
                >
                  <RotateCcw className="size-2.5" />
                  {lang === "pt" ? "Repor" : "Reset"}
                </button>
              )}
            </div>
            <div className="max-h-52 overflow-y-auto scrollbar-thin">
              {quickPlayers.slice(0, 6).map((p) => (
                <button
                  key={`mp-${p.uid}`}
                  type="button"
                  onClick={() => {
                    attachContext({
                      id: `custom:player:${p.uid}`,
                      kind: "player",
                      label: `${p.name} (${p.position})`,
                    });
                    setMentionsOpen(false);
                  }}
                  className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs text-foreground hover:bg-accent"
                >
                  <User className="size-3.5 text-amber-600 dark:text-amber-400" />
                  <span className="truncate font-medium">{p.name}</span>
                  <span className="ml-auto text-[10px] text-muted-foreground">
                    {p.position}
                  </span>
                </button>
              ))}
              {quickClubs.slice(0, 4).map((c) => (
                <button
                  key={`mc-${c.uid}`}
                  type="button"
                  onClick={() => {
                    attachContext({
                      id: `custom:club:${c.uid}`,
                      kind: "club",
                      label: c.name,
                    });
                    setMentionsOpen(false);
                  }}
                  className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs text-foreground hover:bg-accent"
                >
                  <Building2 className="size-3.5 text-sky-600 dark:text-sky-400" />
                  <span className="truncate font-medium">{c.name}</span>
                </button>
              ))}
            </div>
          </PopoverContent>
        </Popover>

        <Popover open={slashOpen} onOpenChange={setSlashOpen}>
          <PopoverTrigger render={<span className="sr-only" />} />
          <PopoverContent
            align="start"
            side="top"
            sideOffset={8}
            className="w-64 border border-border bg-[var(--bg-elevated)] p-1.5 shadow-xl"
          >
            <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-muted-foreground">
              {lang === "pt" ? "Comandos Slash" : "Slash Commands"}
            </div>
            {(() => {
              const seen = new Set<string>(["new"]);
              const items: { name: string; description: string }[] = [
                {
                  name: "new",
                  description: lang === "pt" ? "Nova conversa" : "Start new conversation",
                },
              ];
              for (const c of commandItems) {
                if (!seen.has(c.name)) {
                  seen.add(c.name);
                  items.push({ name: c.name, description: c.description });
                }
              }
              for (const name of availableCommands) {
                if (!seen.has(name)) {
                  seen.add(name);
                  items.push({ name, description: "" });
                }
              }
              return items.map((item) => (
                <button
                  key={item.name}
                  type="button"
                  onClick={() => handleSlashPick(item.name)}
                  className="flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-left text-xs text-foreground hover:bg-accent"
                >
                  <Terminal className="mt-0.5 size-3 shrink-0 text-emerald-600 dark:text-emerald-400" />
                  <div className="min-w-0 flex-1">
                    <div className="font-mono font-medium">/{item.name}</div>
                    {item.description && (
                      <div className="truncate text-[10px] text-muted-foreground">
                        {item.description}
                      </div>
                    )}
                  </div>
                </button>
              ));
            })()}
          </PopoverContent>
        </Popover>

        <PromptInput
          value={draft}
          onChange={setDraft}
          onSubmit={handleSubmit}
          onStop={() => void cancelTurn()}
          streaming={streaming}
          placeholder={t("chat.placeholder")}
          sendLabel={t("chat.send")}
          stopLabel={t("chat.stop")}
          onOpenMentions={() => setMentionsOpen((v) => !v)}
          onOpenSlash={() => setSlashOpen((v) => !v)}
          footerRight={
            usage.used > 0 ? (
              <ContextUsageMeter
                used={usage.used}
                size={usage.size}
                label={t("chat.tokens")}
              />
            ) : (
              <span className="inline-flex items-center gap-1.5 px-1.5 py-0.5 text-[11px] text-muted-foreground">
                <span className="size-1.5 rounded-full bg-emerald-500 dark:bg-emerald-400" />
                <span>{lang === "pt" ? "Pronto" : "Ready"}</span>
              </span>
            )
          }
        />
      </div>
    </div>
  );
}
