import { create } from "zustand";
import { toast } from "sonner";
import {
  ipc,
  onChatEvent,
  type ChatAgentId,
  type ChatAgentStatusDto,
  type ChatAuthMethodDto,
  type ChatCommandDto,
  type ChatConfigOptionDto,
  type ChatContextPayload,
  type ChatConversationSummaryDto,
  type ChatEntryDto,
  type ChatPreferencesDto,
  type ChatSessionDto,
  type ChatStreamEvent,
  type ChatUsageDto,
} from "@/lib/ipc";
import type { ContextPillItem } from "@/components/ai";

const WIDTH_STORAGE_KEY = "scoutr.chat.width";
const RECENT_MODELS_KEY = "scoutr.chat.recentModels";

function loadStoredWidth(fallback: number): number {
  try {
    const raw = window.localStorage.getItem(WIDTH_STORAGE_KEY);
    const n = raw ? Number(raw) : NaN;
    if (Number.isFinite(n) && n >= 300 && n <= 720) return n;
  } catch {
    // ignore
  }
  return fallback;
}

function loadRecentModels(): string[] {
  try {
    const raw = window.localStorage.getItem(RECENT_MODELS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function saveRecentModels(list: string[]) {
  try {
    window.localStorage.setItem(RECENT_MODELS_KEY, JSON.stringify(list.slice(0, 6)));
  } catch {
    // ignore
  }
}

export interface ChatState {
  open: boolean;
  width: number;

  agents: ChatAgentStatusDto[];
  activeAgent: ChatAgentId;

  conversationId: string | null;
  title: string;
  sessionId: string | null;
  readOnly: boolean;
  proposalsEnabled: boolean;
  fogOfWar: boolean;

  configOptions: ChatConfigOptionDto[];
  recentModels: string[];
  availableCommands: string[];
  commandItems: ChatCommandDto[];
  resumed: boolean;
  authMethods: ChatAuthMethodDto[];
  loginHint: string | null;
  authenticating: boolean;

  entries: ChatEntryDto[];
  streaming: boolean;
  connecting: boolean;
  usage: ChatUsageDto;

  history: ChatConversationSummaryDto[];
  historyQuery: string;

  detachedContexts: string[];
  customContexts: ContextPillItem[];

  // Actions
  setOpen: (open: boolean) => void;
  toggleOpen: () => void;
  setWidth: (width: number) => void;

  initFromBootstrap: (agents: ChatAgentStatusDto[], chatPrefs: ChatPreferencesDto) => void;
  ensureSession: (careerKey?: string | null) => Promise<void>;
  switchAgent: (agent: ChatAgentId, careerKey?: string | null) => Promise<void>;
  sendMessage: (text: string, context: ChatContextPayload) => Promise<void>;
  cancelTurn: () => Promise<void>;
  setConfigOption: (optionId: string, valueId: string) => Promise<void>;
  answerPermission: (requestId: string, optionId: string) => Promise<void>;
  authenticate: (methodId: string) => Promise<void>;

  newConversation: (careerKey?: string | null) => Promise<void>;
  loadHistory: (careerKey?: string | null) => Promise<void>;
  openConversation: (conversationId: string) => Promise<void>;
  deleteConversation: (conversationId: string) => Promise<void>;
  setHistoryQuery: (query: string) => void;

  detachContext: (id: string) => void;
  attachContext: (pill: ContextPillItem) => void;
  removeCustomContext: (id: string) => void;
  resetDetachedContexts: () => void;

  applySession: (session: ChatSessionDto) => void;
  handleStreamEvent: (ev: ChatStreamEvent) => void;
  exportMarkdown: () => string;
}

let chatListenerBound = false;

export const useChatStore = create<ChatState>((set, get) => ({
  open: true,
  width: loadStoredWidth(420),

  agents: [],
  activeAgent: "opencode",

  conversationId: null,
  title: "OpenCode",
  sessionId: null,
  readOnly: true,
  proposalsEnabled: true,
  fogOfWar: false,

  configOptions: [],
  recentModels: loadRecentModels(),
  availableCommands: ["compact", "context", "usage"],
  commandItems: [],
  resumed: false,
  authMethods: [],
  loginHint: null,
  authenticating: false,

  entries: [],
  streaming: false,
  connecting: false,
  usage: { used: 0, size: 200_000 },

  history: [],
  historyQuery: "",

  detachedContexts: [],
  customContexts: [],

  setOpen: (open) => set({ open }),
  toggleOpen: () => set((s) => ({ open: !s.open })),
  setWidth: (width) => {
    const clamped = Math.round(Math.min(720, Math.max(300, width)));
    try {
      window.localStorage.setItem(WIDTH_STORAGE_KEY, String(clamped));
    } catch {
      // ignore
    }
    set({ width: clamped });
  },

  initFromBootstrap: (agents, chatPrefs) => {
    const requested = (chatPrefs.agent || "opencode") as ChatAgentId;
    const valid = agents.some((a) => a.id === requested) ? requested : "opencode";
    set({
      agents,
      activeAgent: valid,
      open: chatPrefs.open ?? true,
      width: loadStoredWidth(chatPrefs.width || 420),
      proposalsEnabled: chatPrefs.proposals ?? true,
    });

    if (!chatListenerBound) {
      chatListenerBound = true;
      void onChatEvent((ev) => {
        get().handleStreamEvent(ev);
      });
    }
  },

  applySession: (session) => {
    set({
      conversationId: session.conversationId,
      title: session.title,
      activeAgent: session.agent,
      sessionId: session.sessionId,
      readOnly: session.readOnly,
      proposalsEnabled: session.proposalsEnabled,
      fogOfWar: session.fogOfWar,
      configOptions: session.configOptions,
      availableCommands: session.availableCommands,
      commandItems: session.commandItems ?? [],
      resumed: Boolean(session.resumed),
      authMethods: session.authMethods ?? [],
      loginHint: session.loginHint ?? null,
      entries: session.entries,
      usage: session.usage,
      connecting: false,
      streaming: false,
    });
  },

  ensureSession: async (careerKey) => {
    if (get().conversationId || get().connecting) return;
    set({ connecting: true });
    try {
      const [session, history] = await Promise.all([
        ipc.chatSessionStart(get().activeAgent, careerKey),
        ipc.chatHistoryList(careerKey),
      ]);
      get().applySession(session);
      set({ history });
    } catch (err) {
      set({ connecting: false });
      toast.error(`Failed to start chat agent: ${String(err)}`);
    }
  },

  switchAgent: async (agent, careerKey) => {
    if (get().streaming && get().conversationId) {
      await get().cancelTurn();
    }
    set({ activeAgent: agent, connecting: true });
    try {
      const session = await ipc.chatSessionStart(agent, careerKey);
      get().applySession(session);
      void get().loadHistory(careerKey);
    } catch (err) {
      set({ connecting: false });
      toast.error(`Could not switch agent to ${agent}: ${String(err)}`);
    }
  },

  sendMessage: async (text, context) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    if (!get().conversationId) {
      await get().ensureSession(null);
    }
    const convId = get().conversationId;
    if (!convId) return;

    set({ streaming: true });
    try {
      await ipc.chatSend(convId, trimmed, context);
    } catch (err) {
      set({ streaming: false });
      set((s) => ({
        entries: [
          ...s.entries,
          { id: `err-${Date.now()}`, kind: "error", text: String(err) },
        ],
      }));
    }
  },

  cancelTurn: async () => {
    const convId = get().conversationId;
    if (!convId) return;
    try {
      await ipc.chatCancel(convId);
    } finally {
      set({ streaming: false });
    }
  },

  setConfigOption: async (optionId, valueId) => {
    const convId = get().conversationId;
    // Optimistically update UI immediately
    set((s) => {
      const nextOpts = s.configOptions.map((o) =>
        o.id === optionId ? { ...o, currentValue: valueId } : o
      );
      let nextRecent = s.recentModels;
      const opt = s.configOptions.find((o) => o.id === optionId);
      if (opt?.category === "model") {
        nextRecent = [valueId, ...s.recentModels.filter((id) => id !== valueId)].slice(0, 6);
        saveRecentModels(nextRecent);
      }
      return { configOptions: nextOpts, recentModels: nextRecent };
    });

    if (!convId) return;
    try {
      const res = await ipc.chatSetOption(convId, optionId, valueId);
      if (res.configOptions) {
        set({ configOptions: res.configOptions });
      }
    } catch (err) {
      toast.error(`Failed to update ${optionId}: ${String(err)}`);
    }
  },

  answerPermission: async (requestId, optionId) => {
    const convId = get().conversationId;
    if (!convId) return;
    set((s) => ({
      entries: s.entries.map((entry) => {
        if (entry.kind !== "permission" || entry.permission.requestId !== requestId) {
          return entry;
        }
        const chosen = entry.permission.options.find((o) => o.id === optionId);
        return {
          ...entry,
          permission: {
            ...entry.permission,
            answer: chosen
              ? {
                  name: chosen.name,
                  allowed:
                    chosen.kind === "allow_once" || chosen.kind === "allow_always",
                }
              : "cancelled",
          },
        };
      }),
    }));
    try {
      await ipc.chatAnswerPermission(convId, requestId, optionId);
    } catch (err) {
      toast.error(`Permission response failed: ${String(err)}`);
    }
  },

  authenticate: async (methodId) => {
    if (get().authenticating) return;
    set({ authenticating: true });
    try {
      await ipc.chatAuthenticate(methodId);
      set({ authMethods: [], loginHint: null, authenticating: false, connecting: true });
      toast.success("Authentication initiated — reconnecting session...");
    } catch (err) {
      set({ authenticating: false });
      toast.error(`Authentication failed: ${String(err)}`);
    }
  },

  newConversation: async (careerKey) => {
    if (get().streaming && get().conversationId) {
      await get().cancelTurn();
    }
    set({ connecting: true });
    try {
      const session = await ipc.chatNewConversation(get().activeAgent, careerKey);
      get().applySession(session);
      void get().loadHistory(careerKey);
    } catch (err) {
      set({ connecting: false });
      toast.error(`Could not create conversation: ${String(err)}`);
    }
  },

  loadHistory: async (careerKey) => {
    try {
      const history = await ipc.chatHistoryList(careerKey);
      set({ history });
    } catch {
      // Non-fatal
    }
  },

  openConversation: async (conversationId) => {
    set({ connecting: true });
    try {
      const session = await ipc.chatConversationOpen(conversationId);
      get().applySession(session);
    } catch (err) {
      set({ connecting: false });
      toast.error(`Could not open conversation: ${String(err)}`);
    }
  },

  deleteConversation: async (conversationId) => {
    try {
      await ipc.chatConversationDelete(conversationId);
      set((s) => ({
        history: s.history.filter((h) => h.id !== conversationId),
      }));
      if (get().conversationId === conversationId) {
        await get().newConversation(null);
      }
    } catch (err) {
      toast.error(`Delete failed: ${String(err)}`);
    }
  },

  setHistoryQuery: (query) => set({ historyQuery: query }),

  detachContext: (id) =>
    set((s) => ({
      detachedContexts: s.detachedContexts.includes(id)
        ? s.detachedContexts
        : [...s.detachedContexts, id],
    })),

  attachContext: (pill) =>
    set((s) => ({
      detachedContexts: s.detachedContexts.filter((x) => x !== pill.id),
      customContexts: s.customContexts.some((c) => c.id === pill.id)
        ? s.customContexts
        : [...s.customContexts, pill],
    })),

  removeCustomContext: (id) =>
    set((s) => ({
      customContexts: s.customContexts.filter((c) => c.id !== id),
    })),

  resetDetachedContexts: () => set({ detachedContexts: [] }),

  handleStreamEvent: (ev) => {
    switch (ev.type) {
      case "session_ready":
        get().applySession(ev.session);
        break;
      case "config_options":
        set({ configOptions: ev.options });
        break;
      case "entry_upsert":
        set((s) => {
          const idx = s.entries.findIndex((e) => e.id === ev.entry.id);
          if (idx >= 0) {
            const next = s.entries.slice();
            next[idx] = ev.entry;
            return { entries: next };
          }
          return { entries: [...s.entries, ev.entry] };
        });
        break;
      case "text_delta":
        set((s) => {
          const idx = s.entries.findIndex((e) => e.id === ev.entryId);
          if (idx >= 0) {
            const target = s.entries[idx];
            if (target.kind === ev.kind) {
              const next = s.entries.slice();
              next[idx] = { ...target, text: target.text + ev.delta, streaming: true };
              return { entries: next };
            }
          }
          return {
            entries: [
              ...s.entries,
              { id: ev.entryId, kind: ev.kind, text: ev.delta, streaming: true },
            ],
          };
        });
        break;
      case "tool_update":
        set((s) => {
          const idx = s.entries.findIndex((e) => e.id === ev.entryId);
          if (idx >= 0 && s.entries[idx].kind === "tools") {
            const group = s.entries[idx];
            if (group.kind === "tools") {
              const nextCalls = group.calls.some((c) => c.id === ev.call.id)
                ? group.calls.map((c) => (c.id === ev.call.id ? ev.call : c))
                : [...group.calls, ev.call];
              const next = s.entries.slice();
              next[idx] = { ...group, calls: nextCalls };
              return { entries: next };
            }
          }
          return {
            entries: [...s.entries, { id: ev.entryId, kind: "tools", calls: [ev.call] }],
          };
        });
        break;
      case "commands":
        set({
          commandItems: ev.commands,
          availableCommands: ev.commands.map((c) => c.name),
        });
        break;
      case "status":
        if (ev.status === "starting") {
          set({ connecting: true });
        } else if (ev.status === "ready") {
          set({
            connecting: false,
            streaming: false,
            resumed: Boolean(ev.resumed),
            authMethods: [],
            loginHint: null,
          });
        } else if (ev.status === "answering") {
          set({ connecting: false, streaming: true });
        } else if (ev.status === "no_login") {
          set((s) => ({
            connecting: false,
            streaming: false,
            authMethods: ev.authMethods ?? s.authMethods,
            loginHint: ev.loginHint ?? ev.error ?? s.loginHint,
          }));
        } else if (ev.status === "failed") {
          set((s) => ({
            connecting: false,
            streaming: false,
            entries: ev.error
              ? [...s.entries, { id: `status-err-${Date.now()}`, kind: "error", text: ev.error }]
              : s.entries,
          }));
        } else if (ev.status === "off") {
          set({ connecting: false, streaming: false });
        }
        break;
      case "usage":
        set({ usage: ev.usage });
        break;
      case "turn_end":
        set((s) => ({
          connecting: false,
          streaming: false,
          entries: ev.error
            ? [...s.entries, { id: `end-err-${Date.now()}`, kind: "error", text: ev.error }]
            : s.entries.map((e) =>
                e.kind === "answer" || e.kind === "thought"
                  ? { ...e, streaming: false }
                  : e
              ),
        }));
        void get().loadHistory(null);
        break;
    }
  },

  exportMarkdown: () => {
    const { title, activeAgent, entries } = get();
    const lines: string[] = [`# ${title || "Scoutr AI Conversation"}`, `Agent: ${activeAgent}`, ""];
    for (const entry of entries) {
      if (entry.kind === "question") {
        lines.push(`## User\n\n${entry.text}\n`);
      } else if (entry.kind === "answer") {
        lines.push(`## Assistant\n\n${entry.text}\n`);
      } else if (entry.kind === "proposal") {
        lines.push(
          `> **Proposed Action** (\`${entry.proposal.tool}\`): ${entry.proposal.summary}\n`
        );
      }
    }
    return lines.join("\n");
  },
}));
