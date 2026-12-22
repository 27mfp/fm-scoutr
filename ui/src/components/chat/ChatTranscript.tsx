import * as React from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { AlertCircle, Bot, Building2, Check, Copy, KeyRound, Loader2, User } from "lucide-react";
import { toast } from "sonner";
import {
  MessageScroller,
  MessageScrollerButton,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerProvider,
  MessageScrollerViewport,
} from "@/components/ui/message-scroller";
import { Message, MessageContent } from "@/components/ui/message";
import {
  ForeignBlockedBadge,
  PermissionConfirmation,
  ProposalConfirmation,
  Reasoning,
  Suggestions,
  ToolGroup,
} from "@/components/ai";
import { Button } from "@/components/ui/button";
import type { ChatEntryDto, ViewId } from "@/lib/ipc";
import { useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

const VIEW_SUGGESTIONS: Record<"en" | "pt", Partial<Record<ViewId, string[]>>> = {
  en: {
    home: [
      "Summarize our squad strengths, weak spots, and top priority for the next transfer window.",
      "Which expiring contracts need renewal before January?",
      "Who are our highest-potential U-21 players ready for more minutes?",
    ],
    squad: [
      "Suggest our strongest starting XI and rotation plan for the next 3 matches.",
      "Spot tactical role mismatches in my senior squad.",
      "Which players carry the highest injury or fatigue risk right now?",
    ],
    players: [
      "Find U-21 wonderkids with high PA that fit within our transfer budget.",
      "Compare my shortlisted targets by role suitability and wage demands.",
      "Find bargain left-backs or ball-playing defenders under €15M.",
    ],
    fixtures: [
      "Preview our next opponent and recommend tactical tweaks.",
      "Identify fixture congestion pockets where we should rotate.",
    ],
    manage: [
      "Check live blockers and propose safe next actions before continuing.",
      "Propose a tactical mentality adjustment for our next away game.",
    ],
  },
  pt: {
    home: [
      "Resume os pontos fortes, carências do plantel e prioridades para a próxima janela.",
      "Que contratos a expirar precisam de renovação antes de janeiro?",
      "Quais são os sub-21 com maior potencial prontos para mais minutos?",
    ],
    squad: [
      "Sugere o melhor onze titular e plano de rotação para os próximos 3 jogos.",
      "Identifica desajustes de função tática no plantel principal.",
      "Que jogadores têm maior risco de fadiga ou lesão agora?",
    ],
    players: [
      "Encontra wonderkids sub-21 com PA elevada dentro do nosso orçamento.",
      "Compara os jogadores da minha lista preferencial por adequação tática e salário.",
      "Procura laterais-esquerdos ou defesas construtores abaixo de €15M.",
    ],
    fixtures: [
      "Analisa o próximo adversário e recomenda ajustes táticos.",
      "Identifica fases de calendário congestionado para rodar o plantel.",
    ],
    manage: [
      "Verifica bloqueios ativos no jogo e propõe ações seguras antes de avançar.",
      "Propõe um ajuste de mentalidade tática para o próximo jogo fora.",
    ],
  },
};

function AnswerMarkdown({ text }: { text: string }) {
  const openPlayerDrawer = useAppStore((s) => s.openPlayerDrawer);
  const openClubDrawer = useAppStore((s) => s.openClubDrawer);
  const setView = useAppStore((s) => s.setView);

  return (
    <div className="scoutr-prose">
      <Markdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children }) => {
            if (href?.startsWith("player:")) {
              const uid = Number(href.slice("player:".length));
              return (
                <button
                  type="button"
                  onClick={() => {
                    if (Number.isFinite(uid)) {
                      setView("players");
                      openPlayerDrawer(uid);
                    }
                  }}
                  className="inline-flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/12 px-1.5 py-0.5 text-[11px] font-medium text-emerald-700 transition-colors hover:bg-emerald-500/20 dark:text-emerald-300"
                >
                  <User className="size-2.5" />
                  <span>{children}</span>
                </button>
              );
            }
            if (href?.startsWith("club:")) {
              const uid = Number(href.slice("club:".length));
              return (
                <button
                  type="button"
                  onClick={() => {
                    if (Number.isFinite(uid)) {
                      setView("clubs");
                      openClubDrawer(uid);
                    }
                  }}
                  className="inline-flex items-center gap-1 rounded-md border border-sky-500/30 bg-sky-500/12 px-1.5 py-0.5 text-[11px] font-medium text-sky-700 transition-colors hover:bg-sky-500/20 dark:text-sky-300"
                >
                  <Building2 className="size-2.5" />
                  <span>{children}</span>
                </button>
              );
            }
            return (
              <span className="underline decoration-emerald-500/50 underline-offset-2">
                {children}
              </span>
            );
          },
        }}
      >
        {text}
      </Markdown>
    </div>
  );
}

function CopyButton({ text }: { text: string }) {
  const t = useT();
  const [copied, setCopied] = React.useState(false);

  const handleCopy = () => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopied(true);
    toast.success(t("chat.copied"));
    window.setTimeout(() => setCopied(false), 1400);
  };

  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      onClick={handleCopy}
      className="h-6 w-6 text-muted-foreground opacity-0 transition-opacity hover:text-foreground group-hover/answer:opacity-100 group-focus-within/answer:opacity-100 focus-visible:opacity-100"
      title="Copy"
    >
      {copied ? <Check className="size-3 text-emerald-600 dark:text-emerald-400" /> : <Copy className="size-3" />}
    </Button>
  );
}

export function ChatTranscript({
  onSelectSuggestion,
}: {
  onSelectSuggestion: (prompt: string) => void;
}) {
  const t = useT();
  const lang = useLanguage();
  const activeView = useAppStore((s) => s.activeView);
  const openManageProposal = useAppStore((s) => s.openManageProposal);

  const entries = useChatStore((s) => s.entries);
  const authMethods = useChatStore((s) => s.authMethods);
  const loginHint = useChatStore((s) => s.loginHint);
  const authenticating = useChatStore((s) => s.authenticating);
  const authenticate = useChatStore((s) => s.authenticate);
  const answerPermission = useChatStore((s) => s.answerPermission);

  const authBanner =
    authMethods.length > 0 || loginHint ? (
      <div className="mx-3 mb-2 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3 text-xs">
        <div className="flex items-start gap-2">
          <KeyRound className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
          <div className="min-w-0 flex-1 space-y-2">
            <div className="font-semibold text-amber-900 dark:text-amber-200">
              {lang === "pt" ? "Autenticação necessária no agente" : "Agent authentication required"}
            </div>
            {loginHint && (
              <p className="text-[11px] leading-relaxed text-amber-800 dark:text-amber-300/90">
                {loginHint}
              </p>
            )}
            {authMethods.length > 0 && (
              <div className="flex flex-wrap gap-1.5 pt-0.5">
                {authMethods.map((m) => (
                  <Button
                    key={m.id}
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={authenticating}
                    onClick={() => void authenticate(m.id)}
                    className="h-7 gap-1.5 border-amber-500/40 bg-[var(--bg-surface)] text-xs"
                    title={m.description ?? undefined}
                  >
                    {authenticating ? (
                      <Loader2 className="size-3 animate-spin" />
                    ) : (
                      <KeyRound className="size-3" />
                    )}
                    <span>{m.name}</span>
                  </Button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    ) : null;

  const suggestions =
    VIEW_SUGGESTIONS[lang][activeView] ?? VIEW_SUGGESTIONS[lang].home ?? [];

  if (entries.length === 0) {
    return (
      <div className="flex min-h-0 flex-1 flex-col justify-between overflow-y-auto p-4 scrollbar-thin">
        <div className="my-auto space-y-4">
          <div className="flex flex-col items-center text-center">
            <div className="mb-2.5 flex size-10 items-center justify-center rounded-xl border border-emerald-500/30 bg-emerald-500/12 text-emerald-600 dark:text-emerald-400">
              <Bot className="size-5" />
            </div>
            <h2 className="text-sm font-semibold tracking-tight text-foreground">
              {t("chat.welcomeTitle")}
            </h2>
            <p className="mt-1 max-w-[260px] text-xs leading-relaxed text-muted-foreground">
              {t("chat.welcomeSubtitle")}
            </p>
          </div>
          {authBanner}
          <Suggestions items={suggestions} onSelect={onSelectSuggestion} />
        </div>
      </div>
    );
  }

  return (
    <MessageScrollerProvider
      autoScroll
      defaultScrollPosition="last-anchor"
      scrollPreviousItemPeek={44}
    >
      <MessageScroller className="min-h-0 flex-1">
        <MessageScrollerViewport className="px-3 py-3">
          <MessageScrollerContent className="gap-3">
            {entries.map((entry) => (
              <TranscriptEntry
                key={entry.id}
                entry={entry}
                onOpenManage={(tool, args) => openManageProposal(tool, args)}
                onAnswerPermission={(reqId, optId) =>
                  void answerPermission(reqId, optId)
                }
              />
            ))}
            {authBanner}
          </MessageScrollerContent>
        </MessageScrollerViewport>
        <MessageScrollerButton
          direction="end"
          title={t("chat.jumpLatest")}
          className="border border-border bg-[var(--bg-elevated)] text-foreground shadow-lg hover:bg-accent"
        />
      </MessageScroller>
    </MessageScrollerProvider>
  );
}

const TranscriptEntry = React.memo(function TranscriptEntry({
  entry,
  onOpenManage,
  onAnswerPermission,
}: {
  entry: ChatEntryDto;
  onOpenManage: (tool: string, args: Record<string, unknown>) => void;
  onAnswerPermission: (requestId: string, optionId: string) => void;
}) {
  const t = useT();

  switch (entry.kind) {
    case "question":
      return (
        <MessageScrollerItem messageId={entry.id} scrollAnchor>
          <Message align="end">
            <MessageContent className="items-end">
              <div className="max-w-[90%] rounded-xl rounded-br-sm border border-emerald-500/25 bg-emerald-500/14 px-3 py-2 text-xs leading-relaxed text-foreground">
                {entry.text}
              </div>
            </MessageContent>
          </Message>
        </MessageScrollerItem>
      );

    case "thought":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <Reasoning
            text={entry.text}
            streaming={entry.streaming}
            label={t("chat.thinking")}
          />
        </MessageScrollerItem>
      );

    case "tools":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <ToolGroup
            calls={entry.calls}
            summaryLabel={t("chat.consultedScoutr", { count: entry.calls.length })}
          />
        </MessageScrollerItem>
      );

    case "answer":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <Message align="start" className="group/answer">
            <MessageContent className="gap-1">
              <div className="rounded-xl border border-border/70 bg-[var(--bg-surface)] px-3 py-2.5">
                <AnswerMarkdown text={entry.text} />
              </div>
              {!entry.streaming && (
                <div className="flex justify-end">
                  <CopyButton text={entry.text} />
                </div>
              )}
            </MessageContent>
          </Message>
        </MessageScrollerItem>
      );

    case "proposal":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <ProposalConfirmation
            tool={entry.proposal.tool}
            summary={entry.proposal.summary}
            argumentsJson={entry.proposal.arguments}
            titleLabel={t("chat.proposalTitle")}
            actionLabel={t("chat.openInManage")}
            onOpenInManage={() =>
              onOpenManage(entry.proposal.tool, entry.proposal.arguments)
            }
          />
        </MessageScrollerItem>
      );

    case "permission":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <PermissionConfirmation
            titleLabel={t("chat.permissionTitle")}
            tool={entry.permission.tool}
            title={entry.permission.title}
            detail={entry.permission.detail}
            options={entry.permission.options}
            answered={entry.permission.answer}
            onAnswer={(optId) =>
              onAnswerPermission(entry.permission.requestId, optId)
            }
          />
        </MessageScrollerItem>
      );

    case "foreign":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <ForeignBlockedBadge
            title={entry.title}
            state={entry.state}
            label={t("chat.foreignBlocked")}
          />
        </MessageScrollerItem>
      );

    case "ended": {
      const lang = useAppStore.getState().preferences.language;
      const reasonText =
        entry.label ||
        (entry.reason === "cancelled"
          ? lang === "pt"
            ? "Turno cancelado"
            : "Turn cancelled"
          : entry.reason === "out_of_tokens"
            ? lang === "pt"
              ? "Limite de tokens atingido"
              : "Token limit reached"
            : entry.reason === "refused"
              ? lang === "pt"
                ? "Pedido recusado pelo modelo"
                : "Request refused"
              : lang === "pt"
                ? "Sessão terminada"
                : "Turn ended");
      return (
        <MessageScrollerItem messageId={entry.id}>
          <div className="flex items-center gap-2 py-1 text-[10px] text-muted-foreground">
            <span className="h-px flex-1 bg-border/60" />
            <span>{reasonText}</span>
            <span className="h-px flex-1 bg-border/60" />
          </div>
        </MessageScrollerItem>
      );
    }

    case "error":
      return (
        <MessageScrollerItem messageId={entry.id}>
          <div className="flex items-start gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-800 dark:text-rose-200">
            <AlertCircle className="mt-0.5 size-3.5 shrink-0 text-rose-600 dark:text-rose-400" />
            <span className="leading-relaxed">{entry.text}</span>
          </div>
        </MessageScrollerItem>
      );
  }
});
