import * as React from "react";
import { ChatHeader } from "@/components/chat/ChatHeader";
import { ChatTranscript } from "@/components/chat/ChatTranscript";
import { ChatComposer } from "@/components/chat/ChatComposer";
import { useActiveSave, useAppStore } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";
import type { ChatContextPayload } from "@/lib/ipc";

export function ChatPanel() {
  const [draft, setDraft] = React.useState("");
  const sendMessage = useChatStore((s) => s.sendMessage);
  const activeSave = useActiveSave();
  const activeView = useAppStore((s) => s.activeView);

  const handleSend = React.useCallback(
    (text: string, context: ChatContextPayload) => {
      void sendMessage(text, context);
    },
    [sendMessage]
  );

  const handleSelectSuggestion = React.useCallback(
    (prompt: string) => {
      void sendMessage(prompt, {
        savePath: activeSave?.path ?? null,
        snapshotId: activeSave?.snapshotId ?? null,
        clubName: activeSave?.clubName ?? null,
        gameDate: activeSave?.gameDate ?? null,
        activeView,
      });
    },
    [sendMessage, activeSave, activeView]
  );

  return (
    <aside
      aria-label="OpenCode AI Chat"
      className="flex h-full min-h-0 w-full flex-col overflow-hidden border-l border-border bg-[var(--bg-canvas)]"
    >
      <ChatHeader />
      <ChatTranscript onSelectSuggestion={handleSelectSuggestion} />
      <ChatComposer draft={draft} setDraft={setDraft} onSend={handleSend} />
    </aside>
  );
}
