import * as React from "react";
import { toast, Toaster } from "sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar";
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@/components/ui/resizable";
import { Skeleton } from "@/components/ui/skeleton";
import { AppSidebar } from "@/components/layout/AppSidebar";
import { Topbar } from "@/components/layout/Topbar";
import { CommandPalette } from "@/components/layout/CommandPalette";
import { ALT_DIGIT_TO_VIEW } from "@/components/layout/nav";
import { ChatPanel } from "@/components/chat/ChatPanel";
import { onSavesChanged, type ViewId } from "@/lib/ipc";
import { resolveTheme, subscribeSystemTheme } from "@/lib/theme";
import { useAppStore } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

const HomeView = React.lazy(() => import("@/views/HomeView"));
const SquadView = React.lazy(() => import("@/views/SquadView"));
const FixturesView = React.lazy(() => import("@/views/FixturesView"));
const PlayersView = React.lazy(() => import("@/views/PlayersView"));
const StaffView = React.lazy(() => import("@/views/StaffView"));
const ClubsView = React.lazy(() => import("@/views/ClubsView"));
const CompareView = React.lazy(() => import("@/views/CompareView"));
const ManageView = React.lazy(() => import("@/views/ManageView"));
const SavesView = React.lazy(() => import("@/views/SavesView"));
const TablesView = React.lazy(() => import("@/views/TablesView"));
const NewGensView = React.lazy(() => import("@/views/NewGensView"));
const SettingsView = React.lazy(() => import("@/views/SettingsView"));

function ViewFallback() {
  return (
    <div className="flex h-full flex-col gap-4 p-6">
      <div className="flex items-center justify-between">
        <Skeleton className="h-7 w-48" />
        <Skeleton className="h-7 w-28" />
      </div>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <Skeleton className="h-28 rounded-xl" />
        <Skeleton className="h-28 rounded-xl" />
        <Skeleton className="h-28 rounded-xl" />
      </div>
      <Skeleton className="min-h-64 flex-1 rounded-xl" />
    </div>
  );
}

function ActiveViewRouter({ view }: { view: ViewId }) {
  switch (view) {
    case "home":
      return <HomeView />;
    case "squad":
      return <SquadView />;
    case "fixtures":
      return <FixturesView />;
    case "players":
      return <PlayersView />;
    case "staff":
      return <StaffView />;
    case "clubs":
      return <ClubsView />;
    case "compare":
      return <CompareView />;
    case "manage":
      return <ManageView />;
    case "saves":
      return <SavesView />;
    case "tables":
      return <TablesView />;
    case "newgens":
      return <NewGensView />;
    case "settings":
      return <SettingsView />;
  }
}

function useGlobalShortcuts() {
  React.useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;

      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        const st = useAppStore.getState();
        st.setCommandPaletteOpen(!st.commandPaletteOpen);
        return;
      }

      if (mod && e.key.toLowerCase() === "j") {
        e.preventDefault();
        useChatStore.getState().toggleOpen();
        return;
      }

      if (e.altKey && !mod && !e.shiftKey && !e.getModifierState?.("AltGraph")) {
        const keyLower = e.key.toLowerCase();
        const codeKey = e.code.startsWith("Digit")
          ? e.code.slice(5)
          : e.code === "KeyN"
            ? "n"
            : e.code === "Comma"
              ? ","
              : "";
        const targetView = ALT_DIGIT_TO_VIEW[keyLower] ?? (codeKey ? ALT_DIGIT_TO_VIEW[codeKey] : undefined);
        if (targetView) {
          e.preventDefault();
          useAppStore.getState().setView(targetView);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

export function App() {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const activeView = useAppStore((s) => s.activeView);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const setSidebarOpen = useAppStore((s) => s.setSidebarOpen);
  const theme = useAppStore((s) => s.preferences.theme);

  const chatOpen = useChatStore((s) => s.open);
  const chatWidth = useChatStore((s) => s.width);
  const setChatWidth = useChatStore((s) => s.setWidth);

  const [, setSystemThemeTick] = React.useState(0);

  React.useEffect(() => {
    void bootstrap();
    let unlisten: (() => void) | null = null;
    void onSavesChanged((ev) => {
      void useAppStore.getState().refreshSaves();
      const lang = useAppStore.getState().preferences.language;
      toast.info(
        lang === "pt"
          ? `Gravação atualizada no disco: ${ev.name}`
          : `Save updated on disk: ${ev.name}`
      );
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [bootstrap]);

  React.useEffect(() => {
    if (theme !== "system") return;
    return subscribeSystemTheme(() => setSystemThemeTick((n) => n + 1));
  }, [theme]);

  useGlobalShortcuts();

  return (
    <TooltipProvider delay={150}>
      <SidebarProvider
        open={sidebarOpen}
        onOpenChange={setSidebarOpen}
        className="h-screen w-screen overflow-hidden bg-[var(--bg-canvas)] text-[var(--text-primary)]"
      >
        <AppSidebar />
        <SidebarInset className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[var(--bg-canvas)]">
          <Topbar />
          <div className="min-h-0 flex-1 overflow-hidden">
            {chatOpen ? (
              <ResizablePanelGroup orientation="horizontal" className="h-full w-full">
                <ResizablePanel id="main-workspace" minSize="45%">
                  <main className="h-full min-h-0 w-full overflow-y-auto scrollbar-thin">
                    <React.Suspense fallback={<ViewFallback />}>
                      <ActiveViewRouter view={activeView} />
                    </React.Suspense>
                  </main>
                </ResizablePanel>
                <ResizableHandle
                  withHandle
                  className="bg-border/80 transition-colors hover:bg-emerald-500/40"
                />
                <ResizablePanel
                  id="opencode-chat"
                  defaultSize={chatWidth}
                  minSize={300}
                  maxSize={720}
                  groupResizeBehavior="preserve-pixel-size"
                  onResize={(size) => {
                    if (size.inPixels >= 300 && size.inPixels <= 720) {
                      setChatWidth(size.inPixels);
                    }
                  }}
                >
                  <ChatPanel />
                </ResizablePanel>
              </ResizablePanelGroup>
            ) : (
              <main className="h-full min-h-0 w-full overflow-y-auto scrollbar-thin">
                <React.Suspense fallback={<ViewFallback />}>
                  <ActiveViewRouter view={activeView} />
                </React.Suspense>
              </main>
            )}
          </div>
        </SidebarInset>
        <CommandPalette />
        <Toaster
          theme={resolveTheme(theme)}
          position="bottom-right"
          richColors
        />
      </SidebarProvider>
    </TooltipProvider>
  );
}

export default App;
