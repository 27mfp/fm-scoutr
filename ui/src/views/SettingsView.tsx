import * as React from "react";
import {
  AlertTriangle,
  Bot,
  CalendarClock,
  CheckCircle2,
  ChevronDown,
  Copy,
  Database,
  FolderOpen,
  FolderSync,
  Globe,
  HardDrive,
  Image as ImageIcon,
  Loader2,
  Monitor,
  Moon,
  Palette,
  Radio,
  ShieldAlert,
  Stethoscope,
  Sun,
  Wrench,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import {
  ipc,
  isTauriRuntime,
  type ChatAgentId,
  type ManageDoctorDto,
} from "@/lib/ipc";
import {
  applyTheme,
  applyUiScale,
  formatGameDate,
  formatMoney,
  formatWage,
  type DateStyle,
  type ThemeMode,
  type TimeStyle,
  type WagePeriod,
} from "@/lib/theme";
import { cn } from "@/lib/utils";
import { useActiveSave, useAppStore, useLanguage, useT } from "@/stores/appStore";
import { useChatStore } from "@/stores/chatStore";

type SettingsSection =
  | "general"
  | "appearance"
  | "dates_money"
  | "ai_agent"
  | "live_bridge"
  | "graphics_data";

const REF_DATE_UTC = new Date("2024-08-17T14:05:09Z");
const SCALE_PRESETS = [0.75, 0.85, 0.9, 1.0, 1.1, 1.25, 1.5];
const STEAM_LAUNCH_SNIPPET = 'WINEDLLOVERRIDES="winhttp=n,b" %command%';

function formatReferenceTimestamp(
  dateStyle: DateStyle,
  timeStyle: TimeStyle,
  seconds: boolean,
  zone: "local" | "utc"
): string {
  const year = zone === "utc" ? REF_DATE_UTC.getUTCFullYear() : REF_DATE_UTC.getFullYear();
  const month = (zone === "utc" ? REF_DATE_UTC.getUTCMonth() : REF_DATE_UTC.getMonth()) + 1;
  const day = zone === "utc" ? REF_DATE_UTC.getUTCDate() : REF_DATE_UTC.getDate();
  const hours24 = zone === "utc" ? REF_DATE_UTC.getUTCHours() : REF_DATE_UTC.getHours();
  const mins = zone === "utc" ? REF_DATE_UTC.getUTCMinutes() : REF_DATE_UTC.getMinutes();
  const secs = zone === "utc" ? REF_DATE_UTC.getUTCSeconds() : REF_DATE_UTC.getSeconds();

  const pad = (n: number) => String(n).padStart(2, "0");
  const isoDate = `${year}-${pad(month)}-${pad(day)}`;
  const datePart = formatGameDate(isoDate, dateStyle);

  let timePart: string;
  if (timeStyle === "twelve") {
    const suffix = hours24 >= 12 ? "PM" : "AM";
    const h12 = hours24 % 12 || 12;
    timePart = seconds
      ? `${pad(h12)}:${pad(mins)}:${pad(secs)} ${suffix}`
      : `${pad(h12)}:${pad(mins)} ${suffix}`;
  } else {
    timePart = seconds ? `${pad(hours24)}:${pad(mins)}:${pad(secs)}` : `${pad(hours24)}:${pad(mins)}`;
  }

  return `${datePart} · ${timePart} ${zone === "utc" ? "UTC" : "Local"}`;
}

export default function SettingsView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const L = (en: string, pt: string) => (isPt ? pt : en);

  const activeSave = useActiveSave();
  const appVersion = useAppStore((s) => s.appVersion);
  const catalogPath = useAppStore((s) => s.catalogPath);
  const snapshotCount = useAppStore((s) => s.snapshotCount);
  const preferences = useAppStore((s) => s.preferences);
  const updatePreferences = useAppStore((s) => s.updatePreferences);

  const chatAgents = useChatStore((s) => s.agents);
  const activeAgent = useChatStore((s) => s.activeAgent);
  const switchAgent = useChatStore((s) => s.switchAgent);

  const [section, setSection] = React.useState<SettingsSection>("general");
  const [customCmdDraft, setCustomCmdDraft] = React.useState(preferences.chat.customCommand);
  const [bridgeAddrDraft, setBridgeAddrDraft] = React.useState(preferences.bridgeAddr);

  const [doctorLoading, setDoctorLoading] = React.useState(false);
  const [doctorReport, setDoctorReport] = React.useState<ManageDoctorDto | null>(null);
  const [pluginLoading, setPluginLoading] = React.useState(false);
  const [pluginResult, setPluginResult] = React.useState<{
    installed: boolean;
    path: string;
    message: string;
  } | null>(null);

  const [rescanLoading, setRescanLoading] = React.useState(false);
  const [rescanResult, setRescanResult] = React.useState<{
    scannedPacks: number;
    totalAssets: number;
  } | null>(null);
  const [techOpen, setTechOpen] = React.useState(false);

  React.useEffect(() => {
    setCustomCmdDraft(preferences.chat.customCommand);
  }, [preferences.chat.customCommand]);

  React.useEffect(() => {
    setBridgeAddrDraft(preferences.bridgeAddr);
  }, [preferences.bridgeAddr]);

  const navItems: {
    id: SettingsSection;
    label: string;
    subtitle: string;
    icon: React.ComponentType<{ className?: string }>;
  }[] = [
    {
      id: "general",
      label: L("General & Language", "Geral & Idioma"),
      subtitle: L("Locale & auto-import", "Idioma e importação"),
      icon: Globe,
    },
    {
      id: "appearance",
      label: L("Appearance", "Aparência"),
      subtitle: L("Theme & UI scale", "Tema e escala UI"),
      icon: Palette,
    },
    {
      id: "dates_money",
      label: L("Dates & Money", "Datas & Moeda"),
      subtitle: L("Formats & currency", "Formatos e moeda"),
      icon: CalendarClock,
    },
    {
      id: "ai_agent",
      label: L("AI Agent & OpenCode", "Agente IA & OpenCode"),
      subtitle: L("ACP providers & safety", "Fornecedores ACP"),
      icon: Bot,
    },
    {
      id: "live_bridge",
      label: L("Live Game Bridge", "Ponte Live do Jogo"),
      subtitle: L("TCP bridge & doctor", "Ponte TCP e diagnóstico"),
      icon: Radio,
    },
    {
      id: "graphics_data",
      label: L("Graphics & Local Data", "Gráficos & Dados"),
      subtitle: L("Packs & catalog info", "Packs e catálogo"),
      icon: HardDrive,
    },
  ];

  const handleSelectTheme = (mode: ThemeMode) => {
    applyTheme(mode);
    void updatePreferences({ theme: mode });
  };

  const handleSelectScale = (scale: number) => {
    const clamped = Math.round(Math.min(1.5, Math.max(0.75, scale)) * 100) / 100;
    applyUiScale(clamped);
    void updatePreferences({ uiScale: clamped });
  };

  const handleSelectAgent = async (agentId: ChatAgentId) => {
    await updatePreferences({
      chat: { ...preferences.chat, agent: agentId },
    });
    void switchAgent(agentId, activeSave?.careerKey ?? null);
  };

  const handleRunDoctor = async () => {
    setDoctorLoading(true);
    try {
      const report = await ipc.manageDoctor();
      setDoctorReport(report);
    } catch (err) {
      toast.error(`${L("Bridge doctor failed", "Erro no diagnóstico")}: ${String(err)}`);
    } finally {
      setDoctorLoading(false);
    }
  };

  const handleInstallPlugin = async (dryRun = false) => {
    setPluginLoading(true);
    try {
      const res = await ipc.manageSetupPlugin(dryRun);
      setPluginResult(res);
      toast.success(res.message);
    } catch (err) {
      toast.error(`${L("Plugin setup failed", "Erro ao instalar plugin")}: ${String(err)}`);
    } finally {
      setPluginLoading(false);
    }
  };

  const handleChooseGraphicsFolder = async () => {
    setRescanLoading(true);
    try {
      const res = await ipc.graphicsChooseFolder();
      if (res.folder) {
        setRescanResult({ scannedPacks: res.scannedPacks, totalAssets: res.totalAssets });
        const nextFolders = Array.from(new Set([res.folder, ...preferences.graphicsFolders]));
        await updatePreferences({ graphicsFolders: nextFolders });
        toast.success(
          isPt
            ? `Pasta selecionada · ${res.scannedPacks} pack(s) · ${res.totalAssets.toLocaleString()} ativos.`
            : `Folder selected · ${res.scannedPacks} pack(s) · ${res.totalAssets.toLocaleString()} assets indexed.`
        );
      }
    } catch (err) {
      toast.error(`${L("Could not choose graphics folder", "Erro ao escolher pasta de gráficos")}: ${String(err)}`);
    } finally {
      setRescanLoading(false);
    }
  };

  const handleRescanGraphics = async () => {
    setRescanLoading(true);
    try {
      const res = await ipc.graphicsRescan();
      setRescanResult(res);
      toast.success(
        isPt
          ? `${res.scannedPacks} pack(s) analisados · ${res.totalAssets.toLocaleString()} ativos.`
          : `Scanned ${res.scannedPacks} pack(s) · ${res.totalAssets.toLocaleString()} assets indexed.`
      );
    } catch (err) {
      toast.error(`${L("Graphics rescan failed", "Erro ao reanalisar gráficos")}: ${String(err)}`);
    } finally {
      setRescanLoading(false);
    }
  };

  const fallbackAgents: {
    id: ChatAgentId;
    name: string;
    command: string;
    note: string;
  }[] = [
    { id: "opencode", name: "OpenCode", command: "opencode acp", note: L("Multi-provider ACP agent", "Agente ACP multi-fornecedor") },
    { id: "claude", name: "Claude Code", command: "claude-agent-acp", note: "Anthropic Claude ACP" },
    { id: "codex", name: "Codex", command: "codex-acp", note: "OpenAI Codex ACP" },
    { id: "gemini", name: "Gemini", command: "agy acp", note: "Google Gemini ACP" },
    { id: "pi", name: "Pi", command: "pi-acp", note: "Pi ACP" },
    { id: "custom", name: "Custom", command: preferences.chat.customCommand || "", note: L("Custom ACP command", "Comando ACP personalizado") },
  ];

  const agentCards = fallbackAgents.map((fb) => {
    const live = chatAgents.find((a) => a.id === fb.id);
    return {
      id: fb.id,
      name: live?.name ?? fb.name,
      command: live?.command ?? fb.command,
      available: live?.available ?? (fb.id === "custom"),
      version: live?.version ?? null,
      note: live?.note ?? fb.note,
    };
  });

  const liveDatePreview = formatReferenceTimestamp(
    preferences.dateStyle,
    preferences.timeStyle,
    preferences.seconds,
    preferences.zone
  );

  const sampleValuePreview = formatMoney(45_000_000, {
    currencyCode: preferences.currencyCode,
    scale: preferences.moneyScale,
  });

  const sampleWagePreview = formatWage(85_000, preferences.wagePeriod, {
    currencyCode: preferences.currencyCode,
    scale: preferences.moneyScale,
  });

  return (
    <div className="flex h-full min-h-0 overflow-hidden">
      {/* Left Master Category Nav */}
      <aside className="flex w-64 shrink-0 flex-col border-r border-border bg-[var(--bg-surface)] p-3">
        <div className="mb-3 px-2">
          <h2 className="text-sm font-semibold tracking-tight text-foreground">
            {t("view.settings")}
          </h2>
          <p className="text-[11px] text-muted-foreground">
            {L("Preferences & local runtime", "Preferências e sistema local")}
          </p>
        </div>

        <nav className="flex flex-1 flex-col gap-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = section === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setSection(item.id)}
                className={cn(
                  "flex items-center gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors",
                  active
                    ? "border-emerald-500/40 bg-emerald-500/12 text-foreground"
                    : "border-transparent text-muted-foreground hover:bg-muted/50 hover:text-foreground"
                )}
              >
                <Icon
                  className={cn(
                    "size-4 shrink-0",
                    active ? "text-emerald-600 dark:text-emerald-400" : "text-muted-foreground"
                  )}
                />
                <div className="min-w-0">
                  <div className="truncate text-xs font-medium">{item.label}</div>
                  <div className="truncate text-[10px] text-muted-foreground">
                    {item.subtitle}
                  </div>
                </div>
              </button>
            );
          })}
        </nav>

        <div className="mt-3 flex items-center justify-between border-t border-border pt-2.5 px-2 text-[11px] text-muted-foreground">
          <span>Scoutr</span>
          <Badge variant="outline" className="font-mono text-[10px] tabular-nums">
            v{appVersion}
          </Badge>
        </div>
      </aside>

      {/* Right Focused Detail Panel */}
      <main className="min-h-0 flex-1 overflow-y-auto p-6">
        <div className="mx-auto flex max-w-3xl flex-col gap-4">
          {/* 1. General & Language */}
          {section === "general" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("General & Language", "Geral & Idioma")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Choose interface language and control how saves are imported into your local catalog.",
                    "Escolhe o idioma da interface e controla como as gravações são importadas no catálogo local."
                  )}
                </p>
              </div>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Interface Language", "Idioma da Interface")}</CardTitle>
                  <CardDescription className="text-xs">
                    {L("Switches all labels, tooltips, and status indicators immediately.", "Altera todos os textos e indicadores imediatamente.")}
                  </CardDescription>
                </CardHeader>
                <CardContent className="grid grid-cols-2 gap-3">
                  {(
                    [
                      { id: "en", title: "English", sub: "Default international FM terminology" },
                      { id: "pt", title: "Português (PT)", sub: "Terminologia em português europeu" },
                    ] as const
                  ).map((opt) => {
                    const active = preferences.language === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => void updatePreferences({ language: opt.id })}
                        className={cn(
                          "flex flex-col gap-1 rounded-xl border p-3 text-left transition-colors",
                          active
                            ? "border-emerald-500/50 bg-emerald-500/10"
                            : "border-border bg-[var(--bg-canvas)] hover:bg-muted/40"
                        )}
                      >
                        <div className="flex items-center justify-between">
                          <span className="text-xs font-semibold text-foreground">{opt.title}</span>
                          {active && <CheckCircle2 className="size-3.5 text-emerald-400" />}
                        </div>
                        <span className="text-[11px] text-muted-foreground">{opt.sub}</span>
                      </button>
                    );
                  })}
                </CardContent>
              </Card>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Automatic Save Import", "Importação Automática")}</CardTitle>
                </CardHeader>
                <CardContent className="flex flex-col gap-3">
                  <div className="flex items-start justify-between gap-4">
                    <div className="flex flex-col gap-1">
                      <span className="text-xs font-medium text-foreground">
                        {L("Auto-import modified saves on detection", "Importar automaticamente gravações alteradas")}
                      </span>
                      <p className="text-[11px] leading-relaxed text-muted-foreground">
                        {L(
                          "Disk-cost note: each imported snapshot stores a full decoded SQLite snapshot (~30–120 MB depending on database size). Keep this off if you save frequently and prefer manual updates or prune old snapshots regularly.",
                          "Nota de espaço em disco: cada snapshot importado guarda uma cópia SQLite descodificada (~30–120 MB consoante a base de dados). Mantém desativado se gravas com frequência e preferes importar manualmente."
                        )}
                      </p>
                    </div>
                    <Switch
                      checked={preferences.autoImport}
                      onCheckedChange={(checked) => void updatePreferences({ autoImport: checked })}
                    />
                  </div>
                </CardContent>
              </Card>
            </>
          )}

          {/* 2. Appearance */}
          {section === "appearance" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("Appearance", "Aparência")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Customize theme polarity and interface scaling. Changes apply live.",
                    "Personaliza o tema e a escala da interface. As alterações aplicam-se em tempo real."
                  )}
                </p>
              </div>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Theme", "Tema")}</CardTitle>
                </CardHeader>
                <CardContent className="grid grid-cols-3 gap-3">
                  {(
                    [
                      { id: "system", label: L("System", "Sistema"), icon: Monitor },
                      { id: "dark", label: L("Dark", "Escuro"), icon: Moon },
                      { id: "light", label: L("Light", "Claro"), icon: Sun },
                    ] as const
                  ).map((item) => {
                    const Icon = item.icon;
                    const active = preferences.theme === item.id;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        onClick={() => handleSelectTheme(item.id)}
                        className={cn(
                          "flex flex-col items-center gap-2 rounded-xl border p-4 text-xs transition-colors",
                          active
                            ? "border-emerald-500/50 bg-emerald-500/10 text-foreground"
                            : "border-border bg-[var(--bg-canvas)] text-muted-foreground hover:bg-muted/40 hover:text-foreground"
                        )}
                      >
                        <Icon className={cn("size-5", active && "text-emerald-400")} />
                        <span className="font-medium">{item.label}</span>
                      </button>
                    );
                  })}
                </CardContent>
              </Card>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <div className="flex items-center justify-between">
                    <CardTitle className="text-sm">{L("Interface Scale", "Escala da Interface")}</CardTitle>
                    <Badge variant="outline" className="tabular-nums text-xs">
                      {Math.round(preferences.uiScale * 100)}%
                    </Badge>
                  </div>
                  <CardDescription className="text-xs">
                    {L("Adjust density between 75% and 150%.", "Ajusta a densidade entre 75% e 150%.")}
                  </CardDescription>
                </CardHeader>
                <CardContent className="flex flex-col gap-3">
                  <div className="flex flex-wrap gap-1.5">
                    {SCALE_PRESETS.map((preset) => {
                      const active = Math.abs(preferences.uiScale - preset) < 0.01;
                      return (
                        <Button
                          key={preset}
                          size="xs"
                          variant={active ? "default" : "outline"}
                          onClick={() => handleSelectScale(preset)}
                          className="tabular-nums"
                        >
                          {Math.round(preset * 100)}%
                        </Button>
                      );
                    })}
                  </div>
                  <input
                    type="range"
                    min={0.75}
                    max={1.5}
                    step={0.05}
                    value={preferences.uiScale}
                    onChange={(e) => handleSelectScale(Number(e.target.value))}
                    className="w-full accent-emerald-500"
                  />
                </CardContent>
              </Card>
            </>
          )}

          {/* 3. Dates & Money */}
          {section === "dates_money" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("Dates & Money", "Datas & Moeda")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Control date/time formatting, currency symbol, scale factor, and wage period display.",
                    "Configura formatos de data/hora, moeda, escala monetária e período salarial."
                  )}
                </p>
              </div>

              {/* Live Preview Card */}
              <Card className="border-emerald-500/30 bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-xs font-semibold uppercase tracking-wide text-emerald-700 dark:text-emerald-400">
                    {L("Live Format Preview", "Pré-visualização em Tempo Real")}
                  </CardTitle>
                  <CardDescription className="text-[11px]">
                    {L("Reference instant: 17 Aug 2024 14:05:09 UTC", "Instante de referência: 17 Aug 2024 14:05:09 UTC")}
                  </CardDescription>
                </CardHeader>
                <CardContent className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                    <div className="text-[10px] text-muted-foreground">
                      {L("Timestamp", "Data & Hora")}
                    </div>
                    <div className="mt-0.5 text-xs font-semibold tabular-nums text-foreground">
                      {liveDatePreview}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                    <div className="text-[10px] text-muted-foreground">
                      {L("Sample Transfer Value", "Exemplo de Valor")}
                    </div>
                    <div className="mt-0.5 text-xs font-semibold tabular-nums text-emerald-700 dark:text-emerald-400">
                      {sampleValuePreview}
                    </div>
                  </div>
                  <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                    <div className="text-[10px] text-muted-foreground">
                      {L("Sample Wage", "Exemplo de Salário")}
                    </div>
                    <div className="mt-0.5 text-xs font-semibold tabular-nums text-sky-700 dark:text-sky-400">
                      {sampleWagePreview}
                    </div>
                  </div>
                </CardContent>
              </Card>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Dates & Clock", "Datas e Relógio")}</CardTitle>
                </CardHeader>
                <CardContent className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Date Format", "Formato de Data")}
                    </span>
                    <Select
                      value={preferences.dateStyle}
                      onValueChange={(v) => {
                        if (v) void updatePreferences({ dateStyle: v as DateStyle });
                      }}
                    >
                      <SelectTrigger className="w-full text-xs">
                        <SelectValue>{preferences.dateStyle}</SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="european">DD/MM/YYYY (European)</SelectItem>
                        <SelectItem value="iso">YYYY-MM-DD (ISO)</SelectItem>
                        <SelectItem value="american">MM/DD/YYYY (American)</SelectItem>
                        <SelectItem value="long">17 Aug 2024 (Long)</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Time Format", "Formato de Hora")}
                    </span>
                    <Select
                      value={preferences.timeStyle}
                      onValueChange={(v) => {
                        if (v) void updatePreferences({ timeStyle: v as TimeStyle });
                      }}
                    >
                      <SelectTrigger className="w-full text-xs">
                        <SelectValue>
                          {preferences.timeStyle === "twenty_four" ? "24h (14:05)" : "12h (2:05 PM)"}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="twenty_four">24h (14:05)</SelectItem>
                        <SelectItem value="twelve">12h (2:05 PM)</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Timezone", "Fuso Horário")}
                    </span>
                    <Select
                      value={preferences.zone}
                      onValueChange={(v) => {
                        if (v === "local" || v === "utc") void updatePreferences({ zone: v });
                      }}
                    >
                      <SelectTrigger className="w-full text-xs">
                        <SelectValue>
                          {preferences.zone === "utc" ? "UTC" : L("Local System", "Hora Local")}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="local">{L("Local System", "Hora Local")}</SelectItem>
                        <SelectItem value="utc">UTC</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>

                  <div className="flex items-center justify-between rounded-lg border border-border bg-[var(--bg-canvas)] px-3 py-2">
                    <span className="text-xs text-foreground">
                      {L("Show Seconds", "Mostrar Segundos")}
                    </span>
                    <Switch
                      checked={preferences.seconds}
                      onCheckedChange={(checked) => void updatePreferences({ seconds: checked })}
                    />
                  </div>

                  <div className="flex flex-col gap-1 sm:col-span-2">
                    <span className="text-xs text-muted-foreground">
                      {L("Import Timestamp Style", "Estilo da Hora de Importação")}
                    </span>
                    <Select
                      value={preferences.importTime}
                      onValueChange={(v) => {
                        if (v === "relative" || v === "exact") {
                          void updatePreferences({ importTime: v });
                        }
                      }}
                    >
                      <SelectTrigger className="w-full text-xs">
                        <SelectValue>
                          {preferences.importTime === "exact"
                            ? L("Exact date & time", "Data e hora exatas")
                            : L("Relative (e.g. 5m ago)", "Relativo (ex: há 5m)")}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="relative">{L("Relative (e.g. 5m ago)", "Relativo (ex: há 5m)")}</SelectItem>
                        <SelectItem value="exact">{L("Exact date & time", "Data e hora exatas")}</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>
                </CardContent>
              </Card>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Currency & Wages", "Moeda e Salários")}</CardTitle>
                </CardHeader>
                <CardContent className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Currency Symbol / Code", "Moeda")}
                    </span>
                    <Input
                      value={preferences.currencyCode}
                      onChange={(e) => void updatePreferences({ currencyCode: e.target.value })}
                      placeholder="€"
                      className="h-8 text-xs"
                    />
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Scale Factor", "Fator de Escala")}
                    </span>
                    <Input
                      type="number"
                      step={0.05}
                      min={0.01}
                      value={preferences.moneyScale}
                      onChange={(e) => {
                        const n = Number(e.target.value);
                        if (Number.isFinite(n) && n > 0) {
                          void updatePreferences({ moneyScale: n });
                        }
                      }}
                      className="h-8 tabular-nums text-xs"
                    />
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-xs text-muted-foreground">
                      {L("Wage Period", "Período Salarial")}
                    </span>
                    <Select
                      value={preferences.wagePeriod}
                      onValueChange={(v) => {
                        if (v) void updatePreferences({ wagePeriod: v as WagePeriod });
                      }}
                    >
                      <SelectTrigger className="w-full text-xs">
                        <SelectValue>{preferences.wagePeriod}</SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="weekly">{L("Weekly (/wk)", "Semanal (/wk)")}</SelectItem>
                        <SelectItem value="monthly">{L("Monthly (/mo)", "Mensal (/mo)")}</SelectItem>
                        <SelectItem value="yearly">{L("Yearly (/yr)", "Anual (/yr)")}</SelectItem>
                        <SelectItem value="as_stored">{L("As Stored", "Como Guardado")}</SelectItem>
                      </SelectContent>
                    </Select>
                  </div>
                </CardContent>
              </Card>
            </>
          )}

          {/* 4. AI Agent & OpenCode */}
          {section === "ai_agent" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("AI Agent & OpenCode", "Agente IA & OpenCode")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Select your preferred ACP coding/tactical agent and manage proposal guardrails.",
                    "Seleciona o agente ACP preferido e configura as regras de propostas de gestão."
                  )}
                </p>
              </div>

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                {agentCards.map((agent) => {
                  const selected =
                    preferences.chat.agent === agent.id || activeAgent === agent.id;
                  const isRecommended = agent.id === "opencode";
                  return (
                    <button
                      key={agent.id}
                      type="button"
                      onClick={() => void handleSelectAgent(agent.id)}
                      className={cn(
                        "flex flex-col gap-1.5 rounded-xl border p-3 text-left transition-colors",
                        selected
                          ? "border-emerald-500/50 bg-emerald-500/10"
                          : "border-border bg-[var(--bg-surface)] hover:bg-muted/40"
                      )}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5">
                          <span className="text-xs font-semibold text-foreground">
                            {agent.name}
                          </span>
                          {isRecommended && (
                            <Badge className="h-4 bg-emerald-500/15 px-1.5 text-[9px] text-emerald-700 dark:text-emerald-300">
                              {L("Recommended", "Recomendado")}
                            </Badge>
                          )}
                        </div>
                        <Badge
                          variant="outline"
                          className={cn(
                            "h-4 px-1.5 text-[9px]",
                            agent.available
                              ? "border-emerald-500/40 text-emerald-700 dark:text-emerald-300"
                              : "border-zinc-500/40 text-muted-foreground"
                          )}
                        >
                          {agent.available ? t("chat.available") : t("chat.unavailable")}
                        </Badge>
                      </div>
                      <div className="font-mono text-[10px] text-muted-foreground">
                        {agent.command || L("(custom command)", "(comando personalizado)")}
                        {agent.version ? ` · v${agent.version}` : ""}
                      </div>
                      <div className="text-[11px] text-muted-foreground">{agent.note}</div>
                    </button>
                  );
                })}
              </div>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">{L("Agent Configuration & Safety", "Configuração e Segurança")}</CardTitle>
                </CardHeader>
                <CardContent className="flex flex-col gap-4">
                  {/* Custom Command */}
                  <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">
                      {L("Custom ACP Command", "Comando ACP Personalizado")}
                    </span>
                    <div className="flex items-center gap-2">
                      <Input
                        value={customCmdDraft}
                        onChange={(e) => setCustomCmdDraft(e.target.value)}
                        placeholder="my-acp-agent --stdio"
                        className="h-8 font-mono text-xs"
                      />
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          void updatePreferences({
                            chat: { ...preferences.chat, customCommand: customCmdDraft.trim() },
                          })
                        }
                      >
                        {L("Save", "Guardar")}
                      </Button>
                    </div>
                    <div className="flex items-start gap-2 rounded-lg border border-amber-500/35 bg-amber-500/10 px-2.5 py-2 text-[11px] text-amber-800 dark:text-amber-200">
                      <ShieldAlert className="mt-0.5 size-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
                      <span>
                        {L(
                          "Unfenced warning: Custom ACP commands run directly as configured without Scoutr's built-in startup permission fence. Only use trusted local binaries.",
                          "Aviso sem barreira: Comandos ACP personalizados correm diretamente sem a proteção inicial do Scoutr. Usa apenas binários locais de confiança."
                        )}
                      </span>
                    </div>
                  </div>

                  <Separator />

                  {/* Claude Login Mode */}
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <div className="text-xs font-medium text-foreground">
                        {L("Claude Code Login Mode", "Modo de Autenticação Claude")}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {L("Choose between Claude subscription auth or API key.", "Escolhe entre subscrição Claude ou chave API.")}
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        size="xs"
                        variant={
                          preferences.chat.claudeLogin === "subscription" ? "default" : "outline"
                        }
                        onClick={() =>
                          void updatePreferences({
                            chat: { ...preferences.chat, claudeLogin: "subscription" },
                          })
                        }
                      >
                        {L("Subscription", "Subscrição")}
                      </Button>
                      <Button
                        size="xs"
                        variant={preferences.chat.claudeLogin === "api_key" ? "default" : "outline"}
                        onClick={() =>
                          void updatePreferences({
                            chat: { ...preferences.chat, claudeLogin: "api_key" },
                          })
                        }
                      >
                        {L("API Key", "Chave API")}
                      </Button>
                    </div>
                  </div>

                  <Separator />

                  {/* Pi Local Models Toggle */}
                  <div className="flex items-center justify-between gap-4">
                    <div>
                      <div className="text-xs font-medium text-foreground">
                        {L("Pi Local Models", "Modelos Locais Pi")}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {L(
                          "Route Pi ACP sessions to your local OpenAI-compatible model endpoint instead of cloud APIs.",
                          "Direciona sessões Pi ACP para o endpoint local compatível com OpenAI em vez de APIs na nuvem."
                        )}
                      </div>
                    </div>
                    <Switch
                      checked={preferences.chat.piLocal}
                      onCheckedChange={(checked) =>
                        void updatePreferences({
                          chat: { ...preferences.chat, piLocal: checked },
                        })
                      }
                    />
                  </div>

                  <Separator />

                  {/* Write Proposals Toggle */}
                  <div className="flex items-center justify-between gap-4">
                    <div>
                      <div className="text-xs font-medium text-foreground">
                        {L("Write Proposals (chat_propose)", "Propostas de Escrita (chat_propose)")}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {L(
                          "Allow the AI assistant to propose Manage actions that open prefilled in the Manage workbench for your manual Preview & Apply.",
                          "Permite ao assistente propor ações que abrem pré-preenchidas no Manage para pré-visualização e aplicação manual."
                        )}
                      </div>
                    </div>
                    <Switch
                      checked={preferences.chat.proposals}
                      onCheckedChange={(checked) =>
                        void updatePreferences({
                          chat: { ...preferences.chat, proposals: checked },
                        })
                      }
                    />
                  </div>

                  {/* Fog of War Sync Note */}
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-[var(--bg-canvas)] px-3 py-2 text-[11px] text-muted-foreground">
                    <span>
                      {L(
                        `Fog of War is currently ${preferences.fogOfWar ? "ON" : "OFF"} and stays synchronized with Live Game Bridge & AI tools.`,
                        `O Nevoeiro de Guerra está ${preferences.fogOfWar ? "ATIVO" : "DESATIVADO"} e sincronizado com a Ponte Live e as ferramentas IA.`
                      )}
                    </span>
                    <Button
                      size="xs"
                      variant="ghost"
                      onClick={() => setSection("live_bridge")}
                    >
                      {L("Configure", "Configurar")}
                    </Button>
                  </div>
                </CardContent>
              </Card>
            </>
          )}

          {/* 5. Live Game Bridge */}
          {section === "live_bridge" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("Live Game Bridge", "Ponte Live do Jogo")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Connect Scoutr to the in-game FmAgent TCP plugin for live state, inbox control, and safe actions.",
                    "Liga o Scoutr ao plugin TCP FmAgent no jogo para estado em tempo real, inbox e ações seguras."
                  )}
                </p>
              </div>

              <Card className="bg-[var(--bg-surface)]">
                <CardContent className="flex flex-col gap-4 pt-4">
                  <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">
                      {L("Bridge Address", "Endereço da Ponte")}
                    </span>
                    <div className="flex items-center gap-2">
                      <Input
                        value={bridgeAddrDraft}
                        onChange={(e) => setBridgeAddrDraft(e.target.value)}
                        placeholder="localhost:27127"
                        className="h-8 font-mono text-xs"
                      />
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          void updatePreferences({ bridgeAddr: bridgeAddrDraft.trim() })
                        }
                      >
                        {L("Save", "Guardar")}
                      </Button>
                    </div>
                  </div>

                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-xs font-medium text-foreground">
                        {L("Auto-poll Live State (4s)", "Auto-poll de Estado Live (4s)")}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {L("Automatically checks connection, live match, and calendar blockers.", "Verifica automaticamente ligação, jogo em curso e bloqueios.")}
                      </div>
                    </div>
                    <Switch
                      checked={preferences.autoPollLive}
                      onCheckedChange={(checked) => void updatePreferences({ autoPollLive: checked })}
                    />
                  </div>

                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-xs font-medium text-foreground">
                        {t("chat.fogOn")}
                      </div>
                      <div className="text-[11px] text-muted-foreground">
                        {L("Hide PA and hidden attributes across views and AI assistant.", "Oculta PA e atributos escondidos nas vistas e no assistente IA.")}
                      </div>
                    </div>
                    <Switch
                      checked={preferences.fogOfWar}
                      onCheckedChange={(checked) => void updatePreferences({ fogOfWar: checked })}
                    />
                  </div>

                  <Separator />

                  {/* Steam Launch Option */}
                  <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">
                      {L("Steam Launch Option (Linux / Proton)", "Opções de Arranque Steam (Linux / Proton)")}
                    </span>
                    <div className="flex items-center gap-2 rounded-lg border border-border bg-[var(--bg-canvas)] px-3 py-2">
                      <code className="min-w-0 flex-1 truncate font-mono text-[11px] text-emerald-700 dark:text-emerald-300">
                        {STEAM_LAUNCH_SNIPPET}
                      </code>
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => {
                          void navigator.clipboard
                            .writeText(STEAM_LAUNCH_SNIPPET)
                            .then(() => toast.success(t("chat.copied")));
                        }}
                      >
                        <Copy className="size-3" />
                        {L("Copy", "Copiar")}
                      </Button>
                    </div>
                  </div>
                </CardContent>
              </Card>

              {/* Bridge Doctor & Plugin Installer */}
              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <CardTitle className="text-sm">
                    {L("Diagnostics & Plugin Setup", "Diagnóstico e Instalação do Plugin")}
                  </CardTitle>
                </CardHeader>
                <CardContent className="flex flex-col gap-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleRunDoctor()}
                      disabled={doctorLoading}
                    >
                      {doctorLoading ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Stethoscope className="size-3.5 text-emerald-400" />
                      )}
                      {L("Check Bridge Setup (Doctor)", "Verificar Ponte (Doctor)")}
                    </Button>

                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleInstallPlugin(true)}
                      disabled={pluginLoading}
                    >
                      {pluginLoading ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Wrench className="size-3.5" />
                      )}
                      {L("Preview Setup", "Pré-visualizar Instalação")}
                    </Button>

                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => void handleInstallPlugin(false)}
                      disabled={pluginLoading}
                    >
                      {pluginLoading ? (
                        <Loader2 className="size-3.5 animate-spin" />
                      ) : (
                        <Wrench className="size-3.5" />
                      )}
                      {L("Install / Update Plugin", "Instalar / Atualizar Plugin")}
                    </Button>
                  </div>

                  {pluginResult && (
                    <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200">
                      <div className="font-medium">{pluginResult.message}</div>
                      <div className="mt-0.5 font-mono text-[10px] opacity-80">
                        {pluginResult.path}
                      </div>
                    </div>
                  )}

                  {doctorReport && (
                    <div className="flex flex-col gap-1.5 rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                      {doctorReport.checks.map((chk) => (
                        <div
                          key={chk.name}
                          className="flex items-start justify-between gap-2 border-b border-border/50 pb-1.5 text-xs last:border-b-0 last:pb-0"
                        >
                          <div className="flex items-start gap-2">
                            {chk.status === "ok" ? (
                              <CheckCircle2 className="mt-0.5 size-3.5 shrink-0 text-emerald-400" />
                            ) : chk.status === "warn" ? (
                              <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-amber-400" />
                            ) : (
                              <XCircle className="mt-0.5 size-3.5 shrink-0 text-rose-400" />
                            )}
                            <div>
                              <div className="font-medium text-foreground">{chk.name}</div>
                              <div className="text-[11px] text-muted-foreground">{chk.detail}</div>
                            </div>
                          </div>
                          <Badge
                            variant="outline"
                            className={cn(
                              "text-[10px] uppercase",
                              chk.status === "ok"
                                ? "border-emerald-500/40 text-emerald-700 dark:text-emerald-300"
                                : chk.status === "warn"
                                  ? "border-amber-500/40 text-amber-700 dark:text-amber-300"
                                  : "border-rose-500/40 text-rose-700 dark:text-rose-300"
                            )}
                          >
                            {chk.status === "error" ? "FAIL" : chk.status.toUpperCase()}
                          </Badge>
                        </div>
                      ))}
                    </div>
                  )}
                </CardContent>
              </Card>
            </>
          )}

          {/* 6. Graphics & Local Data */}
          {section === "graphics_data" && (
            <>
              <div>
                <h3 className="text-base font-semibold text-foreground">
                  {L("Graphics & Local Data", "Gráficos & Dados Locais")}
                </h3>
                <p className="text-xs text-muted-foreground">
                  {L(
                    "Manage facepacks, club badges, and inspect local SQLite catalog metadata.",
                    "Gere packs de fotos, emblemas e inspeciona metadados do catálogo local SQLite."
                  )}
                </p>
              </div>

              <Card className="bg-[var(--bg-surface)]">
                <CardHeader className="pb-2">
                  <div className="flex items-center justify-between">
                    <CardTitle className="flex items-center gap-1.5 text-sm">
                      <ImageIcon className="size-4 text-sky-400" />
                      {L("Graphics Packs", "Packs de Gráficos")}
                    </CardTitle>
                    <div className="flex items-center gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => void handleChooseGraphicsFolder()}
                        disabled={rescanLoading}
                      >
                        <FolderOpen className="size-3.5" />
                        {L("Choose Folder", "Escolher Pasta")}
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => void handleRescanGraphics()}
                        disabled={rescanLoading}
                      >
                        {rescanLoading ? (
                          <Loader2 className="size-3.5 animate-spin" />
                        ) : (
                          <FolderSync className="size-3.5" />
                        )}
                        {L("Rescan Graphics", "Reanalisar Gráficos")}
                      </Button>
                    </div>
                  </div>
                  <CardDescription className="text-xs">
                    {L(
                      "Scoutr indexes Football Manager graphics directories for player portraits, club crests, and competition badges.",
                      "O Scoutr indexa pastas gráficas do FM para retratos de jogadores, emblemas de clubes e competições."
                    )}
                  </CardDescription>
                </CardHeader>
                <CardContent className="flex flex-col gap-2.5 text-xs">
                  {preferences.graphicsFolders.length === 0 ? (
                    <div className="rounded-lg border border-dashed border-border px-3 py-2.5 text-muted-foreground">
                      {L(
                        "Using automatic default Football Manager graphics folder detection.",
                        "A usar deteção automática da pasta graphics padrão do Football Manager."
                      )}
                    </div>
                  ) : (
                    <div className="flex flex-col gap-1">
                      {preferences.graphicsFolders.map((folder) => (
                        <div
                          key={folder}
                          className="truncate rounded-md border border-border bg-[var(--bg-canvas)] px-2.5 py-1.5 font-mono text-[11px] text-foreground"
                        >
                          {folder}
                        </div>
                      ))}
                    </div>
                  )}

                  {rescanResult && (
                    <div className="flex items-center gap-3 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 tabular-nums text-emerald-800 dark:text-emerald-200">
                      <CheckCircle2 className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                      <span>
                        {isPt
                          ? `${rescanResult.scannedPacks} pack(s) encontrados · ${rescanResult.totalAssets.toLocaleString()} imagens indexadas.`
                          : `${rescanResult.scannedPacks} pack(s) found · ${rescanResult.totalAssets.toLocaleString()} assets indexed.`}
                      </span>
                    </div>
                  )}
                </CardContent>
              </Card>

              {/* Collapsible Technical Details */}
              <Collapsible open={techOpen} onOpenChange={setTechOpen}>
                <Card className="bg-[var(--bg-surface)]">
                  <CardHeader className="pb-2">
                    <CollapsibleTrigger className="flex w-full items-center justify-between text-left">
                      <div className="flex items-center gap-2">
                        <Database className="size-4 text-muted-foreground" />
                        <CardTitle className="text-sm">
                          {L("Technical Details", "Detalhes Técnicos")}
                        </CardTitle>
                      </div>
                      <ChevronDown
                        className={cn(
                          "size-4 text-muted-foreground transition-transform",
                          techOpen && "rotate-180"
                        )}
                      />
                    </CollapsibleTrigger>
                  </CardHeader>
                  <CollapsibleContent>
                    <CardContent className="flex flex-col gap-2.5 pt-1 text-xs">
                      <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-[var(--bg-canvas)] px-3 py-2">
                        <div className="min-w-0">
                          <div className="text-[10px] text-muted-foreground">
                            {L("Catalog Path", "Caminho do Catálogo")}
                          </div>
                          <div className="truncate font-mono text-[11px] text-foreground">
                            {catalogPath || "—"}
                          </div>
                        </div>
                        {catalogPath && (
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            onClick={() => {
                              void navigator.clipboard
                                .writeText(catalogPath)
                                .then(() => toast.success(t("chat.copied")));
                            }}
                          >
                            <Copy className="size-3" />
                          </Button>
                        )}
                      </div>

                      <div className="grid grid-cols-3 gap-2">
                        <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                          <div className="text-[10px] text-muted-foreground">
                            {L("Indexed Snapshots", "Snapshots")}
                          </div>
                          <div className="mt-0.5 text-sm font-semibold tabular-nums text-foreground">
                            {snapshotCount.toLocaleString()}
                          </div>
                        </div>
                        <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                          <div className="text-[10px] text-muted-foreground">
                            {L("Runtime", "Ambiente")}
                          </div>
                          <div className="mt-0.5 text-sm font-semibold text-foreground">
                            {isTauriRuntime() ? "Tauri" : "Web Preview"}
                          </div>
                        </div>
                        <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5">
                          <div className="text-[10px] text-muted-foreground">
                            {L("App Version", "Versão")}
                          </div>
                          <div className="mt-0.5 font-mono text-sm font-semibold tabular-nums text-emerald-400">
                            v{appVersion}
                          </div>
                        </div>
                      </div>
                    </CardContent>
                  </CollapsibleContent>
                </Card>
              </Collapsible>
            </>
          )}
        </div>
      </main>
    </div>
  );
}
