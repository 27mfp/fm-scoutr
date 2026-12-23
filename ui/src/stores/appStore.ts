import { create } from "zustand";
import { toast } from "sonner";
import {
  ipc,
  onImportProgress,
  type CareerGroupDto,
  type ClubRowDto,
  type ImportProgressEvent,
  type ManageLiveProbeDto,
  type ManageToolDto,
  type PlayerRowDto,
  type PreferencesDto,
  type SaveItemDto,
  type SnapshotSummaryDto,
  type StaffRowDto,
  type ViewId,
} from "@/lib/ipc";
import { t, type Language, type MessageKey } from "@/lib/i18n";
import { applyTheme, applyUiScale, subscribeSystemTheme } from "@/lib/theme";
import { useChatStore } from "@/stores/chatStore";

const DEFAULT_PREFERENCES: PreferencesDto = {
  dateStyle: "european",
  timeStyle: "twenty_four",
  zone: "local",
  seconds: false,
  importTime: "relative",
  autoImport: false,
  currencyCode: "€",
  moneyScale: 1.0,
  wagePeriod: "weekly",
  theme: "dark",
  uiScale: 1.0,
  bridgeAddr: "",
  fogOfWar: false,
  language: "en",
  autoPollLive: true,
  playerColumns: ["nationality", "value", "wage"],
  graphicsFolders: [],
  chat: {
    agent: "opencode",
    customCommand: "",
    open: true,
    width: 420,
    proposals: true,
    claudeLogin: "subscription",
    piLocal: false,
    choices: {},
  },
};

export interface PendingManagePrefill {
  tool: string;
  args: Record<string, unknown>;
}

export interface AppState {
  bootstrapped: boolean;
  bootstrapping: boolean;
  appVersion: string;
  catalogPath: string;
  snapshotCount: number;

  activeView: ViewId;
  saves: SaveItemDto[];
  careers: CareerGroupDto[];
  snapshots: SnapshotSummaryDto[];
  activeSavePath: string | null;
  activeSnapshotId: number | null;
  activeSquadClubUid: number | null;
  importProgress: ImportProgressEvent | null;

  liveStatus: ManageLiveProbeDto | null;
  preferences: PreferencesDto;

  sidebarOpen: boolean;
  commandPaletteOpen: boolean;

  activePlayerUid: number | null;
  activeClubUid: number | null;
  activeStaffUid: number | null;
  playersClubFilter: string | null;
  pendingManagePrefill: PendingManagePrefill | null;

  quickPlayers: PlayerRowDto[];
  quickClubs: ClubRowDto[];
  quickStaff: StaffRowDto[];
  manageTools: ManageToolDto[];

  bootstrap: () => Promise<void>;
  setView: (view: ViewId) => void;
  selectSave: (savePath: string) => void;
  refreshSaves: () => Promise<void>;
  chooseSaveFolder: () => Promise<void>;
  startImport: (savePath?: string) => Promise<void>;
  probeLive: () => Promise<void>;
  updatePreferences: (patch: Partial<PreferencesDto>) => Promise<void>;
  setSidebarOpen: (open: boolean) => void;
  toggleSidebar: () => void;
  setCommandPaletteOpen: (open: boolean) => void;

  openPlayerDrawer: (uid: number) => void;
  openClubDrawer: (uid: number) => void;
  openStaffDrawer: (uid: number) => void;
  closeAllDrawers: () => void;

  filterPlayersByClub: (clubName: string | null) => void;
  openClubSquad: (clubUid: number | null) => void;
  openManageProposal: (tool: string, args: Record<string, unknown>) => void;
  clearManagePrefill: () => void;
  refreshQuickIndex: (snapshotId: number) => Promise<void>;
}

let liveIntervalId: number | null = null;
let saveWatchIntervalId: number | null = null;
let systemThemeUnsub: (() => void) | null = null;
let visibilityBound = false;
let importListenerBound = false;

export const useAppStore = create<AppState>((set, get) => ({
  bootstrapped: false,
  bootstrapping: false,
  appVersion: "0.9.0",
  catalogPath: "",
  snapshotCount: 0,

  activeView: "home",
  saves: [],
  careers: [],
  snapshots: [],
  activeSavePath: null,
  activeSnapshotId: null,
  activeSquadClubUid: null,
  importProgress: null,

  liveStatus: null,
  preferences: DEFAULT_PREFERENCES,

  sidebarOpen: true,
  commandPaletteOpen: false,

  activePlayerUid: null,
  activeClubUid: null,
  activeStaffUid: null,
  playersClubFilter: null,
  pendingManagePrefill: null,

  quickPlayers: [],
  quickClubs: [],
  quickStaff: [],
  manageTools: [],

  bootstrap: async () => {
    if (get().bootstrapping || get().bootstrapped) return;
    set({ bootstrapping: true });
    try {
      const data = await ipc.appBootstrap();
      applyTheme(data.preferences.theme);
      applyUiScale(data.preferences.uiScale);

      set({
        bootstrapped: true,
        bootstrapping: false,
        appVersion: data.appVersion,
        catalogPath: data.catalogPath,
        snapshotCount: data.snapshotCount,
        preferences: data.preferences,
        saves: data.saves,
        careers: data.careers,
        snapshots: data.snapshots ?? [],
        activeSavePath: data.activeSavePath,
        activeSnapshotId: data.activeSnapshotId,
        liveStatus: data.liveStatus,
      });

      if (!systemThemeUnsub) {
        systemThemeUnsub = subscribeSystemTheme(() => {
          if (get().preferences.theme === "system") {
            applyTheme("system");
          }
        });
      }

      if (saveWatchIntervalId == null) {
        saveWatchIntervalId = window.setInterval(() => {
          if (typeof document !== "undefined" && document.visibilityState === "hidden") return;
          const st = get();
          if (!st.preferences.autoImport || st.importProgress != null) return;
          void st.refreshSaves().then(() => {
            const cur = get();
            if (!cur.preferences.autoImport || cur.importProgress != null) return;
            const active = cur.saves.find((s) => s.path === cur.activeSavePath);
            if (active && active.isStale) {
              void cur.startImport(active.path);
            }
          });
        }, 4000);
      }

      const chatStore = useChatStore.getState();
      chatStore.initFromBootstrap(data.chatAgents, data.preferences.chat);
      const activeSave = data.saves.find((s) => s.path === data.activeSavePath);
      // Lazy spawn per ADR 0016: load history now, only start the ACP agent on first prompt/switch.
      void chatStore.loadHistory(activeSave?.careerKey ?? null);

      // Defer non-critical background probes & quick-index warmup so Home renders immediately and startup RSS stays low.
      window.setTimeout(() => {
        void get().probeLive();
        ipc
          .chatAgentsStatus()
          .then((agents) => {
            if (agents.length > 0) {
              useChatStore.setState({ agents });
            }
          })
          .catch(() => {});
        ipc.manageCatalog().then((tools) => set({ manageTools: tools })).catch(() => {});
      }, 250);

      if (!importListenerBound) {
        importListenerBound = true;
        void onImportProgress((ev) => {
          set({ importProgress: ev });
          if (ev.stage === "done") {
            void get().refreshSaves();
            if (ev.snapshotId != null) {
              set({ activeSnapshotId: ev.snapshotId });
              void get().refreshQuickIndex(ev.snapshotId);
            }
            window.setTimeout(() => {
              if (get().importProgress?.stage === "done") {
                set({ importProgress: null });
              }
            }, 1400);
          } else if (ev.stage === "error") {
            toast.error(ev.message ?? "Import failed");
            set({ importProgress: null });
          }
        });
      }

      const startPolling = () => {
        if (liveIntervalId != null) return;
        liveIntervalId = window.setInterval(() => {
          if (
            typeof document !== "undefined" &&
            document.visibilityState === "hidden"
          ) {
            return;
          }
          if (!get().preferences.autoPollLive) return;
          void get().probeLive();
        }, 4000);
      };

      startPolling();

      if (!visibilityBound && typeof document !== "undefined") {
        visibilityBound = true;
        document.addEventListener("visibilitychange", () => {
          if (document.visibilityState === "visible" && get().preferences.autoPollLive) {
            void get().probeLive();
          }
        });
      }
    } catch (err) {
      set({ bootstrapping: false, bootstrapped: true });
      toast.error(`Bootstrap failed: ${String(err)}`);
    }
  },

  setView: (view) => set({ activeView: view }),

  selectSave: (savePath) => {
    const prevSave = get().saves.find((s) => s.path === get().activeSavePath);
    const save = get().saves.find((s) => s.path === savePath);
    if (!save) return;
    const careerChanged = prevSave?.careerKey !== save.careerKey;
    set({
      activeSavePath: save.path,
      activeSnapshotId: save.snapshotId,
      activeSquadClubUid: null,
      activePlayerUid: null,
      activeClubUid: null,
      activeStaffUid: null,
    });
    if (save.snapshotId != null) {
      void get().refreshQuickIndex(save.snapshotId);
    }
    const chat = useChatStore.getState();
    if (careerChanged && (chat.entries.length > 0 || chat.conversationId != null)) {
      void chat.newConversation(save.careerKey);
    }
    void chat.loadHistory(save.careerKey);
  },

  refreshSaves: async () => {
    try {
      const res = await ipc.savesScan();
      const currentPath = get().activeSavePath;
      const stillExists = res.saves.find((s) => s.path === currentPath);
      const nextActive = stillExists ?? res.saves[0] ?? null;
      const prevSnapshotId = get().activeSnapshotId;
      const nextSnapshotId = nextActive?.snapshotId ?? null;
      set({
        saves: res.saves,
        careers: res.careers,
        activeSavePath: nextActive?.path ?? null,
        activeSnapshotId: nextSnapshotId,
      });
      if (nextSnapshotId != null && nextSnapshotId !== prevSnapshotId) {
        void get().refreshQuickIndex(nextSnapshotId);
      }
    } catch (err) {
      toast.error(`Could not scan saves: ${String(err)}`);
    }
  },

  chooseSaveFolder: async () => {
    try {
      const res = await ipc.savesChooseFolder();
      if (!res.folder) return;
      const nextActive = res.saves[0] ?? null;
      set({
        saves: res.saves,
        careers: res.careers,
        activeSavePath: nextActive?.path ?? get().activeSavePath,
        activeSnapshotId: nextActive?.snapshotId ?? get().activeSnapshotId,
      });
      toast.success(`Scanned ${res.folder}`);
    } catch (err) {
      toast.error(`Could not open folder: ${String(err)}`);
    }
  },

  startImport: async (savePath) => {
    const target = savePath ?? get().activeSavePath;
    if (!target) return;
    set({
      importProgress: {
        savePath: target,
        stage: "starting",
        completedTables: 0,
        totalTables: 1,
        percent: 5,
      },
    });
    try {
      await ipc.saveImportStart(target);
    } catch (err) {
      set({ importProgress: null });
      toast.error(`Import failed: ${String(err)}`);
    }
  },

  probeLive: async () => {
    try {
      const liveStatus = await ipc.manageLiveProbe();
      set({ liveStatus });
    } catch {
      set((s) => ({
        liveStatus: s.liveStatus
          ? { ...s.liveStatus, connected: false, probedAt: Date.now() }
          : null,
      }));
    }
  },

  updatePreferences: async (patch) => {
    const merged: PreferencesDto = {
      ...get().preferences,
      ...patch,
      chat: {
        ...get().preferences.chat,
        ...(patch.chat ?? {}),
      },
    };
    if (patch.theme) applyTheme(merged.theme);
    if (patch.uiScale != null) applyUiScale(merged.uiScale);
    set({ preferences: merged });
    try {
      const saved = await ipc.preferencesSave(merged);
      set({ preferences: saved });
    } catch (err) {
      toast.error(`Failed to save preferences: ${String(err)}`);
    }
  },

  setSidebarOpen: (open) => set({ sidebarOpen: open }),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setCommandPaletteOpen: (open) => {
    set({ commandPaletteOpen: open });
    if (open) {
      const st = get();
      if (st.activeSnapshotId != null && st.quickPlayers.length === 0) {
        void st.refreshQuickIndex(st.activeSnapshotId);
      }
    }
  },

  openPlayerDrawer: (uid) =>
    set({ activePlayerUid: uid, activeClubUid: null, activeStaffUid: null }),
  openClubDrawer: (uid) =>
    set({ activeClubUid: uid, activePlayerUid: null, activeStaffUid: null }),
  openStaffDrawer: (uid) =>
    set({ activeStaffUid: uid, activePlayerUid: null, activeClubUid: null }),
  closeAllDrawers: () =>
    set({ activePlayerUid: null, activeClubUid: null, activeStaffUid: null }),

  filterPlayersByClub: (clubName) =>
    set({
      playersClubFilter: clubName,
      activeView: "players",
      activePlayerUid: null,
    }),

  openClubSquad: (clubUid) =>
    set({
      activeSquadClubUid: clubUid,
      activeView: "squad",
      activeClubUid: null,
      activePlayerUid: null,
    }),

  openManageProposal: (tool, args) =>
    set({
      activeView: "manage",
      pendingManagePrefill: { tool, args },
    }),

  clearManagePrefill: () => set({ pendingManagePrefill: null }),

  refreshQuickIndex: async (snapshotId) => {
    try {
      const [playersRes, clubsRes, staffRes] = await Promise.all([
        ipc.playersQuery({ snapshotId, limit: 40, sortBy: "ca", sortDir: "desc" }),
        ipc.clubsQuery({ snapshotId, limit: 30, sortBy: "reputation", sortDir: "desc" }),
        ipc.staffQuery({ snapshotId, limit: 30, sortBy: "ca", sortDir: "desc" }),
      ]);
      set({
        quickPlayers: playersRes.rows,
        quickClubs: clubsRes.rows,
        quickStaff: staffRes.rows,
      });
    } catch {
      // Non-fatal
    }
  },
}));

export function useActiveSave(): SaveItemDto | null {
  return useAppStore((s) => {
    if (!s.activeSavePath) return null;
    return s.saves.find((item) => item.path === s.activeSavePath) ?? null;
  });
}

export function useLanguage(): Language {
  return useAppStore((s) => s.preferences.language);
}

export function useT() {
  const lang = useLanguage();
  return (key: MessageKey, vars?: Record<string, string | number>) => t(key, lang, vars);
}
