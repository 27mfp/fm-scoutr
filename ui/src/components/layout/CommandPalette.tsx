import * as React from "react";
import {
  Bot,
  Building2,
  Download,
  Languages,
  PanelLeft,
  Plus,
  SlidersHorizontal,
  Sparkles,
  SunMoon,
  User,
} from "lucide-react";
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
  CommandShortcut,
} from "@/components/ui/command";
import { ALL_NAV_ITEMS } from "@/components/layout/nav";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

export function CommandPalette() {
  const t = useT();
  const lang = useLanguage();
  const open = useAppStore((s) => s.commandPaletteOpen);
  const setOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const [query, setQuery] = React.useState("");
  const setView = useAppStore((s) => s.setView);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  const startImport = useAppStore((s) => s.startImport);
  const activeSave = useActiveSave();
  const preferences = useAppStore((s) => s.preferences);
  const updatePreferences = useAppStore((s) => s.updatePreferences);
  const quickPlayers = useAppStore((s) => s.quickPlayers);
  const quickClubs = useAppStore((s) => s.quickClubs);
  const manageTools = useAppStore((s) => s.manageTools);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const openManageProposal = useAppStore((s) => s.openManageProposal);

  const toggleChat = useChatStore((s) => s.toggleOpen);
  const setChatOpen = useChatStore((s) => s.setOpen);
  const newConversation = useChatStore((s) => s.newConversation);
  const sendMessage = useChatStore((s) => s.sendMessage);

  const close = () => {
    setQuery("");
    setOpen(false);
  };
  const q = query.trim().toLowerCase();
  const hit = (...parts: string[]) => !q || parts.some((s) => s.toLowerCase().includes(q));
  const visibleNavItems = React.useMemo(
    () => ALL_NAV_ITEMS.filter((item) => hit(t(item.labelKey), item.id)),
    [q, t]
  );
  const visiblePlayers = React.useMemo(
    () =>
      quickPlayers
        .filter((pl) => hit(pl.name, pl.clubName, pl.position))
        .slice(0, 10),
    [quickPlayers, q]
  );
  const visibleClubs = React.useMemo(
    () => quickClubs.filter((cl) => hit(cl.name, cl.nation)).slice(0, 8),
    [quickClubs, q]
  );
  const visibleManageTools = React.useMemo(() => {
    const list = q
      ? manageTools.filter((tool) => hit(tool.title, tool.name, tool.category))
      : manageTools;
    return list.slice(0, 40);
  }, [manageTools, q]);

  const runAiPrompt = (prompt: string) => {
    close();
    setChatOpen(true);
    void sendMessage(prompt, {
      savePath: activeSave?.path ?? null,
      snapshotId: activeSave?.snapshotId ?? null,
      clubName: activeSave?.clubName ?? null,
      gameDate: activeSave?.gameDate ?? null,
      activeView: useAppStore.getState().activeView,
    });
  };

  return (
    <CommandDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) setQuery("");
        setOpen(next);
      }}
    >
      <Command shouldFilter={false} className="border border-border bg-[var(--bg-elevated)]">
        <CommandInput
          value={query}
          onValueChange={setQuery}
          placeholder={t("cmd.placeholder")}
        />
        <CommandList className="max-h-96">
          <CommandEmpty>{t("cmd.empty")}</CommandEmpty>

          <CommandGroup heading={t("cmd.group.views")}>
            {visibleNavItems.map((item) => {
              const Icon = item.icon;
              return (
                <CommandItem
                  key={item.id}
                  value={`view ${t(item.labelKey)} ${item.id}`}
                  onSelect={() => {
                    setView(item.id);
                    close();
                  }}
                >
                  <Icon className="size-4 text-emerald-400" />
                  <span>{t(item.labelKey)}</span>
                  {item.shortcut && <CommandShortcut>{item.shortcut}</CommandShortcut>}
                </CommandItem>
              );
            })}
          </CommandGroup>

          <CommandSeparator />

          <CommandGroup heading={t("cmd.group.actions")}>
            <CommandItem
              onSelect={() => {
                toggleSidebar();
                close();
              }}
            >
              <PanelLeft className="size-4 text-muted-foreground" />
              <span>{t("cmd.action.toggleSidebar")}</span>
              <CommandShortcut>Ctrl+B</CommandShortcut>
            </CommandItem>
            <CommandItem
              onSelect={() => {
                toggleChat();
                close();
              }}
            >
              <Bot className="size-4 text-emerald-400" />
              <span>{t("cmd.action.toggleChat")}</span>
              <CommandShortcut>Ctrl+J</CommandShortcut>
            </CommandItem>
            {activeSave && (
              <CommandItem
                onSelect={() => {
                  void startImport(activeSave.path);
                  close();
                }}
              >
                <Download className="size-4 text-amber-400" />
                <span>{t("cmd.action.importSave")}</span>
              </CommandItem>
            )}
            <CommandItem
              onSelect={() => {
                setChatOpen(true);
                void newConversation(activeSave?.careerKey ?? null);
                close();
              }}
            >
              <Plus className="size-4 text-emerald-400" />
              <span>{t("cmd.action.newChat")}</span>
            </CommandItem>
            <CommandItem
              onSelect={() => {
                void updatePreferences({
                  theme: preferences.theme === "light" ? "dark" : "light",
                });
                close();
              }}
            >
              <SunMoon className="size-4 text-sky-400" />
              <span>{t("cmd.action.toggleTheme")}</span>
            </CommandItem>
            <CommandItem
              onSelect={() => {
                void updatePreferences({ language: lang === "en" ? "pt" : "en" });
                close();
              }}
            >
              <Languages className="size-4 text-sky-400" />
              <span>{t("cmd.action.toggleLang")}</span>
            </CommandItem>
          </CommandGroup>

          <CommandSeparator />

          <CommandGroup heading={t("cmd.group.chat")}>
            <CommandItem
              onSelect={() =>
                runAiPrompt(
                  lang === "pt"
                    ? "Analisa os pontos fracos do meu plantel atual e sugere 3 prioridades de reforço."
                    : "Analyze my current squad weaknesses and suggest 3 signing priorities."
                )
              }
            >
              <Sparkles className="size-4 text-emerald-400" />
              <span>
                {lang === "pt"
                  ? "Analisar pontos fracos do plantel"
                  : "Analyze squad weaknesses"}
              </span>
            </CommandItem>
            <CommandItem
              onSelect={() =>
                runAiPrompt(
                  lang === "pt"
                    ? "Encontra wonderkids sub-21 com PA elevada que encaixem no nosso orçamento."
                    : "Find U-21 wonderkids with high PA that fit our transfer budget."
                )
              }
            >
              <Sparkles className="size-4 text-emerald-400" />
              <span>
                {lang === "pt" ? "Procurar wonderkids sub-21" : "Find U-21 wonderkids"}
              </span>
            </CommandItem>
          </CommandGroup>

          {visiblePlayers.length > 0 && (
            <>
              <CommandSeparator />
              <CommandGroup heading={t("cmd.group.players")}>
                {visiblePlayers.map((p) => (
                  <CommandItem
                    key={p.uid}
                    value={`player ${p.name} ${p.clubName} ${p.position}`}
                    onSelect={() => {
                      setView("players");
                      openPlayerDrawer(p.uid);
                      close();
                    }}
                  >
                    <User className="size-4 text-sky-400" />
                    <span className="truncate">{p.name}</span>
                    <span className="ml-auto text-[11px] tabular-nums text-muted-foreground">
                      {p.position} · {p.clubName}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          )}

          {visibleClubs.length > 0 && (
            <>
              <CommandSeparator />
              <CommandGroup heading={t("cmd.group.clubs")}>
                {visibleClubs.map((c) => (
                  <CommandItem
                    key={c.uid}
                    value={`club ${c.name} ${c.nation}`}
                    onSelect={() => {
                      setView("clubs");
                      openClubDrawer(c.uid);
                      close();
                    }}
                  >
                    <Building2 className="size-4 text-amber-400" />
                    <span className="truncate">{c.name}</span>
                    <span className="ml-auto text-[11px] text-muted-foreground">
                      {c.nation}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          )}

          {visibleManageTools.length > 0 && (
            <>
              <CommandSeparator />
              <CommandGroup heading={t("cmd.group.manage")}>
                {visibleManageTools.map((tool) => (
                  <CommandItem
                    key={tool.name}
                    value={`manage ${tool.title} ${tool.name} ${tool.category}`}
                    onSelect={() => {
                      openManageProposal(tool.name, {});
                      close();
                    }}
                  >
                    <SlidersHorizontal className="size-4 text-emerald-400" />
                    <span className="truncate">{tool.title}</span>
                    <span className="ml-auto font-mono text-[10px] text-muted-foreground">
                      {tool.category}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          )}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
