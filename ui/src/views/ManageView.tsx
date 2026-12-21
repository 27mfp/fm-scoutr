import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Copy,
  Eye,
  EyeOff,
  FastForward,
  FolderInput,
  History,
  Inbox,
  Loader2,
  Mail,
  MailOpen,
  Play,
  Radio,
  RefreshCw,
  Rocket,
  RotateCcw,
  Save,
  Search,
  Send,
  ShieldAlert,
  Sparkles,
  Wrench,
  X,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import {
  ipc,
  type ManageActionResultDto,
  type ManageToolDto,
  type ManageToolParamDto,
} from "@/lib/ipc";
import { formatRelativeTime } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useAppStore, useLanguage, useT } from "@/stores/appStore";

type DomainTabId =
  | "inbox"
  | "tactics"
  | "matchday"
  | "squad"
  | "transfers"
  | "recruitment"
  | "finances"
  | "savetools"
  | "all";

type AccessFilter = "all" | "read" | "write" | "live";

interface InboxMessageItem {
  id: string;
  subject: string;
  sender: string;
  date: string;
  body: string;
  unread: boolean;
  isDecision: boolean;
  raw: Record<string, unknown>;
}

interface InboxReplyOption {
  id: string;
  label: string;
  description?: string;
  payload: Record<string, unknown>;
}

interface RunHistoryItem {
  id: string;
  timestamp: number;
  result: ManageActionResultDto;
  args: Record<string, unknown>;
}

function classifyToolDomain(tool: ManageToolDto): Exclude<DomainTabId, "all"> {
  const hay = `${tool.category} ${tool.name} ${tool.title}`.toLowerCase();
  if (hay.includes("inbox") || hay.includes("mail") || hay.includes("news") || hay.includes("press")) {
    return "inbox";
  }
  if (hay.includes("tactic") || hay.includes("formation") || hay.includes("set_piece") || hay.includes("mentality")) {
    return "tactics";
  }
  if (hay.includes("match") || hay.includes("shout") || hay.includes("sub") || hay.includes("fixture") || hay.includes("opposition")) {
    return "matchday";
  }
  if (
    hay.includes("squad") ||
    hay.includes("train") ||
    hay.includes("player") ||
    hay.includes("injury") ||
    hay.includes("morale") ||
    hay.includes("lineup") ||
    hay.includes("captain")
  ) {
    return "squad";
  }
  if (hay.includes("transfer") || hay.includes("offer") || hay.includes("contract") || hay.includes("loan") || hay.includes("bid")) {
    return "transfers";
  }
  if (hay.includes("scout") || hay.includes("shortlist") || hay.includes("recruit") || hay.includes("staff") || hay.includes("assignment")) {
    return "recruitment";
  }
  if (hay.includes("financ") || hay.includes("budget") || hay.includes("wage") || hay.includes("sponsor") || hay.includes("board")) {
    return "finances";
  }
  return "savetools";
}

function parseInboxListPayload(payload: unknown): InboxMessageItem[] {
  let rawList: unknown[] = [];
  if (Array.isArray(payload)) {
    rawList = payload;
  } else if (payload && typeof payload === "object") {
    const rec = payload as Record<string, unknown>;
    const candidate = rec.messages ?? rec.items ?? rec.inbox ?? rec.rows ?? rec.data;
    if (Array.isArray(candidate)) rawList = candidate;
  }

  return rawList
    .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === "object"))
    .map((m, i) => ({
      id: String(m.id ?? m.message_id ?? m.uid ?? `msg-${i}`),
      subject: String(m.subject ?? m.title ?? m.headline ?? `Message #${i + 1}`),
      sender: String(m.sender ?? m.from ?? m.author ?? "Club Staff"),
      date: String(m.date ?? m.game_date ?? m.sent_at ?? ""),
      body: String(m.body ?? m.content ?? m.text ?? m.preview ?? ""),
      unread: Boolean(m.unread ?? m.is_unread ?? (m.read === false)),
      isDecision: Boolean(
        m.requires_response ??
          m.needs_decision ??
          m.is_decision ??
          m.blocker ??
          m.must_respond
      ),
      raw: m,
    }));
}

function parseInboxOptionsPayload(payload: unknown): InboxReplyOption[] {
  let rawList: unknown[] = [];
  if (Array.isArray(payload)) {
    rawList = payload;
  } else if (payload && typeof payload === "object") {
    const rec = payload as Record<string, unknown>;
    const candidate = rec.options ?? rec.actions ?? rec.responses ?? rec.buttons ?? rec.items;
    if (Array.isArray(candidate)) rawList = candidate;
  }

  return rawList.map((item, i) => {
    if (typeof item === "string") {
      return { id: String(i), label: item, payload: { option_index: i, option: item } };
    }
    const obj = (item && typeof item === "object" ? item : {}) as Record<string, unknown>;
    return {
      id: String(obj.id ?? obj.option_id ?? obj.index ?? i),
      label: String(obj.label ?? obj.text ?? obj.title ?? obj.name ?? `Option ${i + 1}`),
      description: obj.description ? String(obj.description) : undefined,
      payload: obj,
    };
  });
}

function initFormValues(
  tool: ManageToolDto,
  prefill?: Record<string, unknown>
): Record<string, string | boolean> {
  const out: Record<string, string | boolean> = {};
  for (const p of tool.params) {
    const src = prefill && p.name in prefill ? prefill[p.name] : p.defaultValue;
    if (p.type === "boolean") {
      out[p.name] = Boolean(src ?? false);
    } else if (p.type === "json") {
      out[p.name] =
        src !== undefined
          ? typeof src === "string"
            ? src
            : JSON.stringify(src, null, 2)
          : "{}";
    } else if (src !== undefined && src !== null) {
      out[p.name] = String(src);
    } else {
      out[p.name] = "";
    }
  }
  return out;
}

export default function ManageView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const liveStatus = useAppStore((s) => s.liveStatus);
  const preferences = useAppStore((s) => s.preferences);
  const storeManageTools = useAppStore((s) => s.manageTools);
  const pendingManagePrefill = useAppStore((s) => s.pendingManagePrefill);
  const clearManagePrefill = useAppStore((s) => s.clearManagePrefill);
  const probeLive = useAppStore((s) => s.probeLive);
  const updatePreferences = useAppStore((s) => s.updatePreferences);

  const [tools, setTools] = React.useState<ManageToolDto[]>(storeManageTools);
  const [toolsLoading, setToolsLoading] = React.useState(false);
  const [probing, setProbing] = React.useState(false);
  const [quickRunning, setQuickRunning] = React.useState<string | null>(null);

  const [domainTab, setDomainTab] = React.useState<DomainTabId>("all");
  const [toolSearch, setToolSearch] = React.useState("");
  const [accessFilter, setAccessFilter] = React.useState<AccessFilter>("all");

  // Workbench state
  const [selectedToolName, setSelectedToolName] = React.useState<string | null>(null);
  const [formValues, setFormValues] = React.useState<Record<string, string | boolean>>({});
  const [extraArgsJson, setExtraArgsJson] = React.useState("");
  const [highlightedFromChat, setHighlightedFromChat] = React.useState<string | null>(null);
  const [runningAction, setRunningAction] = React.useState(false);
  const [lastResult, setLastResult] = React.useState<ManageActionResultDto | null>(null);
  const [runHistory, setRunHistory] = React.useState<RunHistoryItem[]>([]);

  // Inbox Split-Pane state
  const [inboxLoading, setInboxLoading] = React.useState(false);
  const [inboxMessages, setInboxMessages] = React.useState<InboxMessageItem[]>([]);
  const [inboxSearch, setInboxSearch] = React.useState("");
  const [inboxUnreadOnly, setInboxUnreadOnly] = React.useState(false);
  const [selectedInboxId, setSelectedInboxId] = React.useState<string | null>(null);
  const [inboxOptions, setInboxOptions] = React.useState<InboxReplyOption[]>([]);
  const [inboxOptionsLoading, setInboxOptionsLoading] = React.useState(false);
  const [selectedReplyOption, setSelectedReplyOption] = React.useState<InboxReplyOption | null>(null);
  const [inboxPreviewResult, setInboxPreviewResult] = React.useState<ManageActionResultDto | null>(null);
  const [inboxResponding, setInboxResponding] = React.useState(false);
  const [inboxRawHint, setInboxRawHint] = React.useState<string | null>(null);

  const toolsListRef = React.useRef<HTMLDivElement>(null);

  // Load full catalog
  React.useEffect(() => {
    let cancelled = false;
    setToolsLoading(true);
    ipc
      .manageCatalog()
      .then((list) => {
        if (!cancelled) {
          setTools(list);
          setSelectedToolName((prev) => prev ?? list[0]?.name ?? null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          toast.error(`${L("Failed to load manage catalog", "Erro ao carregar catálogo de ações")}: ${String(err)}`);
        }
      })
      .finally(() => {
        if (!cancelled) setToolsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // CRITICAL: Watch pendingManagePrefill from OpenCode chat_propose cards
  React.useEffect(() => {
    if (!pendingManagePrefill) return;
    const { tool: toolName, args } = pendingManagePrefill;
    const existing = tools.find((item) => item.name === toolName);
    let targetTool = existing;

    if (!targetTool) {
      const inferredParams: ManageToolParamDto[] = Object.entries(args ?? {}).map(([k, v]) => ({
        name: k,
        type:
          typeof v === "boolean"
            ? "boolean"
            : typeof v === "number"
              ? "number"
              : typeof v === "object" && v !== null
                ? "json"
                : "string",
        required: false,
        description: L("Prefilled parameter from OpenCode proposal", "Parâmetro preenchido pelo OpenCode"),
        defaultValue: v,
      }));
      targetTool = {
        name: toolName,
        title: toolName.replace(/_/g, " "),
        category: "Proposal",
        description: L("Action proposed by OpenCode AI assistant.", "Ação proposta pelo assistente OpenCode."),
        mutating: true,
        requiresLive: true,
        params: inferredParams,
      };
      setTools((prev) => (prev.some((x) => x.name === toolName) ? prev : [targetTool!, ...prev]));
    }

    setDomainTab("all");
    setToolSearch("");
    setAccessFilter("all");
    setSelectedToolName(targetTool.name);
    setFormValues(initFormValues(targetTool, args));

    // Preserve any extra keys not in tool.params
    const knownKeys = new Set(targetTool.params.map((p) => p.name));
    const extras: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(args ?? {})) {
      if (!knownKeys.has(k)) extras[k] = v;
    }
    setExtraArgsJson(Object.keys(extras).length > 0 ? JSON.stringify(extras, null, 2) : "");
    setHighlightedFromChat(targetTool.name);
    setLastResult(null);
    clearManagePrefill();
    toast.info(
      isPt
        ? `Ação "${targetTool.name}" pré-preenchida a partir do OpenCode.`
        : `Prefilled "${targetTool.name}" from OpenCode proposal.`
    );
  }, [pendingManagePrefill, tools, clearManagePrefill, isPt]);

  const selectedTool = React.useMemo(
    () => tools.find((item) => item.name === selectedToolName) ?? null,
    [tools, selectedToolName]
  );

  // Sync form defaults when user manually selects a different tool
  const handleSelectTool = (tool: ManageToolDto) => {
    setSelectedToolName(tool.name);
    setFormValues(initFormValues(tool));
    setExtraArgsJson("");
    setHighlightedFromChat(null);
    setLastResult(null);
  };

  // Domain counts
  const domainCounts = React.useMemo(() => {
    const counts: Record<DomainTabId, number> = {
      inbox: 0,
      tactics: 0,
      matchday: 0,
      squad: 0,
      transfers: 0,
      recruitment: 0,
      finances: 0,
      savetools: 0,
      all: tools.length,
    };
    for (const item of tools) {
      counts[classifyToolDomain(item)]++;
    }
    return counts;
  }, [tools]);

  const filteredTools = React.useMemo(() => {
    const q = toolSearch.trim().toLowerCase();
    return tools.filter((item) => {
      if (domainTab !== "all" && classifyToolDomain(item) !== domainTab) return false;
      if (accessFilter === "read" && item.mutating) return false;
      if (accessFilter === "write" && !item.mutating) return false;
      if (accessFilter === "live" && !item.requiresLive) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.title.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [tools, domainTab, accessFilter, toolSearch]);

  const toolsVirtualizer = useVirtualizer({
    count: filteredTools.length,
    getScrollElement: () => toolsListRef.current,
    estimateSize: () => 68,
    overscan: 10,
  });

  const handleCheckState = async () => {
    setProbing(true);
    try {
      await probeLive();
    } finally {
      setProbing(false);
    }
  };

  const resolveCareerToolName = (fallback: string, keywords: string[]) => {
    const match = tools.find((item) =>
      keywords.some((kw) => item.name.toLowerCase() === kw || item.name.toLowerCase().includes(kw))
    );
    return match?.name ?? fallback;
  };

  const handleQuickCareerAction = async (
    key: string,
    fallbackTool: string,
    keywords: string[],
    label: string
  ) => {
    const toolName = resolveCareerToolName(fallbackTool, keywords);
    setQuickRunning(key);
    try {
      const res = await ipc.manageActionRun(toolName, {}, false);
      setLastResult(res);
      setRunHistory((prev) => [
        { id: `run-${Date.now()}`, timestamp: Date.now(), result: res, args: {} },
        ...prev.slice(0, 14),
      ]);
      if (res.ok) {
        toast.success(`${label}: ${res.summary}`);
        void probeLive();
      } else {
        toast.error(`${label}: ${res.error ?? res.summary}`);
      }
    } catch (err) {
      toast.error(`${label}: ${String(err)}`);
    } finally {
      setQuickRunning(null);
    }
  };

  const buildArgsPayload = (): { ok: true; args: Record<string, unknown> } | { ok: false; error: string } => {
    if (!selectedTool) return { ok: false, error: "No tool selected" };
    const args: Record<string, unknown> = {};

    for (const param of selectedTool.params) {
      const raw = formValues[param.name];
      if (param.type === "boolean") {
        args[param.name] = Boolean(raw);
        continue;
      }
      const str = typeof raw === "string" ? raw.trim() : "";
      if (str === "") {
        if (param.required) {
          return {
            ok: false,
            error: isPt
              ? `Campo obrigatório em falta: ${param.name}`
              : `Missing required parameter: ${param.name}`,
          };
        }
        continue;
      }
      if (param.type === "number") {
        const n = Number(str);
        if (Number.isNaN(n)) {
          return {
            ok: false,
            error: isPt ? `Número inválido em ${param.name}` : `Invalid number for ${param.name}`,
          };
        }
        args[param.name] = n;
      } else if (param.type === "json") {
        try {
          args[param.name] = JSON.parse(str);
        } catch (err) {
          return {
            ok: false,
            error: isPt
              ? `JSON inválido em ${param.name}: ${String(err)}`
              : `Invalid JSON for ${param.name}: ${String(err)}`,
          };
        }
      } else {
        args[param.name] = str;
      }
    }

    if (extraArgsJson.trim()) {
      try {
        const parsed = JSON.parse(extraArgsJson);
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
          Object.assign(args, parsed);
        }
      } catch (err) {
        return {
          ok: false,
          error: isPt ? `JSON extra inválido: ${String(err)}` : `Invalid extra JSON: ${String(err)}`,
        };
      }
    }

    return { ok: true, args };
  };

  const handleRunWorkbenchAction = async (preview: boolean) => {
    if (!selectedTool) return;
    const built = buildArgsPayload();
    if (!built.ok) {
      toast.error(built.error);
      return;
    }
    setRunningAction(true);
    try {
      const res = await ipc.manageActionRun(selectedTool.name, built.args, preview);
      setLastResult(res);
      setRunHistory((prev) => [
        { id: `run-${Date.now()}`, timestamp: Date.now(), result: res, args: built.args },
        ...prev.slice(0, 14),
      ]);
      if (res.ok) {
        toast.success(
          preview
            ? `${L("Preview ready", "Pré-visualização pronta")}: ${res.summary}`
            : `${L("Applied", "Aplicado")}: ${res.summary}`
        );
        if (!preview) void probeLive();
      } else {
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setRunningAction(false);
    }
  };

  // Inbox Actions
  const handleLoadInbox = React.useCallback(async () => {
    setInboxLoading(true);
    setInboxRawHint(null);
    try {
      const res = await ipc.manageActionRun("game_inbox_list", {}, false);
      const parsed = parseInboxListPayload(res.payload);
      setInboxMessages(parsed);
      if (parsed.length > 0) {
        setSelectedInboxId((prev) =>
          prev && parsed.some((m) => m.id === prev) ? prev : parsed[0].id
        );
      } else {
        setSelectedInboxId(null);
        setInboxRawHint(res.summary);
      }
    } catch (err) {
      toast.error(`${L("Failed to load live inbox", "Erro ao carregar caixa de entrada")}: ${String(err)}`);
    } finally {
      setInboxLoading(false);
    }
  }, []);

  const selectedInboxMessage = React.useMemo(
    () => inboxMessages.find((m) => m.id === selectedInboxId) ?? null,
    [inboxMessages, selectedInboxId]
  );

  const handleLoadInboxOptions = React.useCallback(async (msg: InboxMessageItem) => {
    setInboxOptionsLoading(true);
    setSelectedReplyOption(null);
    setInboxPreviewResult(null);
    try {
      const res = await ipc.manageActionRun(
        "game_inbox_options_read",
        { message_id: msg.id, id: msg.id },
        false
      );
      setInboxOptions(parseInboxOptionsPayload(res.payload));
    } catch {
      setInboxOptions([]);
    } finally {
      setInboxOptionsLoading(false);
    }
  }, []);

  React.useEffect(() => {
    if (domainTab === "inbox" && inboxMessages.length === 0 && !inboxLoading && !inboxRawHint) {
      void handleLoadInbox();
    }
  }, [domainTab, inboxMessages.length, inboxLoading, inboxRawHint, handleLoadInbox]);

  React.useEffect(() => {
    if (selectedInboxMessage) {
      void handleLoadInboxOptions(selectedInboxMessage);
    } else {
      setInboxOptions([]);
      setSelectedReplyOption(null);
      setInboxPreviewResult(null);
    }
  }, [selectedInboxMessage, handleLoadInboxOptions]);

  const handleInboxRespond = async (preview: boolean) => {
    if (!selectedInboxMessage || !selectedReplyOption) return;
    setInboxResponding(true);
    try {
      const args = {
        message_id: selectedInboxMessage.id,
        option_id: selectedReplyOption.id,
        option: selectedReplyOption.label,
      };
      const res = await ipc.manageActionRun("game_inbox_respond", args, preview);
      setInboxPreviewResult(res);
      if (res.ok) {
        toast.success(
          preview
            ? `${L("Reply previewed", "Resposta pré-visualizada")}: ${res.summary}`
            : `${L("Reply applied", "Resposta aplicada")}: ${res.summary}`
        );
        if (!preview) {
          void handleLoadInbox();
          void probeLive();
        }
      } else {
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setInboxResponding(false);
    }
  };

  const filteredInboxMessages = React.useMemo(() => {
    const q = inboxSearch.trim().toLowerCase();
    return inboxMessages.filter((m) => {
      if (inboxUnreadOnly && !m.unread) return false;
      if (!q) return true;
      return (
        m.subject.toLowerCase().includes(q) ||
        m.sender.toLowerCase().includes(q) ||
        m.body.toLowerCase().includes(q)
      );
    });
  }, [inboxMessages, inboxSearch, inboxUnreadOnly]);

  const connected = Boolean(liveStatus?.connected);
  const blockers = liveStatus?.blockers ?? [];
  const inLiveMatch = Boolean(liveStatus?.inLiveMatch);
  const bridgeDisplay =
    liveStatus?.bridgeAddr || preferences.bridgeAddr || "localhost:27127";

  const domainTabs: { id: DomainTabId; label: string; count?: number }[] = [
    { id: "inbox", label: L("Inbox", "Caixa de Entrada") },
    { id: "tactics", label: L("Tactics", "Tática"), count: domainCounts.tactics },
    { id: "matchday", label: L("Match Day", "Dia de Jogo"), count: domainCounts.matchday },
    { id: "squad", label: L("Squad", "Plantel"), count: domainCounts.squad },
    { id: "transfers", label: L("Transfers", "Transferências"), count: domainCounts.transfers },
    { id: "recruitment", label: L("Recruitment", "Recrutamento"), count: domainCounts.recruitment },
    { id: "finances", label: L("Finances", "Finanças"), count: domainCounts.finances },
    { id: "savetools", label: L("Save Tools", "Ferramentas Save"), count: domainCounts.savetools },
    {
      id: "all",
      label: `${L("All Actions", "Todas as Ações")} (${tools.length})`,
    },
  ];

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-4">
      {/* Top Live Control Bar */}
      <div className="flex flex-col gap-2 rounded-xl border border-border bg-[var(--bg-surface)] p-3">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          {/* Status + Bridge Address */}
          <div className="flex flex-wrap items-center gap-2.5">
            <div className="flex items-center gap-2">
              <span
                className={cn(
                  "size-2.5 rounded-full",
                  connected
                    ? "bg-emerald-400 shadow-[0_0_8px_rgba(16,185,129,0.75)]"
                    : "bg-zinc-500"
                )}
              />
              <span className="text-xs font-semibold text-foreground">
                {connected ? t("live.connected") : t("live.disconnected")}
              </span>
            </div>
            <Badge variant="outline" className="font-mono text-[11px] tabular-nums text-muted-foreground">
              {bridgeDisplay}
            </Badge>
            {connected && liveStatus?.clubName && (
              <span className="text-xs text-muted-foreground">
                {liveStatus.clubName}
                {liveStatus.inGameDate ? ` · ${liveStatus.inGameDate}` : ""}
                {liveStatus.screenName ? ` · ${liveStatus.screenName}` : ""}
              </span>
            )}
          </div>

          {/* Toggles + Check State */}
          <div className="flex flex-wrap items-center gap-3">
            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
              <Switch
                size="sm"
                checked={preferences.autoPollLive}
                onCheckedChange={(checked) => void updatePreferences({ autoPollLive: checked })}
              />
              <span>{L("Auto-poll 5s", "Auto-poll 5s")}</span>
            </label>

            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
              <Switch
                size="sm"
                checked={preferences.fogOfWar}
                onCheckedChange={(checked) => void updatePreferences({ fogOfWar: checked })}
              />
              <span className="flex items-center gap-1">
                {preferences.fogOfWar ? <EyeOff className="size-3 text-amber-400" /> : <Eye className="size-3 text-emerald-400" />}
                {t("chat.fogOn")}
              </span>
            </label>

            <Button
              size="xs"
              variant="outline"
              onClick={() => void handleCheckState()}
              disabled={probing}
            >
              <RefreshCw className={cn("size-3", probing && "animate-spin")} />
              {L("Check State", "Verificar Estado")}
            </Button>
          </div>
        </div>

        {/* Quick Career Actions Row */}
        <div className="flex flex-wrap items-center gap-1.5 border-t border-border/60 pt-2">
          <span className="mr-1 text-[11px] font-medium text-muted-foreground">
            {L("Quick Flow:", "Ações Rápidas:")}
          </span>
          {(
            [
              {
                key: "launch",
                label: L("Launch", "Iniciar"),
                fallback: "game_launch",
                keywords: ["game_launch", "launch_game"],
                icon: Rocket,
              },
              {
                key: "load",
                label: L("Load Career", "Carregar Carreira"),
                fallback: "game_load",
                keywords: ["game_load", "load_save", "load_career"],
                icon: FolderInput,
              },
              {
                key: "save",
                label: L("Save", "Guardar"),
                fallback: "game_save",
                keywords: ["game_save", "save_game"],
                icon: Save,
              },
              {
                key: "continue",
                label: L("Continue", "Continuar"),
                fallback: "game_continue",
                keywords: ["game_continue", "continue"],
                icon: Play,
              },
              {
                key: "advance",
                label: L("Advance", "Avançar"),
                fallback: "game_advance",
                keywords: ["game_advance", "advance"],
                icon: FastForward,
              },
            ] as const
          ).map((act) => {
            const Icon = act.icon;
            return (
              <Button
                key={act.key}
                size="xs"
                variant={act.key === "continue" ? "default" : "secondary"}
                disabled={quickRunning != null}
                onClick={() =>
                  void handleQuickCareerAction(
                    act.key,
                    act.fallback,
                    [...act.keywords],
                    act.label
                  )
                }
              >
                {quickRunning === act.key ? (
                  <Loader2 className="size-3 animate-spin" />
                ) : (
                  <Icon className="size-3" />
                )}
                {act.label}
              </Button>
            );
          })}
        </div>

        {/* Blocker Alert Banner */}
        {(blockers.length > 0 || inLiveMatch) && (
          <div className="flex flex-wrap items-start justify-between gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-400" />
              <div className="flex flex-col gap-0.5">
                <div className="font-semibold">
                  {inLiveMatch
                    ? L("Live Match In Progress", "Jogo em Curso em Tempo Real")
                    : isPt
                      ? `${blockers.length} bloqueio(s) a impedir o avanço do calendário`
                      : `${blockers.length} blocker(s) preventing calendar continue`}
                </div>
                {blockers.length > 0 && (
                  <div className="flex flex-wrap gap-1.5 pt-0.5">
                    {blockers.map((b) => (
                      <Badge
                        key={b.id}
                        variant="outline"
                        className="border-amber-400/40 bg-amber-500/15 text-[10px] text-amber-200"
                      >
                        {b.title}: {b.detail}
                      </Badge>
                    ))}
                  </div>
                )}
              </div>
            </div>
            <Button
              size="xs"
              variant="outline"
              className="border-amber-400/40 text-amber-200 hover:bg-amber-500/20"
              onClick={() => setDomainTab("inbox")}
            >
              <Inbox className="size-3" />
              {L("Open Inbox", "Abrir Caixa")}
            </Button>
          </div>
        )}
      </div>

      {/* Domain Sub-Tabs */}
      <div className="flex shrink-0 items-center gap-1 overflow-x-auto pb-0.5">
        {domainTabs.map((tab) => {
          const active = domainTab === tab.id;
          return (
            <Button
              key={tab.id}
              size="xs"
              variant={active ? "default" : "outline"}
              onClick={() => setDomainTab(tab.id)}
              className="shrink-0 tabular-nums"
            >
              <span>{tab.label}</span>
              {tab.count != null && tab.count > 0 && (
                <span className="ml-1 opacity-70">({tab.count})</span>
              )}
            </Button>
          );
        })}
      </div>

      {/* Main Content Area: Dedicated Inbox Split-Pane OR Action Workbench */}
      {domainTab === "inbox" ? (
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-hidden lg:grid-cols-[360px_1fr]">
          {/* Inbox Left Pane */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
            <div className="flex items-center justify-between gap-2 border-b border-border bg-[var(--bg-elevated)] px-3 py-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold">
                <Inbox className="size-3.5 text-emerald-400" />
                <span>{L("Live Inbox", "Caixa de Entrada")}</span>
                <Badge variant="secondary" className="tabular-nums text-[10px]">
                  {filteredInboxMessages.length}
                </Badge>
              </div>
              <Button
                size="xs"
                variant="outline"
                onClick={() => void handleLoadInbox()}
                disabled={inboxLoading}
              >
                <RefreshCw className={cn("size-3", inboxLoading && "animate-spin")} />
                {L("Refresh", "Atualizar")}
              </Button>
            </div>

            <div className="flex items-center gap-1.5 border-b border-border p-2">
              <div className="relative flex-1">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={inboxSearch}
                  onChange={(e) => setInboxSearch(e.target.value)}
                  placeholder={L("Filter messages...", "Filtrar mensagens...")}
                  className="h-7 pl-7 text-xs"
                />
              </div>
              <Button
                size="xs"
                variant={inboxUnreadOnly ? "default" : "outline"}
                onClick={() => setInboxUnreadOnly((u) => !u)}
              >
                {L("Unread", "Não lidas")}
              </Button>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto">
              {inboxLoading ? (
                <div className="flex h-40 items-center justify-center gap-2 text-xs text-muted-foreground">
                  <Loader2 className="size-4 animate-spin text-emerald-400" />
                  <span>{L("Fetching live inbox...", "A ler caixa de entrada...")}</span>
                </div>
              ) : filteredInboxMessages.length === 0 ? (
                <div className="flex flex-col items-center justify-center gap-2 p-6 text-center text-xs text-muted-foreground">
                  <MailOpen className="size-7 opacity-40" />
                  <p>
                    {L(
                      "No live inbox messages returned.",
                      "Nenhuma mensagem de caixa de entrada devolvida."
                    )}
                  </p>
                  {inboxRawHint && (
                    <p className="rounded-md border border-border bg-[var(--bg-canvas)] px-2.5 py-1.5 text-[11px] text-muted-foreground">
                      {inboxRawHint}
                    </p>
                  )}
                  <Button size="xs" variant="outline" onClick={() => void handleLoadInbox()}>
                    <RefreshCw className="size-3" />
                    {L("Load Live Inbox", "Carregar Inbox")}
                  </Button>
                </div>
              ) : (
                filteredInboxMessages.map((msg) => {
                  const selected = msg.id === selectedInboxId;
                  return (
                    <button
                      key={msg.id}
                      type="button"
                      onClick={() => setSelectedInboxId(msg.id)}
                      className={cn(
                        "flex w-full flex-col gap-1 border-b border-border/60 px-3 py-2.5 text-left transition-colors hover:bg-muted/50",
                        selected && "bg-emerald-500/10"
                      )}
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-1.5">
                          {msg.unread && (
                            <span className="size-2 shrink-0 rounded-full bg-emerald-400" />
                          )}
                          <span
                            className={cn(
                              "truncate text-xs",
                              msg.unread
                                ? "font-semibold text-foreground"
                                : "font-normal text-muted-foreground"
                            )}
                          >
                            {msg.subject}
                          </span>
                        </div>
                        {msg.isDecision && (
                          <Badge
                            variant="outline"
                            className="shrink-0 border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-300"
                          >
                            {L("Decision", "Decisão")}
                          </Badge>
                        )}
                      </div>
                      <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                        <span className="truncate">{msg.sender}</span>
                        <span className="shrink-0 tabular-nums">{msg.date}</span>
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Inbox Right Pane: Message Preview + Dynamic Reply Options with Preview/Apply Gate */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
            {!selectedInboxMessage ? (
              <div className="flex h-full flex-col items-center justify-center gap-2 p-8 text-center text-xs text-muted-foreground">
                <Mail className="size-8 opacity-35" />
                <p>
                  {L(
                    "Select an inbox message to read full details and inspect live reply options.",
                    "Seleciona uma mensagem para ler os detalhes completos e responder no jogo."
                  )}
                </p>
              </div>
            ) : (
              <div className="flex min-h-0 flex-1 flex-col">
                <div className="border-b border-border bg-[var(--bg-elevated)] p-4">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <h3 className="text-sm font-semibold text-foreground">
                      {selectedInboxMessage.subject}
                    </h3>
                    {selectedInboxMessage.isDecision && (
                      <Badge
                        variant="outline"
                        className="border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-300"
                      >
                        {L("Decision Required", "Decisão Obrigatória")}
                      </Badge>
                    )}
                  </div>
                  <div className="mt-1 flex items-center gap-2 text-xs text-muted-foreground">
                    <span>{selectedInboxMessage.sender}</span>
                    {selectedInboxMessage.date && (
                      <>
                        <span>·</span>
                        <span className="tabular-nums">{selectedInboxMessage.date}</span>
                      </>
                    )}
                  </div>
                </div>

                <div className="min-h-0 flex-1 overflow-y-auto p-4">
                  <div className="whitespace-pre-wrap text-xs leading-relaxed text-foreground">
                    {selectedInboxMessage.body ||
                      L("(No body text returned for this message)", "(Sem corpo de mensagem devolvido)")}
                  </div>
                </div>

                {/* Reply Options + Safety Gate */}
                <div className="border-t border-border bg-[var(--bg-elevated)] p-3">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="text-xs font-semibold text-foreground">
                      {L("Reply Options", "Opções de Resposta")}
                    </span>
                    <Button
                      size="xs"
                      variant="ghost"
                      onClick={() => void handleLoadInboxOptions(selectedInboxMessage)}
                      disabled={inboxOptionsLoading}
                    >
                      <RefreshCw className={cn("size-3", inboxOptionsLoading && "animate-spin")} />
                      {L("Reload Options", "Recarregar Opções")}
                    </Button>
                  </div>

                  {inboxOptionsLoading ? (
                    <div className="flex items-center gap-2 py-2 text-xs text-muted-foreground">
                      <Loader2 className="size-3.5 animate-spin text-emerald-400" />
                      <span>{L("Reading live options...", "A ler opções...")}</span>
                    </div>
                  ) : inboxOptions.length === 0 ? (
                    <p className="text-xs text-muted-foreground">
                      {L(
                        "No interactive reply options available for this item.",
                        "Sem opções interativas de resposta para esta mensagem."
                      )}
                    </p>
                  ) : (
                    <div className="flex flex-col gap-2.5">
                      <div className="flex flex-wrap gap-1.5">
                        {inboxOptions.map((opt) => {
                          const picked = selectedReplyOption?.id === opt.id;
                          return (
                            <Button
                              key={opt.id}
                              size="xs"
                              variant={picked ? "default" : "outline"}
                              onClick={() => {
                                setSelectedReplyOption(opt);
                                setInboxPreviewResult(null);
                              }}
                            >
                              {opt.label}
                            </Button>
                          );
                        })}
                      </div>

                      {selectedReplyOption && (
                        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs">
                          <span className="text-amber-200">
                            {L("Selected:", "Selecionada:")}{" "}
                            <strong className="text-foreground">{selectedReplyOption.label}</strong>
                          </span>
                          <div className="flex items-center gap-1.5">
                            <Button
                              size="xs"
                              variant="outline"
                              disabled={inboxResponding}
                              onClick={() => void handleInboxRespond(true)}
                            >
                              <Eye className="size-3" />
                              {L("Preview (Dry Run)", "Pré-visualizar")}
                            </Button>
                            <Button
                              size="xs"
                              variant="default"
                              disabled={inboxResponding}
                              onClick={() => void handleInboxRespond(false)}
                            >
                              {inboxResponding ? (
                                <Loader2 className="size-3 animate-spin" />
                              ) : (
                                <Send className="size-3" />
                              )}
                              {L("Apply Reply", "Aplicar Resposta")}
                            </Button>
                          </div>
                        </div>
                      )}

                      {inboxPreviewResult && (
                        <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5 text-xs">
                          <div className="flex items-center gap-1.5 font-medium">
                            {inboxPreviewResult.ok ? (
                              <CheckCircle2 className="size-3.5 text-emerald-400" />
                            ) : (
                              <XCircle className="size-3.5 text-rose-400" />
                            )}
                            <span>{inboxPreviewResult.summary}</span>
                            <Badge variant="outline" className="ml-auto text-[10px]">
                              {inboxPreviewResult.preview ? "Preview" : "Applied"}
                            </Badge>
                          </div>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      ) : (
        /* Action Workbench (~300 fm-mcp tools) */
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-hidden lg:grid-cols-[360px_1fr]">
          {/* Left: Virtualized Searchable Action List */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
            <div className="flex flex-col gap-2 border-b border-border bg-[var(--bg-elevated)] p-2.5">
              <div className="relative">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={toolSearch}
                  onChange={(e) => setToolSearch(e.target.value)}
                  placeholder={L("Search actions, tool names...", "Pesquisar ações, ferramentas...")}
                  className="h-8 pl-8 text-xs"
                />
                {toolSearch && (
                  <button
                    type="button"
                    onClick={() => setToolSearch("")}
                    className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                  >
                    <X className="size-3.5" />
                  </button>
                )}
              </div>
              <div className="flex items-center gap-1">
                {(
                  [
                    ["all", L("All", "Todas")],
                    ["read", L("Read", "Leitura")],
                    ["write", L("Write", "Escrita")],
                    ["live", L("Live", "Em Direto")],
                  ] as [AccessFilter, string][]
                ).map(([id, label]) => (
                  <Button
                    key={id}
                    size="xs"
                    variant={accessFilter === id ? "default" : "ghost"}
                    onClick={() => setAccessFilter(id)}
                    className="h-6 px-2 text-[11px]"
                  >
                    {label}
                  </Button>
                ))}
                <span className="ml-auto text-[11px] tabular-nums text-muted-foreground">
                  {filteredTools.length}
                </span>
              </div>
            </div>

            <div ref={toolsListRef} className="min-h-0 flex-1 overflow-y-auto">
              {toolsLoading && filteredTools.length === 0 ? (
                <div className="flex h-40 items-center justify-center gap-2 text-xs text-muted-foreground">
                  <Loader2 className="size-4 animate-spin text-emerald-400" />
                  <span>{L("Loading catalog...", "A carregar catálogo...")}</span>
                </div>
              ) : filteredTools.length === 0 ? (
                <div className="flex h-40 flex-col items-center justify-center gap-1 p-4 text-center text-xs text-muted-foreground">
                  <Wrench className="size-6 opacity-40" />
                  <span>{L("No actions match this filter.", "Nenhuma ação corresponde ao filtro.")}</span>
                </div>
              ) : (
                <div
                  style={{
                    height: `${toolsVirtualizer.getTotalSize()}px`,
                    width: "100%",
                    position: "relative",
                  }}
                >
                  {toolsVirtualizer.getVirtualItems().map((vRow) => {
                    const item = filteredTools[vRow.index];
                    const selected = item.name === selectedToolName;
                    const highlighted = item.name === highlightedFromChat;
                    return (
                      <button
                        key={item.name}
                        type="button"
                        onClick={() => handleSelectTool(item)}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          height: `${vRow.size}px`,
                          transform: `translateY(${vRow.start}px)`,
                        }}
                        className={cn(
                          "flex flex-col justify-center gap-1 border-b border-border/60 px-3 text-left transition-colors hover:bg-muted/50",
                          selected && "bg-emerald-500/12",
                          highlighted && "ring-1 ring-inset ring-emerald-400/60"
                        )}
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="truncate text-xs font-medium text-foreground">
                            {item.title}
                          </span>
                          <div className="flex shrink-0 items-center gap-1">
                            <Badge
                              variant="outline"
                              className={cn(
                                "h-4 px-1.5 text-[9px]",
                                item.mutating
                                  ? "border-amber-500/40 bg-amber-500/10 text-amber-300"
                                  : "border-sky-500/40 bg-sky-500/10 text-sky-300"
                              )}
                            >
                              {item.mutating ? L("Write", "Escrita") : L("Read", "Leitura")}
                            </Badge>
                            {item.requiresLive && (
                              <Badge
                                variant="outline"
                                className="h-4 border-emerald-500/40 bg-emerald-500/10 px-1.5 text-[9px] text-emerald-300"
                              >
                                Live
                              </Badge>
                            )}
                          </div>
                        </div>
                        <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                          <span className="truncate font-mono text-[10px]">{item.name}</span>
                          <span className="shrink-0 text-[10px]">{item.category}</span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          {/* Right: Dynamic Form + Preview/Apply + Output + Recent History */}
          <div className="flex min-h-0 flex-col gap-3 overflow-y-auto pr-0.5">
            {!selectedTool ? (
              <Card className="flex flex-1 items-center justify-center bg-[var(--bg-surface)]">
                <CardContent className="flex flex-col items-center gap-2 py-12 text-xs text-muted-foreground">
                  <Wrench className="size-8 opacity-40" />
                  <span>{L("Select a manage action on the left to configure and run it.", "Seleciona uma ação à esquerda para configurar e executar.")}</span>
                </CardContent>
              </Card>
            ) : (
              <>
                {highlightedFromChat === selectedTool.name && (
                  <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-200">
                    <div className="flex items-center gap-2">
                      <Sparkles className="size-4 shrink-0 text-emerald-400" />
                      <span>
                        {L(
                          "Prefilled from OpenCode proposal. Review parameters below and run Preview before applying.",
                          "Pré-preenchido a partir da proposta do OpenCode. Revê os parâmetros abaixo e faz Pré-visualização antes de aplicar."
                        )}
                      </span>
                    </div>
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      onClick={() => setHighlightedFromChat(null)}
                    >
                      <X className="size-3" />
                    </Button>
                  </div>
                )}

                {/* Action Config Card */}
                <Card className="bg-[var(--bg-surface)]">
                  <CardHeader className="pb-2">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div>
                        <CardTitle className="text-sm font-semibold">
                          {selectedTool.title}
                        </CardTitle>
                        <div className="mt-0.5 font-mono text-[11px] text-muted-foreground">
                          {selectedTool.name}
                        </div>
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge variant="secondary" className="text-[10px]">
                          {selectedTool.category}
                        </Badge>
                        <Badge
                          variant="outline"
                          className={cn(
                            "text-[10px]",
                            selectedTool.mutating
                              ? "border-amber-500/40 bg-amber-500/10 text-amber-300"
                              : "border-sky-500/40 bg-sky-500/10 text-sky-300"
                          )}
                        >
                          {selectedTool.mutating ? L("Write", "Escrita") : L("Read", "Leitura")}
                        </Badge>
                        {selectedTool.requiresLive && (
                          <Badge
                            variant="outline"
                            className="border-emerald-500/40 bg-emerald-500/10 text-[10px] text-emerald-300"
                          >
                            <Radio className="size-2.5" />
                            Live
                          </Badge>
                        )}
                      </div>
                    </div>
                    <p className="pt-1 text-xs text-muted-foreground">
                      {selectedTool.description}
                    </p>
                  </CardHeader>

                  <CardContent className="flex flex-col gap-3">
                    {selectedTool.params.length === 0 ? (
                      <div className="rounded-lg border border-dashed border-border px-3 py-2.5 text-xs text-muted-foreground">
                        {L("This action takes no parameters.", "Esta ação não requer parâmetros.")}
                      </div>
                    ) : (
                      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        {selectedTool.params.map((param) => {
                          const val = formValues[param.name];
                          return (
                            <div
                              key={param.name}
                              className={cn(
                                "flex flex-col gap-1",
                                param.type === "json" && "sm:col-span-2"
                              )}
                            >
                              <div className="flex items-center justify-between text-xs">
                                <span className="font-mono font-medium text-foreground">
                                  {param.name}
                                  {param.required && (
                                    <span className="ml-0.5 text-rose-400">*</span>
                                  )}
                                </span>
                                <span className="text-[10px] text-muted-foreground">
                                  {param.type}
                                </span>
                              </div>

                              {param.type === "boolean" ? (
                                <label className="flex h-8 cursor-pointer items-center gap-2 rounded-lg border border-input bg-[var(--bg-canvas)] px-2.5 text-xs">
                                  <Switch
                                    size="sm"
                                    checked={Boolean(val)}
                                    onCheckedChange={(checked) =>
                                      setFormValues((prev) => ({ ...prev, [param.name]: checked }))
                                    }
                                  />
                                  <span className="text-muted-foreground">
                                    {val ? "true" : "false"}
                                  </span>
                                </label>
                              ) : param.type === "enum" && param.enumValues?.length ? (
                                <Select
                                  value={typeof val === "string" ? val : ""}
                                  onValueChange={(next) => {
                                    if (next != null) {
                                      setFormValues((prev) => ({ ...prev, [param.name]: next }));
                                    }
                                  }}
                                >
                                  <SelectTrigger className="w-full text-xs">
                                    <SelectValue>
                                      {typeof val === "string" && val
                                        ? val
                                        : L("Select value...", "Selecionar valor...")}
                                    </SelectValue>
                                  </SelectTrigger>
                                  <SelectContent>
                                    {param.enumValues.map((opt) => (
                                      <SelectItem key={opt} value={opt}>
                                        {opt}
                                      </SelectItem>
                                    ))}
                                  </SelectContent>
                                </Select>
                              ) : param.type === "json" ? (
                                <Textarea
                                  rows={3}
                                  value={typeof val === "string" ? val : ""}
                                  onChange={(e) =>
                                    setFormValues((prev) => ({
                                      ...prev,
                                      [param.name]: e.target.value,
                                    }))
                                  }
                                  className="bg-[var(--bg-canvas)] font-mono text-xs"
                                />
                              ) : (
                                <Input
                                  type={param.type === "number" ? "number" : "text"}
                                  value={typeof val === "string" ? val : ""}
                                  onChange={(e) =>
                                    setFormValues((prev) => ({
                                      ...prev,
                                      [param.name]: e.target.value,
                                    }))
                                  }
                                  placeholder={
                                    param.defaultValue != null
                                      ? String(param.defaultValue)
                                      : param.description
                                  }
                                  className={cn(
                                    "h-8 bg-[var(--bg-canvas)] text-xs",
                                    param.type === "number" && "tabular-nums"
                                  )}
                                />
                              )}

                              {param.description && (
                                <span className="text-[10px] text-muted-foreground">
                                  {param.description}
                                </span>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    )}

                    {extraArgsJson && (
                      <div className="flex flex-col gap-1">
                        <span className="text-[11px] font-medium text-muted-foreground">
                          {L("Additional Proposal Arguments (JSON)", "Argumentos Adicionais (JSON)")}
                        </span>
                        <Textarea
                          rows={2}
                          value={extraArgsJson}
                          onChange={(e) => setExtraArgsJson(e.target.value)}
                          className="bg-[var(--bg-canvas)] font-mono text-xs"
                        />
                      </div>
                    )}

                    {/* Safety Gate Buttons */}
                    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                      <Button
                        size="xs"
                        variant="ghost"
                        onClick={() => {
                          setFormValues(initFormValues(selectedTool));
                          setExtraArgsJson("");
                        }}
                      >
                        <RotateCcw className="size-3" />
                        {L("Reset", "Repor")}
                      </Button>

                      <div className="flex items-center gap-2">
                        {selectedTool.mutating ? (
                          <>
                            <Button
                              size="sm"
                              variant="outline"
                              disabled={runningAction}
                              onClick={() => void handleRunWorkbenchAction(true)}
                            >
                              {runningAction ? (
                                <Loader2 className="size-3.5 animate-spin" />
                              ) : (
                                <Eye className="size-3.5" />
                              )}
                              {L("Preview (Dry Run)", "Pré-visualizar (Dry Run)")}
                            </Button>
                            <Button
                              size="sm"
                              variant="default"
                              disabled={runningAction}
                              onClick={() => void handleRunWorkbenchAction(false)}
                            >
                              {runningAction ? (
                                <Loader2 className="size-3.5 animate-spin" />
                              ) : (
                                <ShieldAlert className="size-3.5" />
                              )}
                              {L("Apply Now", "Aplicar Agora")}
                            </Button>
                          </>
                        ) : (
                          <Button
                            size="sm"
                            variant="default"
                            disabled={runningAction}
                            onClick={() => void handleRunWorkbenchAction(false)}
                          >
                            {runningAction ? (
                              <Loader2 className="size-3.5 animate-spin" />
                            ) : (
                              <Play className="size-3.5" />
                            )}
                            {L("Run Action", "Executar Ação")}
                          </Button>
                        )}
                      </div>
                    </div>
                  </CardContent>
                </Card>

                {/* Structured Result Card */}
                {lastResult && (
                  <Card className="bg-[var(--bg-surface)]">
                    <CardHeader className="pb-2">
                      <div className="flex items-center justify-between gap-2">
                        <CardTitle className="flex items-center gap-1.5 text-xs">
                          {lastResult.ok ? (
                            <CheckCircle2 className="size-4 text-emerald-400" />
                          ) : (
                            <XCircle className="size-4 text-rose-400" />
                          )}
                          <span>{lastResult.summary}</span>
                        </CardTitle>
                        <div className="flex items-center gap-1.5">
                          <Badge
                            variant="outline"
                            className={cn(
                              "text-[10px]",
                              lastResult.preview
                                ? "border-sky-500/40 text-sky-300"
                                : "border-emerald-500/40 text-emerald-300"
                            )}
                          >
                            {lastResult.preview
                              ? L("Preview", "Pré-visualização")
                              : L("Applied", "Aplicado")}
                          </Badge>
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            onClick={() => {
                              void navigator.clipboard
                                .writeText(JSON.stringify(lastResult.payload, null, 2))
                                .then(() => toast.success(t("chat.copied")));
                            }}
                          >
                            <Copy className="size-3" />
                          </Button>
                        </div>
                      </div>
                    </CardHeader>
                    <CardContent>
                      {lastResult.error && (
                        <div className="mb-2 rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-200">
                          {lastResult.error}
                        </div>
                      )}
                      <pre className="max-h-56 overflow-auto rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5 font-mono text-[11px] text-foreground">
                        {JSON.stringify(lastResult.payload, null, 2)}
                      </pre>
                    </CardContent>
                  </Card>
                )}

                {/* Recent Run History */}
                {runHistory.length > 0 && (
                  <Card size="sm" className="bg-[var(--bg-surface)]">
                    <CardHeader className="pb-1.5">
                      <CardTitle className="flex items-center gap-1.5 text-xs">
                        <History className="size-3.5 text-muted-foreground" />
                        {L("Recent Run History", "Histórico Recente")}
                      </CardTitle>
                    </CardHeader>
                    <CardContent className="flex flex-col gap-1">
                      {runHistory.map((entry) => (
                        <button
                          key={entry.id}
                          type="button"
                          onClick={() => setLastResult(entry.result)}
                          className="flex items-center justify-between gap-2 rounded-md border border-border/50 bg-[var(--bg-canvas)] px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-muted/50"
                        >
                          <div className="flex min-w-0 items-center gap-2">
                            {entry.result.ok ? (
                              <CheckCircle2 className="size-3 shrink-0 text-emerald-400" />
                            ) : (
                              <XCircle className="size-3 shrink-0 text-rose-400" />
                            )}
                            <span className="truncate font-mono text-[11px] text-foreground">
                              {entry.result.tool}
                            </span>
                            <Badge variant="outline" className="h-4 px-1 text-[9px]">
                              {entry.result.preview ? "Preview" : "Apply"}
                            </Badge>
                          </div>
                          <span className="flex shrink-0 items-center gap-1 text-[10px] tabular-nums text-muted-foreground">
                            <Clock className="size-2.5" />
                            {formatRelativeTime(entry.timestamp, lang)}
                          </span>
                        </button>
                      ))}
                    </CardContent>
                  </Card>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
