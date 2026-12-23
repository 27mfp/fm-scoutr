import * as React from "react";
import {
  Bot,
  Building2,
  Download,
  Languages,
  Loader2,
  PanelLeft,
  Plus,
  SlidersHorizontal,
  Sparkles,
  SunMoon,
  User,
  UserCheck,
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
import {
  ipc,
  type ClubRowDto,
  type PlayerRowDto,
  type StaffRowDto,
} from "@/lib/ipc";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

interface RemoteSearchResults {
  query: string;
  players: PlayerRowDto[];
  clubs: ClubRowDto[];
  staff: StaffRowDto[];
}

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
  const activeSnapshotId = useAppStore((s) => s.activeSnapshotId);
  const preferences = useAppStore((s) => s.preferences);
  const updatePreferences = useAppStore((s) => s.updatePreferences);
  const quickPlayers = useAppStore((s) => s.quickPlayers);
  const quickClubs = useAppStore((s) => s.quickClubs);
  const quickStaff = useAppStore((s) => s.quickStaff);
  const manageTools = useAppStore((s) => s.manageTools);
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const openStaffDrawer = useAppStore((s) => s.openStaffDrawer);
  const openManageProposal = useAppStore((s) => s.openManageProposal);

  const toggleChat = useChatStore((s) => s.toggleOpen);
  const setChatOpen = useChatStore((s) => s.setOpen);
  const newConversation = useChatStore((s) => s.newConversation);
  const sendMessage = useChatStore((s) => s.sendMessage);

  const [remoteResults, setRemoteResults] = React.useState<RemoteSearchResults | null>(null);
  const [searching, setSearching] = React.useState(false);

  const close = React.useCallback(() => {
    setQuery("");
    setRemoteResults(null);
    setSearching(false);
    setOpen(false);
  }, [setOpen]);

  const trimmedQuery = query.trim();
  const q = trimmedQuery.toLowerCase();

  // Debounced live backend FTS search across Players, Clubs, and Staff
  React.useEffect(() => {
    if (!open || activeSnapshotId == null || trimmedQuery.length < 2) {
      setRemoteResults(null);
      setSearching(false);
      return;
    }

    let cancelled = false;
    setSearching(true);
    const snapshotId = activeSnapshotId;
    const search = trimmedQuery;

    const timer = window.setTimeout(() => {
      void Promise.allSettled([
        ipc.playersQuery({ snapshotId, search, limit: 10 }),
        ipc.clubsQuery({ snapshotId, search, limit: 8 }),
        ipc.staffQuery({ snapshotId, search, limit: 8 }),
      ]).then(([playersRes, clubsRes, staffRes]) => {
        if (cancelled) return;
        setRemoteResults({
          query: search,
          players: playersRes.status === "fulfilled" ? playersRes.value.rows : [],
          clubs: clubsRes.status === "fulfilled" ? clubsRes.value.rows : [],
          staff: staffRes.status === "fulfilled" ? staffRes.value.rows : [],
        });
        setSearching(false);
      });
    }, 180);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, activeSnapshotId, trimmedQuery]);

  const hit = React.useCallback(
    (...parts: Array<string | null | undefined>) =>
      !q || parts.some((s) => Boolean(s) && s!.toLowerCase().includes(q)),
    [q]
  );

  const runAiPrompt = React.useCallback(
    (prompt: string) => {
      close();
      setChatOpen(true);
      void sendMessage(prompt, {
        savePath: activeSave?.path ?? null,
        snapshotId: activeSave?.snapshotId ?? null,
        clubName: activeSave?.clubName ?? null,
        gameDate: activeSave?.gameDate ?? null,
        activeView: useAppStore.getState().activeView,
      });
    },
    [activeSave, close, sendMessage, setChatOpen]
  );

  const visibleNavItems = React.useMemo(
    () =>
      ALL_NAV_ITEMS.filter((item) =>
        hit(t(item.labelKey), item.id, item.shortcut)
      ),
    [hit, t]
  );

  const visibleActions = React.useMemo(() => {
    const actions: Array<{
      id: string;
      label: string;
      keywords: string;
      shortcut?: string;
      icon: React.ReactNode;
      onSelect: () => void;
    }> = [
      {
        id: "toggle-sidebar",
        label: t("cmd.action.toggleSidebar"),
        keywords: "sidebar panel layout barra lateral ctrl+b",
        shortcut: "Ctrl+B",
        icon: <PanelLeft className="size-4 text-muted-foreground" />,
        onSelect: () => {
          toggleSidebar();
          close();
        },
      },
      {
        id: "toggle-chat",
        label: t("cmd.action.toggleChat"),
        keywords: "chat ai agent opencode painel ia ctrl+j",
        shortcut: "Ctrl+J",
        icon: <Bot className="size-4 text-emerald-600 dark:text-emerald-400" />,
        onSelect: () => {
          toggleChat();
          close();
        },
      },
      ...(activeSave
        ? [
            {
              id: "import-save",
              label: t("cmd.action.importSave"),
              keywords: "import update save snapshot refresh importar atualizar gravação",
              icon: <Download className="size-4 text-amber-600 dark:text-amber-400" />,
              onSelect: () => {
                void startImport(activeSave.path);
                close();
              },
            },
          ]
        : []),
      {
        id: "new-chat",
        label: t("cmd.action.newChat"),
        keywords: "new chat conversation ai nova conversa ia",
        icon: <Plus className="size-4 text-emerald-600 dark:text-emerald-400" />,
        onSelect: () => {
          setChatOpen(true);
          void newConversation(activeSave?.careerKey ?? null);
          close();
        },
      },
      {
        id: "toggle-theme",
        label: t("cmd.action.toggleTheme"),
        keywords: "theme dark light mode tema escuro claro",
        icon: <SunMoon className="size-4 text-sky-600 dark:text-sky-400" />,
        onSelect: () => {
          void updatePreferences({
            theme: preferences.theme === "light" ? "dark" : "light",
          });
          close();
        },
      },
      {
        id: "toggle-lang",
        label: t("cmd.action.toggleLang"),
        keywords: "language idioma english portuguese en pt",
        icon: <Languages className="size-4 text-sky-600 dark:text-sky-400" />,
        onSelect: () => {
          void updatePreferences({ language: lang === "en" ? "pt" : "en" });
          close();
        },
      },
    ];
    return actions.filter((a) => hit(a.label, a.keywords, a.shortcut));
  }, [
    activeSave,
    close,
    hit,
    lang,
    newConversation,
    preferences.theme,
    setChatOpen,
    startImport,
    t,
    toggleChat,
    toggleSidebar,
    updatePreferences,
  ]);

  const visibleAiPrompts = React.useMemo(() => {
    const prompts = [
      {
        id: "ai-squad-weaknesses",
        label:
          lang === "pt"
            ? "Analisar pontos fracos do plantel"
            : "Analyze squad weaknesses",
        prompt:
          lang === "pt"
            ? "Analisa os pontos fracos do meu plantel atual e sugere 3 prioridades de reforço."
            : "Analyze my current squad weaknesses and suggest 3 signing priorities.",
        keywords: "ai opencode squad tactics signings weaknesses plantel reforços tática",
      },
      {
        id: "ai-wonderkids",
        label:
          lang === "pt"
            ? "Procurar wonderkids sub-21"
            : "Find U-21 wonderkids",
        prompt:
          lang === "pt"
            ? "Encontra wonderkids sub-21 com PA elevada que encaixem no nosso orçamento."
            : "Find U-21 wonderkids with high PA that fit our transfer budget.",
        keywords: "ai opencode wonderkids youth pa scouting u21 sub-21 jovens",
      },
    ];
    return prompts.filter((p) => hit(p.label, p.prompt, p.keywords));
  }, [hit, lang]);

  const hasCurrentRemote = Boolean(remoteResults && remoteResults.query === trimmedQuery);

  const visiblePlayers = React.useMemo(() => {
    if (trimmedQuery.length >= 2 && activeSnapshotId != null && hasCurrentRemote) {
      return remoteResults!.players.slice(0, 10);
    }
    return quickPlayers
      .filter((pl) => hit(pl.name, pl.clubName, pl.position, pl.nationality))
      .slice(0, 10);
  }, [trimmedQuery.length, activeSnapshotId, hasCurrentRemote, remoteResults, quickPlayers, hit]);

  const visibleClubs = React.useMemo(() => {
    if (trimmedQuery.length >= 2 && activeSnapshotId != null && hasCurrentRemote) {
      return remoteResults!.clubs.slice(0, 8);
    }
    return quickClubs
      .filter((cl) => hit(cl.name, cl.shortName, cl.nation))
      .slice(0, 8);
  }, [trimmedQuery.length, activeSnapshotId, hasCurrentRemote, remoteResults, quickClubs, hit]);

  const visibleStaff = React.useMemo(() => {
    if (trimmedQuery.length >= 2 && activeSnapshotId != null && hasCurrentRemote) {
      return remoteResults!.staff.slice(0, 8);
    }
    return quickStaff
      .filter((st) => hit(st.name, st.clubName, st.job, st.nationality))
      .slice(0, 8);
  }, [trimmedQuery.length, activeSnapshotId, hasCurrentRemote, remoteResults, quickStaff, hit]);

  const visibleManageTools = React.useMemo(() => {
    const list = q
      ? manageTools.filter((tool) => hit(tool.title, tool.name, tool.category))
      : manageTools;
    return list.slice(0, 40);
  }, [manageTools, q, hit]);

  const sections: Array<{ key: string; node: React.ReactNode }> = [];

  if (visibleNavItems.length > 0) {
    sections.push({
      key: "views",
      node: (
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
                <Icon className="size-4 text-emerald-600 dark:text-emerald-400" />
                <span>{t(item.labelKey)}</span>
                {item.shortcut && <CommandShortcut>{item.shortcut}</CommandShortcut>}
              </CommandItem>
            );
          })}
        </CommandGroup>
      ),
    });
  }

  if (visibleActions.length > 0) {
    sections.push({
      key: "actions",
      node: (
        <CommandGroup heading={t("cmd.group.actions")}>
          {visibleActions.map((action) => (
            <CommandItem
              key={action.id}
              value={`action ${action.label} ${action.id}`}
              onSelect={action.onSelect}
            >
              {action.icon}
              <span>{action.label}</span>
              {action.shortcut && <CommandShortcut>{action.shortcut}</CommandShortcut>}
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  if (visibleAiPrompts.length > 0) {
    sections.push({
      key: "chat",
      node: (
        <CommandGroup heading={t("cmd.group.chat")}>
          {visibleAiPrompts.map((item) => (
            <CommandItem
              key={item.id}
              value={`ai ${item.label} ${item.id}`}
              onSelect={() => runAiPrompt(item.prompt)}
            >
              <Sparkles className="size-4 text-emerald-600 dark:text-emerald-400" />
              <span>{item.label}</span>
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  if (visiblePlayers.length > 0) {
    sections.push({
      key: "players",
      node: (
        <CommandGroup heading={t("cmd.group.players")}>
          {visiblePlayers.map((p) => (
            <CommandItem
              key={p.uid}
              value={`player ${p.uid} ${p.name} ${p.clubName} ${p.position}`}
              onSelect={() => {
                setView("players");
                openPlayerDrawer(p.uid);
                close();
              }}
            >
              <User className="size-4 text-sky-600 dark:text-sky-400" />
              <span className="truncate">{p.name}</span>
              <span className="ml-auto shrink-0 text-[11px] tabular-nums text-muted-foreground">
                {p.position} · {p.clubName}
              </span>
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  if (visibleClubs.length > 0) {
    sections.push({
      key: "clubs",
      node: (
        <CommandGroup heading={t("cmd.group.clubs")}>
          {visibleClubs.map((c) => (
            <CommandItem
              key={c.uid}
              value={`club ${c.uid} ${c.name} ${c.nation}`}
              onSelect={() => {
                setView("clubs");
                openClubDrawer(c.uid);
                close();
              }}
            >
              <Building2 className="size-4 text-amber-600 dark:text-amber-400" />
              <span className="truncate">{c.name}</span>
              <span className="ml-auto shrink-0 text-[11px] text-muted-foreground">
                {c.nation}
              </span>
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  if (visibleStaff.length > 0) {
    sections.push({
      key: "staff",
      node: (
        <CommandGroup heading={t("view.staff")}>
          {visibleStaff.map((s) => (
            <CommandItem
              key={s.uid}
              value={`staff ${s.uid} ${s.name} ${s.clubName} ${s.job}`}
              onSelect={() => {
                setView("staff");
                openStaffDrawer(s.uid);
                close();
              }}
            >
              <UserCheck className="size-4 text-violet-600 dark:text-violet-400" />
              <span className="truncate">{s.name}</span>
              <span className="ml-auto shrink-0 text-[11px] text-muted-foreground">
                {s.job}
                {s.clubName ? ` · ${s.clubName}` : ""}
              </span>
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  if (visibleManageTools.length > 0) {
    sections.push({
      key: "manage",
      node: (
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
              <SlidersHorizontal className="size-4 text-emerald-600 dark:text-emerald-400" />
              <span className="truncate">{tool.title}</span>
              <span className="ml-auto shrink-0 font-mono text-[10px] text-muted-foreground">
                {tool.category}
              </span>
            </CommandItem>
          ))}
        </CommandGroup>
      ),
    });
  }

  return (
    <CommandDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          setQuery("");
          setRemoteResults(null);
          setSearching(false);
        }
        setOpen(next);
      }}
      className="top-[18vh] max-w-xl sm:max-w-xl"
    >
      <Command shouldFilter={false} className="border border-border bg-[var(--bg-elevated)]">
        <CommandInput
          value={query}
          onValueChange={setQuery}
          placeholder={t("cmd.placeholder")}
        />
        <CommandList className="max-h-96">
          {searching && (
            <div className="flex items-center justify-center gap-2 py-2.5 text-xs text-muted-foreground">
              <Loader2 className="size-3.5 animate-spin text-emerald-600 dark:text-emerald-400" />
              <span>{lang === "pt" ? "A pesquisar na base de dados..." : "Searching database..."}</span>
            </div>
          )}

          {!searching && <CommandEmpty>{t("cmd.empty")}</CommandEmpty>}

          {sections.map((section, idx) => (
            <React.Fragment key={section.key}>
              {idx > 0 && <CommandSeparator />}
              {section.node}
            </React.Fragment>
          ))}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
