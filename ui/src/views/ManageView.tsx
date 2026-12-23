import * as React from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Activity,
  AlertTriangle,
  ArrowLeftRight,
  Briefcase,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Clock,
  Code2,
  Coins,
  Compass,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  FastForward,
  FileText,
  FolderInput,
  HardDrive,
  History,
  Inbox,
  Loader2,
  Lock,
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
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Star,
  Target,
  Trophy,
  UserCheck,
  Users,
  Wrench,
  X,
  XCircle,
  Zap,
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

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

type DomainTabId =
  | "inbox"
  | "career"
  | "tactics"
  | "matchday"
  | "squad"
  | "transfers"
  | "recruitment"
  | "finances"
  | "staff"
  | "training"
  | "savetools"
  | "diagnostics";

type AccessFilter = "all" | "read" | "write" | "live";
type InboxFilterMode = "all" | "unread" | "important";

interface InboxMessageItem {
  id: string;
  index: number;
  subject: string;
  sender: string;
  date: string;
  body: string;
  unread: boolean;
  important: boolean;
  isDecision: boolean;
  actions: string[];
  raw: Record<string, unknown>;
}

interface InboxReplyOption {
  id: string;
  optionIndex: number;
  label: string;
  description?: string;
  silent?: boolean;
  requiresConfirmation?: boolean;
  payload: Record<string, unknown>;
}

interface InboxAdviceItem {
  index: number;
  group: string;
  subject: string;
  detail: string;
  advice: string;
  action: string;
  appliesAtOnce: boolean;
  done: boolean;
}

interface InboxAdviceCard {
  topic: string;
  provider: string;
  role: string;
  items: InboxAdviceItem[];
}

interface InboxViewDetails {
  body: string | null;
  sender: string | null;
  actions: string[];
  texts: { name: string; text: string }[];
  advice: InboxAdviceCard[];
  complete?: boolean;
  raw: unknown;
}

interface InboxReadDetails {
  body: string | null;
  actions: string[];
  attachments: string[];
  hasSuggestion: boolean;
  raw: unknown;
}

interface PreviewGateState {
  toolName: string;
  argsKey: string;
  plannedCount: number | null;
  summary: string;
  result: ManageActionResultDto;
}

interface PendingInboxActionGate {
  tool: "game_inbox_mark" | "game_inbox_open_action" | "game_advice_apply";
  label: string;
  args: Record<string, unknown>;
  argsKey: string;
  plannedCount: number | null;
  previewResult: ManageActionResultDto;
}

interface QuickFlowPreviewState {
  key: string;
  toolName: string;
  label: string;
  args: Record<string, unknown>;
  argsKey: string;
  plannedCount: number | null;
  result: ManageActionResultDto;
}

interface RunHistoryItem {
  id: string;
  timestamp: number;
  result: ManageActionResultDto;
  args: Record<string, unknown>;
}

interface QuickWorkflowDef {
  toolName: string;
  fallbackNames?: string[];
  labelEn: string;
  labelPt: string;
  hintEn: string;
  hintPt: string;
  defaultArgs?: Record<string, unknown>;
}

// ---------------------------------------------------------------------------
// Domain Classification & Diagnostic Filtering
// ---------------------------------------------------------------------------

const TRANSFER_TOOL_NAMES = new Set([
  "game_transfer_offer",
  "game_transfer_offer_withdraw",
  "game_transfer_status",
  "game_trade_offer",
  "game_contract_negotiate",
  "game_expiring_contracts_read",
  "game_player_offer_to_clubs",
  "game_loan_recall",
  "game_clause_activate",
  "game_transfer_activity_read",
  "game_transfer_clauses_read",
  "game_transfer_history_read",
  "game_work_permit_read",
  "game_trial_read",
  "save_transfers_search",
]);

const MEDICAL_TOOL_NAMES = new Set(["game_medical_read", "game_medical_manage"]);

const MATCHDAY_TOOL_NAMES = new Set([
  "game_opponent_report_read",
  "game_opposition_report_read",
  "game_press_conference",
]);

const CAREER_TOOL_NAMES = new Set(["game_meeting"]);

const LIVE_MATCH_INTERNAL_TOOLS = new Set([
  "game_match_sub",
  "game_match_tactics",
  "game_match_shout",
  "game_match_stats_read",
]);

function isDiagnosticTool(tool: ManageToolDto): boolean {
  if (tool.backend === "desktop" || tool.backend === "server") return true;
  if (tool.domain?.toLowerCase() === "diagnostics") return true;
  if (tool.category.toLowerCase().includes("diagnostic")) return true;
  const n = tool.name.toLowerCase();
  return (
    n.startsWith("game_ui_") ||
    n.startsWith("game_bridge_") ||
    n.startsWith("game_debug_") ||
    n.startsWith("desktop_") ||
    n.startsWith("server_") ||
    n === "game_event_log"
  );
}

function toolRequiresLiveConnection(tool: ManageToolDto): boolean {
  if (tool.name === "game_launch") return false;
  if (tool.backend === "save" || tool.backend === "desktop" || tool.backend === "server") {
    return false;
  }
  if (tool.backend === "game") return true;
  if (tool.name.startsWith("save_")) return false;
  return Boolean(tool.requiresLive);
}

function classifyToolDomain(tool: ManageToolDto): DomainTabId {
  if (isDiagnosticTool(tool)) return "diagnostics";
  if (TRANSFER_TOOL_NAMES.has(tool.name)) return "transfers";
  if (MEDICAL_TOOL_NAMES.has(tool.name)) return "training";
  if (MATCHDAY_TOOL_NAMES.has(tool.name)) return "matchday";
  if (CAREER_TOOL_NAMES.has(tool.name)) return "career";

  const domain = (tool.domain ?? "").trim().toLowerCase();
  if (domain) {
    switch (domain) {
      case "inbox":
        return "inbox";
      case "career":
        return "career";
      case "tactics":
        return "tactics";
      case "match-day":
      case "matchday":
      case "match_day":
        return "matchday";
      case "squad":
        return "squad";
      case "transfers":
        return "transfers";
      case "recruitment":
        return "recruitment";
      case "club":
      case "finances":
        return "finances";
      case "staff":
        return "staff";
      case "training":
        return "training";
      case "save-tools":
      case "savetools":
      case "save_tools":
        return "savetools";
      case "diagnostics":
        return "diagnostics";
      default:
        break;
    }
  }

  const hay = `${tool.domainLabel ?? ""} ${tool.category} ${tool.name} ${tool.title}`.toLowerCase();
  if (hay.includes("inbox") || hay.includes("advice") || hay.includes("meeting") || hay.includes("press")) {
    return "inbox";
  }
  if (
    hay.includes("career") ||
    hay.includes("holiday") ||
    hay.includes("job_market") ||
    hay.includes("friendly") ||
    hay.includes("launch") ||
    hay.includes("continue") ||
    hay.includes("advance")
  ) {
    return "career";
  }
  if (hay.includes("tactic") || hay.includes("formation") || hay.includes("set_piece") || hay.includes("penalt") || hay.includes("role")) {
    return "tactics";
  }
  if (hay.includes("match") || hay.includes("lineup") || hay.includes("team_sheet") || hay.includes("team_talk") || hay.includes("quick_pick")) {
    return "matchday";
  }
  if (hay.includes("train") || hay.includes("mentor") || hay.includes("medical") || hay.includes("injur")) {
    return "training";
  }
  if (hay.includes("transfer") || hay.includes("offer") || hay.includes("contract") || hay.includes("clause") || hay.includes("loan_recall") || hay.includes("trade_offer")) {
    return "transfers";
  }
  if (hay.includes("scout") || hay.includes("shortlist") || hay.includes("recruit") || hay.includes("transferroom") || hay.includes("agent_offer")) {
    return "recruitment";
  }
  if (hay.includes("staff") || hay.includes("advert") || hay.includes("responsibilit")) {
    return "staff";
  }
  if (hay.includes("financ") || hay.includes("budget") || hay.includes("board") || hay.includes("club") || hay.includes("facilit") || hay.includes("standing") || hay.includes("supporter") || hay.includes("affiliate")) {
    return "finances";
  }
  if (hay.includes("squad") || hay.includes("player") || hay.includes("captain") || hay.includes("promise") || hay.includes("international") || hay.includes("discipline") || hay.includes("youth")) {
    return "squad";
  }
  return "savetools";
}

// ---------------------------------------------------------------------------
// Curated Quick Workflows per Domain Board
// ---------------------------------------------------------------------------

const DOMAIN_QUICK_WORKFLOWS: Partial<Record<DomainTabId, QuickWorkflowDef[]>> = {
  career: [
    {
      toolName: "game_state",
      labelEn: "Game State",
      labelPt: "Estado do Jogo",
      hintEn: "Check active screen, date and flow state",
      hintPt: "Ver ecrã ativo, data e estado de fluxo",
    },
    {
      toolName: "game_career_manage",
      labelEn: "My Career & Contract",
      labelPt: "Carreira e Contrato",
      hintEn: "Inspect job security and manager contract",
      hintPt: "Consultar segurança no cargo e contrato",
    },
    {
      toolName: "game_job_market_read",
      labelEn: "Job Market",
      labelPt: "Mercado de Emprego",
      hintEn: "Browse open club and national positions",
      hintPt: "Explorar vagas em clubes e seleções",
    },
    {
      toolName: "game_holiday_go",
      labelEn: "Go on Holiday",
      labelPt: "Ir de Férias",
      hintEn: "Preview holiday settings before applying",
      hintPt: "Pré-visualizar férias antes de aplicar",
    },
    {
      toolName: "game_friendly_arrange",
      labelEn: "Arrange Friendly",
      labelPt: "Marcar Amigável",
      hintEn: "Schedule a friendly match via preview",
      hintPt: "Agendar jogo amigável com pré-visualização",
    },
  ],
  tactics: [
    {
      toolName: "save_tactics_read",
      labelEn: "Read Tactics",
      labelPt: "Ler Tática",
      hintEn: "Inspect active formation and instructions from save",
      hintPt: "Ler formação e instruções ativas do save",
    },
    {
      toolName: "game_tactic_effectiveness_read",
      labelEn: "Tactical Effectiveness",
      labelPt: "Eficácia Tática",
      hintEn: "Read live familiarity and tactical strengths",
      hintPt: "Ler familiaridade e eficácia tática em direto",
    },
    {
      toolName: "game_set_pieces_manage",
      labelEn: "Set Pieces",
      labelPt: "Bolas Paradas",
      hintEn: "Inspect or preview corner, free-kick and throw-in setup",
      hintPt: "Consultar ou pré-visualizar cantos, livres e lançamentos",
    },
    {
      toolName: "game_team_instructions_read",
      labelEn: "Team Instructions",
      labelPt: "Instruções de Equipa",
      hintEn: "Read in-possession, transition and out-of-possession rules",
      hintPt: "Ler instruções com bola, transição e sem bola",
    },
    {
      toolName: "game_roles_read",
      labelEn: "Player Roles",
      labelPt: "Funções dos Jogadores",
      hintEn: "Inspect roles and duties across the starting XI",
      hintPt: "Consultar funções e tarefas do onze inicial",
    },
    {
      toolName: "game_tactics_advice_read",
      labelEn: "Tactical Advice",
      labelPt: "Conselhos Táticos",
      hintEn: "Read staff recommendations for current tactic",
      hintPt: "Ler recomendações da equipa técnica",
    },
  ],
  matchday: [
    {
      toolName: "game_match_play",
      labelEn: "Simulate Match",
      labelPt: "Simular Jogo",
      hintEn: "Instant-result match simulation (ADR 0014) — Preview first",
      hintPt: "Simulação de resultado imediato (ADR 0014) — Pré-visualizar primeiro",
    },
    {
      toolName: "game_opponent_report_read",
      labelEn: "Opponent Report",
      labelPt: "Relatório Adversário",
      hintEn: "Inspect next opponent's shape, threats and weaknesses",
      hintPt: "Analisar sistema, ameaças e fragilidades do adversário",
    },
    {
      toolName: "game_team_sheet",
      fallbackNames: ["game_team_sheet_read"],
      labelEn: "Team Sheet",
      labelPt: "Ficha de Jogo",
      hintEn: "Read match-day selection, bench and availability",
      hintPt: "Consultar convocatória, banco e disponibilidade",
    },
    {
      toolName: "game_lineup_read",
      labelEn: "Read Lineup",
      labelPt: "Ler Onze Inicial",
      hintEn: "Inspect bound starting XI and bench slots",
      hintPt: "Ver onze inicial e suplentes configurados",
    },
    {
      toolName: "game_press_conference",
      labelEn: "Press Conference",
      labelPt: "Conferência de Imprensa",
      hintEn: "Inspect questions and preview responses",
      hintPt: "Consultar perguntas e pré-visualizar respostas",
    },
    {
      toolName: "save_next_match",
      labelEn: "Next Match",
      labelPt: "Próximo Jogo",
      hintEn: "Read fixture details from imported save snapshot",
      hintPt: "Consultar detalhes do próximo jogo no save",
    },
  ],
  squad: [
    {
      toolName: "save_squad_list",
      labelEn: "Save Squad List",
      labelPt: "Plantel do Save",
      hintEn: "Read full squad roster from active save",
      hintPt: "Ler plantel completo a partir do save ativo",
    },
    {
      toolName: "game_squad_dynamics_read",
      labelEn: "Squad Dynamics",
      labelPt: "Dinâmicas do Plantel",
      hintEn: "Check cohesion, morale and dressing-room hierarchy",
      hintPt: "Ver coesão, moral e hierarquia do balneário",
    },
    {
      toolName: "game_squad_planner_read",
      labelEn: "Squad Planner",
      labelPt: "Planeador do Plantel",
      hintEn: "Review positional depth and season planning",
      hintPt: "Rever profundidade por posição e planeamento",
    },
    {
      toolName: "game_promises_read",
      labelEn: "Manager Promises",
      labelPt: "Promessas",
      hintEn: "Track active promises to players and squad",
      hintPt: "Acompanhar promessas ativas a jogadores",
    },
    {
      toolName: "game_loans_read",
      labelEn: "Loans Overview",
      labelPt: "Empréstimos",
      hintEn: "Review players loaned in and out",
      hintPt: "Consultar jogadores emprestados",
    },
    {
      toolName: "game_captains_manage",
      labelEn: "Captains",
      labelPt: "Capitães",
      hintEn: "Inspect captain, vice-captain and leadership candidates",
      hintPt: "Consultar capitão, sub-capitão e líderes",
    },
  ],
  transfers: [
    {
      toolName: "game_transfer_activity_read",
      labelEn: "Incoming & Outgoing Offers",
      labelPt: "Propostas em Curso",
      hintEn: "Read active transfer and loan bids",
      hintPt: "Consultar propostas ativas de transferência e empréstimo",
    },
    {
      toolName: "game_expiring_contracts_read",
      labelEn: "Expiring Contracts",
      labelPt: "Contratos a Expirar",
      hintEn: "Find players entering final contract months",
      hintPt: "Listar jogadores com contrato a terminar",
    },
    {
      toolName: "game_transfer_status",
      labelEn: "Transfer Status",
      labelPt: "Estado de Transferência",
      hintEn: "Preview asking price, transfer or loan status changes",
      hintPt: "Pré-visualizar preço pedido ou disponibilidade",
    },
    {
      toolName: "game_trade_offer",
      labelEn: "Review Offer Card",
      labelPt: "Rever Proposta",
      hintEn: "Inspect or preview counter-offer on open offer",
      hintPt: "Inspecionar ou pré-visualizar contraproposta",
    },
    {
      toolName: "game_contract_negotiate",
      labelEn: "Open Contracts",
      labelPt: "Negociar Contrato",
      hintEn: "Inspect or preview contract negotiation terms",
      hintPt: "Consultar ou pré-visualizar negociação contratual",
    },
    {
      toolName: "game_transfer_clauses_read",
      labelEn: "Transfer Clauses",
      labelPt: "Cláusulas",
      hintEn: "Read active buy-back, sell-on and future clauses",
      hintPt: "Consultar cláusulas de recompra e percentagens",
    },
  ],
  recruitment: [
    {
      toolName: "game_scouting_focus_manage",
      labelEn: "Scouting Focuses",
      labelPt: "Focos de Observação",
      hintEn: "Inspect or preview active recruitment focuses",
      hintPt: "Consultar ou pré-visualizar focos de scouting",
    },
    {
      toolName: "game_scout_reports_read",
      labelEn: "Scout Reports",
      labelPt: "Relatórios de Olheiros",
      hintEn: "Read latest player scouting recommendations",
      hintPt: "Ler recomendações recentes dos olheiros",
    },
    {
      toolName: "game_shortlists_list",
      labelEn: "Shortlists",
      labelPt: "Listas Preferenciais",
      hintEn: "List all named shortlists in the club",
      hintPt: "Listar todas as listas preferenciais do clube",
    },
    {
      toolName: "game_transferroom_read",
      labelEn: "TransferRoom",
      labelPt: "TransferRoom",
      hintEn: "Inspect club pitches and market opportunities",
      hintPt: "Consultar oportunidades e propostas TransferRoom",
    },
    {
      toolName: "game_recruitment_read",
      labelEn: "Recruitment Hub",
      labelPt: "Centro de Recrutamento",
      hintEn: "Overview of scouting budget, window and reports",
      hintPt: "Resumo de orçamento, janela e relatórios",
    },
    {
      toolName: "game_agent_offers_read",
      labelEn: "Agent Offers",
      labelPt: "Propostas de Agentes",
      hintEn: "Read players offered directly by agents",
      hintPt: "Consultar jogadores oferecidos por agentes",
    },
  ],
  finances: [
    {
      toolName: "game_finances_read",
      labelEn: "Finances Summary",
      labelPt: "Resumo Financeiro",
      hintEn: "Read current balance, wage spend and cashflow",
      hintPt: "Ler saldo atual, folha salarial e tesouraria",
    },
    {
      toolName: "game_finances_projection_read",
      labelEn: "Projections",
      labelPt: "Projeções",
      hintEn: "Review 3-year balance and FFP projections",
      hintPt: "Rever projeções financeiras plurianuais",
    },
    {
      toolName: "game_budget_adjust",
      labelEn: "Budgets",
      labelPt: "Orçamentos",
      hintEn: "Preview transfer vs. wage budget slider shift",
      hintPt: "Pré-visualizar ajuste entre transferências e salários",
    },
    {
      toolName: "game_board_requests",
      labelEn: "Board Requests",
      labelPt: "Pedidos à Direção",
      hintEn: "Read available board requests and limits",
      hintPt: "Consultar pedidos disponíveis à direção",
    },
    {
      toolName: "game_club_vision_read",
      labelEn: "Club Vision",
      labelPt: "Visão do Clube",
      hintEn: "Review 5-year plan and board expectations",
      hintPt: "Rever plano a 5 anos e expectativas da direção",
    },
    {
      toolName: "game_club_facilities_read",
      labelEn: "Facilities",
      labelPt: "Instalações",
      hintEn: "Inspect training, youth and stadium ratings",
      hintPt: "Consultar nível de treino, formação e estádio",
    },
  ],
  staff: [
    {
      toolName: "game_staff_responsibilities_read",
      labelEn: "Staff Responsibilities",
      labelPt: "Responsabilidades",
      hintEn: "Read delegation across training, scouting and contracts",
      hintPt: "Ver delegação em treino, scouting e contratos",
    },
    {
      toolName: "game_staff_adverts_manage",
      labelEn: "Job Centre Adverts",
      labelPt: "Anúncios de Emprego",
      hintEn: "Inspect or preview open club staff job adverts",
      hintPt: "Consultar ou pré-visualizar anúncios de vagas",
    },
    {
      toolName: "game_staff_read",
      labelEn: "Club Staff",
      labelPt: "Equipa Técnica",
      hintEn: "Read current coaching, scouting and medical staff",
      hintPt: "Listar treinadores, olheiros e equipa médica",
    },
    {
      toolName: "game_staff_search",
      labelEn: "Search Staff",
      labelPt: "Pesquisar Staff",
      hintEn: "Search available staff candidates live",
      hintPt: "Pesquisar candidatos a equipa técnica em direto",
    },
    {
      toolName: "save_staff_list",
      labelEn: "Save Staff Roster",
      labelPt: "Staff do Save",
      hintEn: "Read club staff snapshot offline from save",
      hintPt: "Ler equipa técnica offline a partir do save",
    },
  ],
  training: [
    {
      toolName: "game_training_schedule_manage",
      labelEn: "Training Schedule",
      labelPt: "Calendário de Treino",
      hintEn: "Inspect or preview weekly training sessions",
      hintPt: "Consultar ou pré-visualizar sessões semanais",
    },
    {
      toolName: "game_individual_training_read",
      labelEn: "Individual Training",
      labelPt: "Treino Individual",
      hintEn: "Read player focus, role training and intensity",
      hintPt: "Ler foco individual, função e intensidade",
    },
    {
      toolName: "game_training_coaches_manage",
      labelEn: "Coaches",
      labelPt: "Preparadores",
      hintEn: "Inspect coaching assignments and workload balance",
      hintPt: "Ver distribuição de preparadores e carga",
    },
    {
      toolName: "game_mentoring_manage",
      labelEn: "Mentoring",
      labelPt: "Mentoria",
      hintEn: "Inspect or preview mentoring groups",
      hintPt: "Consultar ou pré-visualizar grupos de mentoria",
    },
    {
      toolName: "game_medical_read",
      labelEn: "Medical Centre",
      labelPt: "Departamento Médico",
      hintEn: "Read current injuries and injury-risk players",
      hintPt: "Consultar lesões atuais e jogadores em risco",
    },
    {
      toolName: "game_training_intensity_read",
      labelEn: "Training Intensity",
      labelPt: "Intensidade",
      hintEn: "Read automatic rest and intensity rules",
      hintPt: "Ver regras automáticas de descanso e intensidade",
    },
  ],
  savetools: [
    {
      toolName: "save_list",
      labelEn: "List Saves",
      labelPt: "Listar Saves",
      hintEn: "List discovered .fm save files",
      hintPt: "Listar ficheiros .fm descobertos",
    },
    {
      toolName: "save_squad_analyze",
      labelEn: "Analyze Squad",
      labelPt: "Analisar Plantel",
      hintEn: "Run depth, age and role coverage analysis",
      hintPt: "Analisar profundidade, idades e funções",
    },
    {
      toolName: "save_finances_read",
      labelEn: "Save Finances",
      labelPt: "Finanças do Save",
      hintEn: "Read monthly financial history from save",
      hintPt: "Ler histórico financeiro mensal do save",
    },
    {
      toolName: "save_backup_list",
      labelEn: "Save Backups",
      labelPt: "Cópias de Segurança",
      hintEn: "List local save backups available for restore",
      hintPt: "Listar cópias de segurança locais",
    },
    {
      toolName: "save_catalog_list",
      labelEn: "Catalog Snapshots",
      labelPt: "Snapshots do Catálogo",
      hintEn: "List imported snapshots in local catalog",
      hintPt: "Listar snapshots importados no catálogo",
    },
  ],
};

// ---------------------------------------------------------------------------
// Serialization, Preview Gate & Payload Parsing Helpers
// ---------------------------------------------------------------------------

function canonicalizeValue(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(canonicalizeValue);
  }
  if (value && typeof value === "object") {
    const sorted: Record<string, unknown> = {};
    for (const key of Object.keys(value as Record<string, unknown>).sort()) {
      sorted[key] = canonicalizeValue((value as Record<string, unknown>)[key]);
    }
    return sorted;
  }
  return value;
}

function stableSerializeArgs(args: Record<string, unknown>): string {
  return JSON.stringify(canonicalizeValue(args));
}

function extractPlannedCount(payload: unknown): number | null {
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) return null;
  const rec = payload as Record<string, unknown>;
  const direct = rec.planned_count ?? rec.plannedCount;
  if (typeof direct === "number" && Number.isFinite(direct)) return direct;
  for (const key of ["plan", "preview", "summary"]) {
    const sub = rec[key];
    if (sub && typeof sub === "object" && !Array.isArray(sub)) {
      const subRec = sub as Record<string, unknown>;
      const nested = subRec.planned_count ?? subRec.plannedCount;
      if (typeof nested === "number" && Number.isFinite(nested)) return nested;
    }
  }
  return null;
}

function formatSenderValue(val: unknown): string {
  if (!val) return "Club Staff";
  if (typeof val === "string") return val;
  if (typeof val === "object" && !Array.isArray(val)) {
    const rec = val as Record<string, unknown>;
    const name = rec.name ? String(rec.name) : "";
    const job = rec.job ?? rec.role ?? rec.title;
    if (name && job) return `${name} (${String(job)})`;
    if (name) return name;
    if (job) return String(job);
  }
  return String(val);
}

function parseStringArray(val: unknown): string[] {
  if (!Array.isArray(val)) return [];
  return val
    .map((x) => {
      if (typeof x === "string") return x;
      if (x && typeof x === "object") {
        const rec = x as Record<string, unknown>;
        return String(rec.label ?? rec.title ?? rec.text ?? rec.name ?? "");
      }
      return "";
    })
    .filter((s) => s.trim().length > 0);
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
    .map((m, i) => {
      const numericIndex =
        typeof m.index === "number" && Number.isFinite(m.index)
          ? m.index
          : typeof m.index === "string" && m.index.trim() !== "" && !Number.isNaN(Number(m.index))
            ? Number(m.index)
            : i;

      const senderVal = m.sender ?? m.from ?? m.author;
      const actions = parseStringArray(m.actions ?? (m.action ? [m.action] : []));

      return {
        id: String(m.id ?? m.message_id ?? m.uid ?? `msg-${numericIndex}`),
        index: numericIndex,
        subject: String(m.subject ?? m.title ?? m.headline ?? `Message #${numericIndex + 1}`),
        sender: formatSenderValue(senderVal),
        date: String(m.date ?? m.game_date ?? m.time ?? m.sent_at ?? m.age ?? ""),
        body: String(m.body ?? m.content ?? m.text ?? m.preview ?? ""),
        unread: Boolean(m.unread ?? m.is_unread ?? m.read === false),
        important: Boolean(m.important ?? m.is_important ?? m.priority),
        isDecision: Boolean(
          m.requires_response ??
            m.needs_decision ??
            m.is_decision ??
            m.blocker ??
            m.must_respond ??
            m.can_respond ??
            m.has_options
        ),
        actions,
        raw: m,
      };
    });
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
      return {
        id: `opt-${i}`,
        optionIndex: i,
        label: item,
        payload: { option_index: i, label: item },
      };
    }
    const obj = (item && typeof item === "object" ? item : {}) as Record<string, unknown>;
    const optionIndex =
      typeof obj.option_index === "number" && Number.isFinite(obj.option_index)
        ? obj.option_index
        : typeof obj.index === "number" && Number.isFinite(obj.index)
          ? obj.index
          : i;
    return {
      id: String(obj.id ?? obj.option_id ?? optionIndex),
      optionIndex,
      label: String(obj.label ?? obj.text ?? obj.title ?? obj.name ?? `Option ${optionIndex + 1}`),
      description: obj.description ? String(obj.description) : undefined,
      silent: typeof obj.silent === "boolean" ? obj.silent : undefined,
      requiresConfirmation: Boolean(
        obj.requires_confirmation ?? obj.confirmation ?? obj.needs_confirmation
      ),
      payload: obj,
    };
  });
}

function parseInboxReadPayload(payload: unknown): InboxReadDetails {
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
    return { body: null, actions: [], attachments: [], hasSuggestion: false, raw: payload };
  }
  const rec = payload as Record<string, unknown>;
  const msgObj =
    rec.message && typeof rec.message === "object" && !Array.isArray(rec.message)
      ? (rec.message as Record<string, unknown>)
      : rec;
  const bodyCandidate = rec.body ?? msgObj.body ?? rec.content ?? msgObj.content ?? rec.text;
  const actions = parseStringArray(rec.actions ?? msgObj.actions);
  const attachments = parseStringArray(rec.attachments ?? msgObj.attachments);
  const hasSuggestion = Boolean(
    rec.has_suggestion ?? rec.suggestion ?? msgObj.has_suggestion ?? msgObj.suggestion
  );
  return {
    body: typeof bodyCandidate === "string" && bodyCandidate.trim() ? bodyCandidate : null,
    actions,
    attachments,
    hasSuggestion,
    raw: payload,
  };
}

function parseInboxViewPayload(payload: unknown): InboxViewDetails {
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
    return { body: null, sender: null, actions: [], texts: [], advice: [], raw: payload };
  }
  const rec = payload as Record<string, unknown>;
  const body = typeof rec.body === "string" && rec.body.trim() ? rec.body : null;
  const sender = rec.sender ? formatSenderValue(rec.sender) : null;
  const actions = parseStringArray(rec.actions);

  const texts: { name: string; text: string }[] = Array.isArray(rec.texts)
    ? rec.texts
        .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === "object"))
        .map((t) => ({
          name: String(t.name ?? ""),
          text: String(t.text ?? ""),
        }))
        .filter((t) => t.text.trim().length > 0)
    : [];

  const advice: InboxAdviceCard[] = Array.isArray(rec.advice)
    ? rec.advice
        .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === "object"))
        .map((card) => {
          const rawItems = Array.isArray(card.items) ? card.items : [];
          const items: InboxAdviceItem[] = rawItems
            .filter((it): it is Record<string, unknown> => Boolean(it && typeof it === "object"))
            .map((it, idx) => ({
              index: typeof it.index === "number" ? it.index : idx,
              group: String(it.group ?? ""),
              subject: String(it.subject ?? ""),
              detail: String(it.detail ?? ""),
              advice: String(it.advice ?? ""),
              action: String(it.action ?? ""),
              appliesAtOnce: Boolean(it.applies_at_once),
              done: Boolean(it.done),
            }));
          return {
            topic: String(card.topic ?? "Staff Advice"),
            provider: String(card.provider ?? ""),
            role: String(card.role ?? ""),
            items,
          };
        })
    : [];

  return {
    body,
    sender,
    actions,
    texts,
    advice,
    complete: typeof rec.complete === "boolean" ? rec.complete : undefined,
    raw: payload,
  };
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

function buildToolArgs(
  tool: ManageToolDto | null,
  values: Record<string, string | boolean>,
  extraJson: string,
  isPt: boolean
): { ok: true; args: Record<string, unknown> } | { ok: false; error: string } {
  if (!tool) return { ok: false, error: isPt ? "Nenhuma ferramenta selecionada" : "No tool selected" };
  const args: Record<string, unknown> = {};

  for (const param of tool.params) {
    const raw = values[param.name];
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

  if (extraJson.trim()) {
    try {
      const parsed = JSON.parse(extraJson);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        Object.assign(args, parsed);
      } else {
        return {
          ok: false,
          error: isPt
            ? "JSON extra tem de ser um objeto { ... }"
            : "Extra JSON must be an object { ... }",
        };
      }
    } catch (err) {
      return {
        ok: false,
        error: isPt ? `JSON extra inválido: ${String(err)}` : `Invalid extra JSON: ${String(err)}`,
      };
    }
  }

  return { ok: true, args };
}

// ---------------------------------------------------------------------------
// Structured Result Renderer (Key-Value Cards + Readable Tables + Raw JSON)
// ---------------------------------------------------------------------------

function formatCellValue(v: unknown): string {
  if (v === null || v === undefined) return "—";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number") return Number.isInteger(v) ? String(v) : v.toFixed(2);
  if (typeof v === "string") return v.length > 96 ? `${v.slice(0, 93)}...` : v;
  if (Array.isArray(v)) {
    if (v.length === 0) return "[]";
    if (v.every((item) => typeof item === "string" || typeof item === "number")) {
      const joined = v.join(", ");
      return joined.length > 80 ? `${joined.slice(0, 77)}...` : joined;
    }
    return `[${v.length} items]`;
  }
  if (typeof v === "object") {
    const rec = v as Record<string, unknown>;
    if (typeof rec.name === "string") return rec.name;
    if (typeof rec.title === "string") return rec.title;
    if (typeof rec.label === "string") return rec.label;
    const s = JSON.stringify(v);
    return s.length > 80 ? `${s.slice(0, 77)}...` : s;
  }
  return String(v);
}

function humanizeKey(key: string): string {
  return key
    .replace(/_/g, " ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .replace(/\b\w/g, (c) => c.toUpperCase());
}

interface StructuredPayloadViewProps {
  payload: unknown;
  isPt: boolean;
}

function StructuredPayloadView({ payload, isPt }: StructuredPayloadViewProps) {
  const [showRawJson, setShowRawJson] = React.useState(false);
  const tr = (en: string, pt: string) => (isPt ? pt : en);

  if (payload === null || payload === undefined) {
    return (
      <div className="rounded-lg border border-dashed border-border px-3 py-2 text-xs text-muted-foreground">
        {tr("No payload returned.", "Sem dados devolvidos.")}
      </div>
    );
  }

  const isPlainObj = typeof payload === "object" && !Array.isArray(payload);
  const isObjArray =
    Array.isArray(payload) &&
    payload.length > 0 &&
    payload.every((row) => row && typeof row === "object" && !Array.isArray(row));

  const scalarEntries: [string, unknown][] = [];
  const listEntries: [string, string[]][] = [];
  const tableEntries: [string, Record<string, unknown>[]][] = [];
  const nestedObjEntries: [string, Record<string, unknown>][] = [];

  if (isPlainObj) {
    for (const [k, v] of Object.entries(payload as Record<string, unknown>)) {
      if (v === null || v === undefined || typeof v !== "object") {
        scalarEntries.push([k, v]);
      } else if (Array.isArray(v)) {
        if (v.length === 0) {
          scalarEntries.push([k, "0"]);
        } else if (v.every((item) => typeof item === "string" || typeof item === "number")) {
          listEntries.push([k, v.map(String)]);
        } else if (v.every((item) => item && typeof item === "object" && !Array.isArray(item))) {
          tableEntries.push([k, v as Record<string, unknown>[]]);
        } else {
          scalarEntries.push([k, `[${v.length} items]`]);
        }
      } else {
        nestedObjEntries.push([k, v as Record<string, unknown>]);
      }
    }
  } else if (isObjArray) {
    tableEntries.push([tr("Items", "Registos"), payload as Record<string, unknown>[]]);
  } else if (Array.isArray(payload)) {
    listEntries.push([tr("Values", "Valores"), payload.map(formatCellValue)]);
  } else {
    scalarEntries.push([tr("Result", "Resultado"), payload]);
  }

  return (
    <div className="flex flex-col gap-2.5">
      {/* Key-value summary grid */}
      {scalarEntries.length > 0 && (
        <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-3">
          {scalarEntries.slice(0, 18).map(([key, val]) => {
            const isBool = typeof val === "boolean";
            const isNum = typeof val === "number";
            const isPlanned = key === "planned_count" || key === "plannedCount";
            return (
              <div
                key={key}
                className={cn(
                  "flex flex-col gap-0.5 rounded-lg border px-2.5 py-1.5",
                  isPlanned
                    ? "border-emerald-500/40 bg-emerald-500/10"
                    : "border-border/70 bg-[var(--bg-canvas)]"
                )}
              >
                <span className="truncate text-[10px] font-medium text-muted-foreground">
                  {humanizeKey(key)}
                </span>
                {isBool ? (
                  <span
                    className={cn(
                      "text-xs font-semibold",
                      val
                        ? "text-emerald-700 dark:text-emerald-300"
                        : "text-muted-foreground"
                    )}
                  >
                    {val ? tr("Yes", "Sim") : tr("No", "Não")}
                  </span>
                ) : (
                  <span
                    className={cn(
                      "break-words text-xs font-medium text-foreground",
                      isNum && "tabular-nums font-semibold"
                    )}
                  >
                    {formatCellValue(val)}
                  </span>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Nested single objects (compact key-value cards) */}
      {nestedObjEntries.slice(0, 4).map(([key, obj]) => {
        const subEntries = Object.entries(obj).slice(0, 8);
        return (
          <div
            key={key}
            className="rounded-lg border border-border/70 bg-[var(--bg-canvas)] p-2.5"
          >
            <div className="mb-1.5 text-[11px] font-semibold text-foreground">
              {humanizeKey(key)}
            </div>
            <div className="grid grid-cols-2 gap-x-3 gap-y-1 text-[11px] sm:grid-cols-3">
              {subEntries.map(([sk, sv]) => (
                <div key={sk} className="min-w-0">
                  <span className="text-muted-foreground">{humanizeKey(sk)}: </span>
                  <span className="font-medium text-foreground">{formatCellValue(sv)}</span>
                </div>
              ))}
            </div>
          </div>
        );
      })}

      {/* String / scalar chip lists */}
      {listEntries.map(([key, items]) => (
        <div
          key={key}
          className="rounded-lg border border-border/70 bg-[var(--bg-canvas)] p-2.5"
        >
          <div className="mb-1.5 flex items-center justify-between text-[11px] font-semibold text-foreground">
            <span>{humanizeKey(key)}</span>
            <Badge variant="secondary" className="h-4 px-1.5 text-[10px] tabular-nums">
              {items.length}
            </Badge>
          </div>
          <div className="flex flex-wrap gap-1">
            {items.slice(0, 40).map((item, idx) => (
              <Badge
                key={`${key}-${idx}`}
                variant="outline"
                className="max-w-full truncate text-[10px] font-normal text-foreground"
              >
                {item}
              </Badge>
            ))}
            {items.length > 40 && (
              <span className="text-[10px] text-muted-foreground">
                +{items.length - 40} {tr("more", "mais")}
              </span>
            )}
          </div>
        </div>
      ))}

      {/* Structured Tables for Arrays of Objects */}
      {tableEntries.slice(0, 3).map(([key, rows]) => {
        const colSet = new Set<string>();
        for (const r of rows.slice(0, 10)) {
          for (const ck of Object.keys(r)) {
            if (colSet.size < 6) colSet.add(ck);
          }
        }
        const cols = Array.from(colSet);
        const visibleRows = rows.slice(0, 30);
        return (
          <div
            key={key}
            className="overflow-hidden rounded-lg border border-border/70 bg-[var(--bg-canvas)]"
          >
            <div className="flex items-center justify-between border-b border-border/60 bg-[var(--bg-elevated)] px-2.5 py-1.5 text-[11px] font-semibold text-foreground">
              <span>{humanizeKey(key)}</span>
              <span className="text-[10px] font-normal tabular-nums text-muted-foreground">
                {rows.length > visibleRows.length
                  ? `${visibleRows.length} / ${rows.length}`
                  : rows.length}
              </span>
            </div>
            <div className="max-h-56 overflow-auto">
              <table className="w-full border-collapse text-left text-[11px]">
                <thead className="sticky top-0 bg-[var(--bg-elevated)] text-[10px] text-muted-foreground">
                  <tr>
                    {cols.map((col) => (
                      <th key={col} className="border-b border-border/60 px-2.5 py-1 font-medium">
                        {humanizeKey(col)}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/40">
                  {visibleRows.map((row, rIdx) => (
                    <tr key={rIdx} className="hover:bg-muted/30">
                      {cols.map((col) => (
                        <td
                          key={col}
                          className={cn(
                            "max-w-[220px] truncate px-2.5 py-1 text-foreground",
                            typeof row[col] === "number" && "tabular-nums"
                          )}
                          title={formatCellValue(row[col])}
                        >
                          {formatCellValue(row[col])}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        );
      })}

      {/* Collapsible Raw JSON */}
      <div>
        <Button
          type="button"
          size="xs"
          variant="ghost"
          onClick={() => setShowRawJson((prev) => !prev)}
          className="h-6 gap-1 px-1.5 text-[11px] text-muted-foreground"
        >
          {showRawJson ? <ChevronDown className="size-3" /> : <ChevronRight className="size-3" />}
          <Code2 className="size-3" />
          {showRawJson
            ? tr("Hide Raw JSON", "Ocultar JSON Bruto")
            : tr("Show Raw JSON", "Ver JSON Bruto")}
        </Button>
        {showRawJson && (
          <pre className="mt-1.5 max-h-60 overflow-auto rounded-lg border border-border bg-[var(--bg-canvas)] p-2.5 font-mono text-[11px] text-foreground">
            {JSON.stringify(payload, null, 2)}
          </pre>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Main Component
// ---------------------------------------------------------------------------

export default function ManageView() {
  const t = useT();
  const lang = useLanguage();
  const isPt = lang === "pt";
  const tr = React.useCallback((en: string, pt: string) => (isPt ? pt : en), [isPt]);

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

  // Quick Flow state (with P0 Preview -> Apply gate)
  const [quickRunning, setQuickRunning] = React.useState<string | null>(null);
  const [quickPreview, setQuickPreview] = React.useState<QuickFlowPreviewState | null>(null);

  // Domain boards & filtering (default to Inbox, NOT "All Actions")
  const [domainTab, setDomainTab] = React.useState<DomainTabId>("inbox");
  const [showAdvanced, setShowAdvanced] = React.useState(false);
  const [toolSearch, setToolSearch] = React.useState("");
  const [accessFilter, setAccessFilter] = React.useState<AccessFilter>("all");

  // Workbench state + P0 Unified Write Gate
  const [selectedToolName, setSelectedToolName] = React.useState<string | null>(null);
  const [formValues, setFormValues] = React.useState<Record<string, string | boolean>>({});
  const [extraArgsJson, setExtraArgsJson] = React.useState("");
  const [highlightedFromChat, setHighlightedFromChat] = React.useState<string | null>(null);
  const [runningAction, setRunningAction] = React.useState(false);
  const [previewGate, setPreviewGate] = React.useState<PreviewGateState | null>(null);
  const [lastResult, setLastResult] = React.useState<ManageActionResultDto | null>(null);
  const [runHistory, setRunHistory] = React.useState<RunHistoryItem[]>([]);

  // Inbox Split-Pane state
  const [inboxLoading, setInboxLoading] = React.useState(false);
  const [inboxMessages, setInboxMessages] = React.useState<InboxMessageItem[]>([]);
  const [inboxSearch, setInboxSearch] = React.useState("");
  const [inboxFilter, setInboxFilter] = React.useState<InboxFilterMode>("all");
  const [selectedInboxId, setSelectedInboxId] = React.useState<string | null>(null);
  const [inboxRawHint, setInboxRawHint] = React.useState<string | null>(null);

  // Selected Inbox Message details (`game_inbox_read`, `game_inbox_view`, `game_inbox_options`)
  const [inboxReadLoading, setInboxReadLoading] = React.useState(false);
  const [inboxReadDetail, setInboxReadDetail] = React.useState<InboxReadDetails | null>(null);
  const [inboxViewLoading, setInboxViewLoading] = React.useState(false);
  const [inboxViewDetail, setInboxViewDetail] = React.useState<InboxViewDetails | null>(null);

  // Reply options (`game_inbox_options` -> `game_inbox_respond` with strict Preview -> Apply gate)
  const [inboxOptions, setInboxOptions] = React.useState<InboxReplyOption[]>([]);
  const [inboxOptionsLoading, setInboxOptionsLoading] = React.useState(false);
  const [selectedReplyOption, setSelectedReplyOption] = React.useState<InboxReplyOption | null>(null);
  const [inboxAcceptConfirmation, setInboxAcceptConfirmation] = React.useState(false);
  const [inboxReplyGate, setInboxReplyGate] = React.useState<{
    argsKey: string;
    plannedCount: number | null;
    result: ManageActionResultDto;
  } | null>(null);
  const [inboxResponding, setInboxResponding] = React.useState(false);
  const [inboxLastActionResult, setInboxLastActionResult] =
    React.useState<ManageActionResultDto | null>(null);

  // First-class mutating Inbox controls (`game_inbox_mark`, `game_inbox_open_action`, `game_advice_apply`)
  const [inboxActionBusy, setInboxActionBusy] = React.useState<string | null>(null);
  const [inboxPendingGate, setInboxPendingGate] = React.useState<PendingInboxActionGate | null>(
    null
  );
  const [selectedAdviceItems, setSelectedAdviceItems] = React.useState<number[]>([]);
  const [inboxOpenDialogAccept, setInboxOpenDialogAccept] = React.useState(true);

  const toolsListRef = React.useRef<HTMLDivElement>(null);

  const connected = Boolean(liveStatus?.connected);
  const blockers = liveStatus?.blockers ?? [];
  const inLiveMatch = Boolean(liveStatus?.inLiveMatch);
  const bridgeDisplay =
    liveStatus?.bridgeAddr || preferences.bridgeAddr || "localhost:27127";

  // Load full catalog
  React.useEffect(() => {
    let cancelled = false;
    setToolsLoading(true);
    ipc
      .manageCatalog()
      .then((list) => {
        if (!cancelled) {
          setTools(list);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          toast.error(
            `${tr("Failed to load manage catalog", "Erro ao carregar catálogo de ações")}: ${String(err)}`
          );
        }
      })
      .finally(() => {
        if (!cancelled) setToolsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [tr]);

  // Watch pendingManagePrefill from OpenCode chat_propose cards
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
        description: tr(
          "Prefilled parameter from OpenCode proposal",
          "Parâmetro preenchido pelo OpenCode"
        ),
        defaultValue: v,
      }));
      targetTool = {
        name: toolName,
        title: toolName.replace(/_/g, " "),
        category: "Proposal",
        description: tr(
          "Action proposed by OpenCode AI assistant.",
          "Ação proposta pelo assistente OpenCode."
        ),
        mutating: true,
        requiresLive: !toolName.startsWith("save_"),
        params: inferredParams,
      };
      setTools((prev) => (prev.some((x) => x.name === toolName) ? prev : [targetTool!, ...prev]));
    }

    const targetDomain = classifyToolDomain(targetTool);
    if (targetDomain === "diagnostics") {
      setShowAdvanced(true);
    }
    const isOpenInboxShortcut =
      (toolName === "game_inbox_list" || toolName === "game_inbox_read") &&
      Object.keys(args ?? {}).length === 0;
    if (isOpenInboxShortcut) {
      setDomainTab("inbox");
      clearManagePrefill();
      return;
    }

    setDomainTab(targetDomain === "inbox" ? "career" : targetDomain);
    setToolSearch("");
    setAccessFilter("all");
    setSelectedToolName(targetTool.name);
    setFormValues(initFormValues(targetTool, args));

    const knownKeys = new Set(targetTool.params.map((p) => p.name));
    const extras: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(args ?? {})) {
      if (!knownKeys.has(k)) extras[k] = v;
    }
    setExtraArgsJson(Object.keys(extras).length > 0 ? JSON.stringify(extras, null, 2) : "");
    setHighlightedFromChat(targetTool.name);
    setPreviewGate(null);
    setLastResult(null);
    clearManagePrefill();
    toast.info(
      isPt
        ? `Ação "${targetTool.name}" pré-preenchida. Faz Pré-visualização antes de aplicar.`
        : `Prefilled "${targetTool.name}". Run Preview before applying.`
    );
  }, [pendingManagePrefill, tools, clearManagePrefill, isPt, tr]);

  const diagnosticCount = React.useMemo(
    () => tools.filter(isDiagnosticTool).length,
    [tools]
  );

  // Tools visible under current Advanced / Diagnostics toggle
  const visibleCatalog = React.useMemo(
    () => (showAdvanced ? tools : tools.filter((item) => !isDiagnosticTool(item))),
    [tools, showAdvanced]
  );

  // Domain counts
  const domainCounts = React.useMemo(() => {
    const counts: Record<DomainTabId, number> = {
      inbox: 0,
      career: 0,
      tactics: 0,
      matchday: 0,
      squad: 0,
      transfers: 0,
      recruitment: 0,
      finances: 0,
      staff: 0,
      training: 0,
      savetools: 0,
      diagnostics: 0,
    };
    for (const item of visibleCatalog) {
      counts[classifyToolDomain(item)]++;
    }
    return counts;
  }, [visibleCatalog]);

  // If user turns off Advanced while on Diagnostics tab, return cleanly to Inbox
  React.useEffect(() => {
    if (!showAdvanced && domainTab === "diagnostics") {
      setDomainTab("inbox");
    }
  }, [showAdvanced, domainTab]);

  // Filtered tools for the active domain board
  const filteredTools = React.useMemo(() => {
    const q = toolSearch.trim().toLowerCase();
    return visibleCatalog.filter((item) => {
      if (classifyToolDomain(item) !== domainTab) return false;
      // Per ADR 0014: hide live-match touchline/sub controls from Match Day unless Advanced is ON
      if (domainTab === "matchday" && !showAdvanced && LIVE_MATCH_INTERNAL_TOOLS.has(item.name)) {
        return false;
      }
      if (accessFilter === "read" && item.mutating) return false;
      if (accessFilter === "write" && !item.mutating) return false;
      if (accessFilter === "live" && !toolRequiresLiveConnection(item)) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.title.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q) ||
        (item.domainLabel ?? "").toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [visibleCatalog, domainTab, showAdvanced, accessFilter, toolSearch]);

  const selectedTool = React.useMemo(
    () => tools.find((item) => item.name === selectedToolName) ?? null,
    [tools, selectedToolName]
  );

  // Auto-select first tool in domain tab ONLY when switching boards or when nothing is selected
  const prevDomainTabRef = React.useRef<DomainTabId>(domainTab);
  React.useEffect(() => {
    const domainChanged = prevDomainTabRef.current !== domainTab;
    prevDomainTabRef.current = domainTab;
    if (domainTab === "inbox") return;
    if (filteredTools.length === 0) return;
    if (
      !selectedToolName ||
      (domainChanged &&
        !highlightedFromChat &&
        !filteredTools.some((item) => item.name === selectedToolName))
    ) {
      const first = filteredTools[0];
      setSelectedToolName(first.name);
      setFormValues(initFormValues(first));
      setExtraArgsJson("");
      setPreviewGate(null);
      setHighlightedFromChat(null);
    }
  }, [domainTab, filteredTools, selectedToolName, highlightedFromChat]);

  const toolsVirtualizer = useVirtualizer({
    count: filteredTools.length,
    getScrollElement: () => toolsListRef.current,
    estimateSize: () => 68,
    overscan: 10,
  });

  // Select tool manually -> immediately invalidates preview gate
  const handleSelectTool = React.useCallback(
    (tool: ManageToolDto, prefill?: Record<string, unknown>) => {
      setSelectedToolName(tool.name);
      setFormValues(initFormValues(tool, prefill));
      setExtraArgsJson("");
      setHighlightedFromChat(null);
      setPreviewGate(null);
      setLastResult(null);
    },
    []
  );

  // Parameter mutations -> immediately invalidate preview gate
  const handleFormValueChange = (paramName: string, nextValue: string | boolean) => {
    setFormValues((prev) => ({ ...prev, [paramName]: nextValue }));
    setPreviewGate(null);
  };

  const handleExtraArgsChange = (nextJson: string) => {
    setExtraArgsJson(nextJson);
    setPreviewGate(null);
  };

  // Current serialized arguments for P0 Write Gate validation
  const currentArgsBuild = React.useMemo(
    () => buildToolArgs(selectedTool, formValues, extraArgsJson, isPt),
    [selectedTool, formValues, extraArgsJson, isPt]
  );

  const currentArgsKey = React.useMemo(
    () => (currentArgsBuild.ok ? stableSerializeArgs(currentArgsBuild.args) : null),
    [currentArgsBuild]
  );

  const isWorkbenchPreviewValid = Boolean(
    selectedTool &&
      previewGate &&
      previewGate.toolName === selectedTool.name &&
      currentArgsKey !== null &&
      previewGate.argsKey === currentArgsKey &&
      previewGate.result.ok
  );

  const selectedToolHasExpect = Boolean(
    selectedTool &&
      (selectedTool.hasExpectGuard || selectedTool.params.some((p) => p.name === "expect"))
  );

  const selectedToolNeedsLive = Boolean(
    selectedTool && toolRequiresLiveConnection(selectedTool) && !connected
  );

  const handleCheckState = async () => {
    setProbing(true);
    try {
      await probeLive();
    } finally {
      setProbing(false);
    }
  };

  const pushHistory = React.useCallback(
    (result: ManageActionResultDto, args: Record<string, unknown>) => {
      setRunHistory((prev) => [
        { id: `run-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, timestamp: Date.now(), result, args },
        ...prev.slice(0, 14),
      ]);
    },
    []
  );

  // Quick Flow actions -> Preview first (P0 Unified Write Gate), then unlock Apply
  const handleQuickFlowPreview = async (
    key: string,
    toolName: string,
    label: string
  ) => {
    if (toolName !== "game_launch" && !connected) {
      toast.error(
        tr(
          "Live game bridge is offline. Launch FM27 or connect first.",
          "A ligação ao jogo está offline. Inicia o FM27 ou liga-te primeiro."
        )
      );
      return;
    }
    setQuickRunning(key);
    try {
      const args: Record<string, unknown> = {};
      const res = await ipc.manageActionRun(toolName, args, true);
      setLastResult(res);
      pushHistory(res, args);
      const plannedCount = extractPlannedCount(res.payload);
      setQuickPreview({
        key,
        toolName,
        label,
        args,
        argsKey: stableSerializeArgs(args),
        plannedCount,
        result: res,
      });
      if (res.ok) {
        toast.success(
          `${label} (${tr("Preview ready", "Pré-visualização pronta")}): ${res.summary}`
        );
      } else {
        toast.error(`${label}: ${res.error ?? res.summary}`);
      }
    } catch (err) {
      toast.error(`${label}: ${String(err)}`);
    } finally {
      setQuickRunning(null);
    }
  };

  const handleQuickFlowApply = async () => {
    if (!quickPreview || !quickPreview.result.ok) return;
    if (quickPreview.toolName !== "game_launch" && !connected) return;

    setQuickRunning(quickPreview.key);
    try {
      const targetTool = tools.find((item) => item.name === quickPreview.toolName);
      const applyArgs: Record<string, unknown> = { ...quickPreview.args };
      if (
        quickPreview.plannedCount !== null &&
        (targetTool?.hasExpectGuard || targetTool?.params.some((p) => p.name === "expect"))
      ) {
        applyArgs.expect = quickPreview.plannedCount;
      }
      const res = await ipc.manageActionRun(quickPreview.toolName, applyArgs, false);
      setLastResult(res);
      pushHistory(res, applyArgs);
      if (res.ok) {
        toast.success(`${quickPreview.label}: ${res.summary}`);
        setQuickPreview(null);
        void probeLive();
      } else {
        toast.error(`${quickPreview.label}: ${res.error ?? res.summary}`);
      }
    } catch (err) {
      toast.error(`${quickPreview.label}: ${String(err)}`);
    } finally {
      setQuickRunning(null);
    }
  };

  // Run Workbench Action (strict P0 Write Gate + auto expect propagation)
  const handleRunWorkbenchAction = async (
    preview: boolean,
    overrideTool?: ManageToolDto,
    overrideValues?: Record<string, string | boolean>
  ) => {
    const activeTool = overrideTool ?? selectedTool;
    if (!activeTool) return;

    if (toolRequiresLiveConnection(activeTool) && !connected) {
      toast.error(
        tr(
          "This live action requires an active FM27 bridge connection.",
          "Esta ação em direto requer ligação ativa à bridge do FM27."
        )
      );
      return;
    }

    const built = overrideTool
      ? buildToolArgs(activeTool, overrideValues ?? initFormValues(activeTool), "", isPt)
      : currentArgsBuild;

    if (!built.ok) {
      toast.error(built.error);
      return;
    }

    // Enforce P0 Unified Write Gate: mutating tools CANNOT apply without a matching successful preview
    if (activeTool.mutating && !preview && !isWorkbenchPreviewValid) {
      toast.error(
        tr(
          "Run Preview (Dry Run) with the current parameters before applying.",
          "Executa primeiro a Pré-visualização (Dry Run) com os parâmetros atuais antes de aplicar."
        )
      );
      return;
    }

    const effectiveArgs: Record<string, unknown> = { ...built.args };
    if (
      !preview &&
      activeTool.mutating &&
      previewGate &&
      previewGate.toolName === activeTool.name &&
      previewGate.plannedCount !== null &&
      (activeTool.hasExpectGuard || activeTool.params.some((p) => p.name === "expect"))
    ) {
      effectiveArgs.expect = previewGate.plannedCount;
    }

    setRunningAction(true);
    try {
      const res = await ipc.manageActionRun(activeTool.name, effectiveArgs, preview);
      setLastResult(res);
      pushHistory(res, effectiveArgs);

      if (res.ok) {
        if (preview && activeTool.mutating) {
          const plannedCount = extractPlannedCount(res.payload);
          let nextArgsForKey = built.args;
          if (
            plannedCount !== null &&
            activeTool.params.some((p) => p.name === "expect")
          ) {
            const baseVals = overrideTool
              ? (overrideValues ?? initFormValues(activeTool))
              : formValues;
            setFormValues({ ...baseVals, expect: String(plannedCount) });
            nextArgsForKey = { ...built.args, expect: plannedCount };
          }
          setPreviewGate({
            toolName: activeTool.name,
            argsKey: stableSerializeArgs(nextArgsForKey),
            plannedCount,
            summary: res.summary,
            result: res,
          });
          toast.success(
            plannedCount !== null
              ? isPt
                ? `Pré-visualização pronta (${plannedCount} alterações previstas · expect=${plannedCount})`
                : `Preview ready (${plannedCount} planned changes · expect=${plannedCount})`
              : `${tr("Preview ready", "Pré-visualização pronta")}: ${res.summary}`
          );
        } else {
          if (!preview && activeTool.mutating) {
            setPreviewGate(null);
          }
          toast.success(
            activeTool.mutating
              ? `${tr("Applied", "Aplicado")}: ${res.summary}`
              : `${tr("Completed", "Concluído")}: ${res.summary}`
          );
          if (!preview && toolRequiresLiveConnection(activeTool)) {
            void probeLive();
          }
        }
      } else {
        if (preview) {
          setPreviewGate(null);
        }
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      if (preview) {
        setPreviewGate(null);
      }
      toast.error(String(err));
    } finally {
      setRunningAction(false);
    }
  };

  // Click a Quick Workflow Card on a domain board
  const handleQuickWorkflowClick = (wf: QuickWorkflowDef) => {
    const candidateNames = [wf.toolName, ...(wf.fallbackNames ?? [])];
    const target = tools.find((item) => candidateNames.includes(item.name));
    if (!target) {
      toast.error(
        isPt
          ? `Ferramenta "${wf.toolName}" não encontrada no catálogo atual.`
          : `Tool "${wf.toolName}" not found in current catalog.`
      );
      return;
    }

    const initialVals = initFormValues(target, wf.defaultArgs);
    setSelectedToolName(target.name);
    setFormValues(initialVals);
    setExtraArgsJson("");
    setHighlightedFromChat(null);
    setPreviewGate(null);

    if (toolRequiresLiveConnection(target) && !connected) {
      toast.info(
        isPt
          ? `Selecionada "${target.title}". Liga o jogo FM27 para executar.`
          : `Selected "${target.title}". Connect FM27 live bridge to run.`
      );
      return;
    }

    const hasRequiredMissing = target.params.some((p) => {
      if (!p.required) return false;
      const v = initialVals[p.name];
      if (p.type === "boolean") return false;
      return typeof v !== "string" || v.trim() === "";
    });

    if (hasRequiredMissing) {
      toast.info(
        isPt
          ? `Preenche os parâmetros obrigatórios de "${target.title}" abaixo.`
          : `Fill required parameters for "${target.title}" below.`
      );
      return;
    }

    // Read-only runs immediately; mutating runs dry-run Preview (never direct Apply!)
    void handleRunWorkbenchAction(target.mutating, target, initialVals);
  };

  // -------------------------------------------------------------------------
  // Inbox Actions (Fixed MCP names & schemas + P0 Write Gate)
  // -------------------------------------------------------------------------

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
        setInboxRawHint(res.error ?? res.summary);
      }
    } catch (err) {
      toast.error(
        `${tr("Failed to load live inbox", "Erro ao carregar caixa de entrada")}: ${String(err)}`
      );
    } finally {
      setInboxLoading(false);
    }
  }, [tr]);

  const selectedInboxMessage = React.useMemo(
    () => inboxMessages.find((m) => m.id === selectedInboxId) ?? null,
    [inboxMessages, selectedInboxId]
  );

  // Load reply options via `game_inbox_options` with `{ index, chain: true }`
  const handleLoadInboxOptions = React.useCallback(
    async (msg: InboxMessageItem) => {
      if (!connected) {
        setInboxOptions([]);
        return;
      }
      setInboxOptionsLoading(true);
      setSelectedReplyOption(null);
      setInboxAcceptConfirmation(false);
      setInboxReplyGate(null);
      try {
        const res = await ipc.manageActionRun(
          "game_inbox_options",
          { index: msg.index, chain: true },
          false
        );
        if (res.ok) {
          setInboxOptions(parseInboxOptionsPayload(res.payload));
        } else {
          setInboxOptions([]);
        }
      } catch {
        setInboxOptions([]);
      } finally {
        setInboxOptionsLoading(false);
      }
    },
    [connected]
  );

  // Read full message via `game_inbox_read` `{ index }`
  const handleInboxReadFull = React.useCallback(
    async (msg: InboxMessageItem) => {
      if (!connected) return;
      setInboxReadLoading(true);
      try {
        const res = await ipc.manageActionRun("game_inbox_read", { index: msg.index }, false);
        setInboxLastActionResult(res);
        pushHistory(res, { index: msg.index });
        if (res.ok) {
          setInboxReadDetail(parseInboxReadPayload(res.payload));
          toast.success(tr("Loaded full message body.", "Corpo completo da mensagem carregado."));
        } else {
          toast.error(res.error ?? res.summary);
        }
      } catch (err) {
        toast.error(String(err));
      } finally {
        setInboxReadLoading(false);
      }
    },
    [connected, pushHistory, tr]
  );

  // Open screen attachments & staff advice via `game_inbox_view` `{ index }`
  const handleInboxViewScreen = React.useCallback(
    async (msg: InboxMessageItem) => {
      if (!connected) return;
      setInboxViewLoading(true);
      try {
        const res = await ipc.manageActionRun("game_inbox_view", { index: msg.index }, false);
        setInboxLastActionResult(res);
        pushHistory(res, { index: msg.index });
        if (res.ok) {
          const parsed = parseInboxViewPayload(res.payload);
          setInboxViewDetail(parsed);
          const pendingIndices = parsed.advice
            .flatMap((c) => c.items)
            .filter((it) => !it.done)
            .map((it) => it.index);
          setSelectedAdviceItems(pendingIndices);
          toast.success(
            tr(
              "Loaded inbox screen view, attachments and staff advice.",
              "Vista de ecrã, anexos e conselhos técnicos carregados."
            )
          );
        } else {
          toast.error(res.error ?? res.summary);
        }
      } catch (err) {
        toast.error(String(err));
      } finally {
        setInboxViewLoading(false);
      }
    },
    [connected, pushHistory, tr]
  );

  // Auto-load inbox on first visit when connected
  React.useEffect(() => {
    if (
      domainTab === "inbox" &&
      connected &&
      inboxMessages.length === 0 &&
      !inboxLoading &&
      !inboxRawHint
    ) {
      void handleLoadInbox();
    }
  }, [domainTab, connected, inboxMessages.length, inboxLoading, inboxRawHint, handleLoadInbox]);

  // Reset per-message details and load reply options whenever selected message changes
  React.useEffect(() => {
    setInboxReadDetail(null);
    setInboxViewDetail(null);
    setInboxPendingGate(null);
    setInboxReplyGate(null);
    setSelectedReplyOption(null);
    setInboxAcceptConfirmation(false);
    setSelectedAdviceItems([]);
    setInboxLastActionResult(null);

    if (selectedInboxMessage && connected) {
      void handleLoadInboxOptions(selectedInboxMessage);
    } else {
      setInboxOptions([]);
    }
  }, [selectedInboxMessage, connected, handleLoadInboxOptions]);

  // Compute canonical args for `game_inbox_respond`
  const currentInboxReplyArgs = React.useMemo<Record<string, unknown> | null>(() => {
    if (!selectedInboxMessage || !selectedReplyOption) return null;
    const args: Record<string, unknown> = {
      index: selectedInboxMessage.index,
      option_index: selectedReplyOption.optionIndex,
    };
    if (inboxAcceptConfirmation) {
      args.accept_confirmation = true;
    }
    return args;
  }, [selectedInboxMessage, selectedReplyOption, inboxAcceptConfirmation]);

  const currentInboxReplyKey = React.useMemo(
    () => (currentInboxReplyArgs ? stableSerializeArgs(currentInboxReplyArgs) : null),
    [currentInboxReplyArgs]
  );

  const isInboxReplyPreviewValid = Boolean(
    inboxReplyGate &&
      currentInboxReplyKey !== null &&
      inboxReplyGate.argsKey === currentInboxReplyKey &&
      inboxReplyGate.result.ok
  );

  // Preview / Apply `game_inbox_respond` with `{ index, option_index }`
  const handleInboxRespond = async (preview: boolean) => {
    if (!selectedInboxMessage || !selectedReplyOption || !currentInboxReplyArgs || !currentInboxReplyKey) {
      return;
    }
    if (!connected) return;
    if (!preview && !isInboxReplyPreviewValid) {
      toast.error(
        tr(
          "Preview the reply before applying it to the live game.",
          "Pré-visualiza a resposta antes de a aplicar no jogo."
        )
      );
      return;
    }

    setInboxResponding(true);
    try {
      const applyArgs: Record<string, unknown> = { ...currentInboxReplyArgs };
      if (!preview && inboxReplyGate?.plannedCount != null) {
        const respondTool = tools.find((item) => item.name === "game_inbox_respond");
        if (respondTool?.hasExpectGuard || respondTool?.params.some((p) => p.name === "expect")) {
          applyArgs.expect = inboxReplyGate.plannedCount;
        }
      }
      const res = await ipc.manageActionRun("game_inbox_respond", applyArgs, preview);
      setInboxLastActionResult(res);
      pushHistory(res, applyArgs);

      if (res.ok) {
        if (preview) {
          setInboxReplyGate({
            argsKey: currentInboxReplyKey,
            plannedCount: extractPlannedCount(res.payload),
            result: res,
          });
          toast.success(`${tr("Reply previewed", "Resposta pré-visualizada")}: ${res.summary}`);
        } else {
          setInboxReplyGate(null);
          toast.success(`${tr("Reply applied", "Resposta aplicada")}: ${res.summary}`);
          void handleLoadInbox();
          void probeLive();
        }
      } else {
        if (preview) setInboxReplyGate(null);
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      if (preview) setInboxReplyGate(null);
      toast.error(String(err));
    } finally {
      setInboxResponding(false);
    }
  };

  // Preview a mutating Inbox action (`game_inbox_mark`, `game_inbox_open_action`, `game_advice_apply`)
  const handlePreviewInboxMutatingAction = async (
    tool: PendingInboxActionGate["tool"],
    label: string,
    args: Record<string, unknown>
  ) => {
    if (!connected) return;
    setInboxActionBusy(tool);
    setInboxPendingGate(null);
    try {
      const res = await ipc.manageActionRun(tool, args, true);
      setInboxLastActionResult(res);
      pushHistory(res, args);
      if (res.ok) {
        setInboxPendingGate({
          tool,
          label,
          args,
          argsKey: stableSerializeArgs(args),
          plannedCount: extractPlannedCount(res.payload),
          previewResult: res,
        });
        toast.success(`${label} (${tr("Preview ready", "Pré-visualização pronta")})`);
      } else {
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setInboxActionBusy(null);
    }
  };

  // Apply a previewed mutating Inbox action
  const handleApplyInboxPendingGate = async () => {
    if (!inboxPendingGate || !inboxPendingGate.previewResult.ok || !connected) return;
    setInboxActionBusy(inboxPendingGate.tool);
    try {
      const targetTool = tools.find((item) => item.name === inboxPendingGate.tool);
      const applyArgs: Record<string, unknown> = { ...inboxPendingGate.args };
      if (
        inboxPendingGate.plannedCount !== null &&
        (targetTool?.hasExpectGuard || targetTool?.params.some((p) => p.name === "expect"))
      ) {
        applyArgs.expect = inboxPendingGate.plannedCount;
      }
      const res = await ipc.manageActionRun(inboxPendingGate.tool, applyArgs, false);
      setInboxLastActionResult(res);
      pushHistory(res, applyArgs);
      if (res.ok) {
        toast.success(`${inboxPendingGate.label}: ${res.summary}`);
        const appliedTool = inboxPendingGate.tool;
        setInboxPendingGate(null);
        void handleLoadInbox();
        if (appliedTool === "game_advice_apply" && selectedInboxMessage) {
          void handleInboxViewScreen(selectedInboxMessage);
        }
        void probeLive();
      } else {
        toast.error(res.error ?? res.summary);
      }
    } catch (err) {
      toast.error(String(err));
    } finally {
      setInboxActionBusy(null);
    }
  };

  // Inbox counts & filtering (All / Unread / Important)
  const inboxCounts = React.useMemo(() => {
    let unread = 0;
    let important = 0;
    for (const m of inboxMessages) {
      if (m.unread) unread++;
      if (m.important) important++;
    }
    return { all: inboxMessages.length, unread, important };
  }, [inboxMessages]);

  const filteredInboxMessages = React.useMemo(() => {
    const q = inboxSearch.trim().toLowerCase();
    return inboxMessages.filter((m) => {
      if (inboxFilter === "unread" && !m.unread) return false;
      if (inboxFilter === "important" && !m.important) return false;
      if (!q) return true;
      return (
        m.subject.toLowerCase().includes(q) ||
        m.sender.toLowerCase().includes(q) ||
        m.body.toLowerCase().includes(q)
      );
    });
  }, [inboxMessages, inboxSearch, inboxFilter]);

  // Combined actions detected on selected inbox message
  const detectedInboxActions = React.useMemo(() => {
    const set = new Set<string>();
    for (const a of selectedInboxMessage?.actions ?? []) set.add(a);
    for (const a of inboxReadDetail?.actions ?? []) set.add(a);
    for (const a of inboxViewDetail?.actions ?? []) set.add(a);
    return Array.from(set);
  }, [selectedInboxMessage, inboxReadDetail, inboxViewDetail]);

  const effectiveInboxBody =
    inboxReadDetail?.body ?? inboxViewDetail?.body ?? selectedInboxMessage?.body ?? "";

  const totalPendingAdviceItems = React.useMemo(() => {
    if (!inboxViewDetail) return 0;
    return inboxViewDetail.advice.reduce(
      (acc, card) => acc + card.items.filter((it) => !it.done).length,
      0
    );
  }, [inboxViewDetail]);

  // Domain tabs definition
  const domainTabs: {
    id: DomainTabId;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
    count?: number;
  }[] = React.useMemo(() => {
    const tabs: {
      id: DomainTabId;
      label: string;
      icon: React.ComponentType<{ className?: string }>;
      count?: number;
    }[] = [
      { id: "inbox", label: tr("Inbox", "Caixa de Entrada"), icon: Inbox, count: inboxCounts.unread || undefined },
      { id: "career", label: tr("Career", "Carreira"), icon: Briefcase, count: domainCounts.career },
      { id: "tactics", label: tr("Tactics & Set Pieces", "Táticas e Bolas Paradas"), icon: Target, count: domainCounts.tactics },
      { id: "matchday", label: tr("Match Day", "Dia de Jogo"), icon: Trophy, count: domainCounts.matchday },
      { id: "squad", label: tr("Squad", "Plantel"), icon: Users, count: domainCounts.squad },
      { id: "transfers", label: tr("Transfers & Contracts", "Transferências e Contratos"), icon: ArrowLeftRight, count: domainCounts.transfers },
      { id: "recruitment", label: tr("Recruitment & Scouting", "Recrutamento e Observação"), icon: Compass, count: domainCounts.recruitment },
      { id: "finances", label: tr("Finances & Board", "Finanças e Direção"), icon: Coins, count: domainCounts.finances },
      { id: "staff", label: tr("Staff", "Equipa Técnica"), icon: UserCheck, count: domainCounts.staff },
      { id: "training", label: tr("Training & Medical", "Treino e Médico"), icon: Activity, count: domainCounts.training },
      { id: "savetools", label: tr("Save Tools", "Ferramentas Save"), icon: HardDrive, count: domainCounts.savetools },
    ];
    if (showAdvanced) {
      tabs.push({
        id: "diagnostics",
        label: tr("Diagnostics", "Diagnósticos"),
        icon: SlidersHorizontal,
        count: domainCounts.diagnostics,
      });
    }
    return tabs;
  }, [domainCounts, inboxCounts.unread, showAdvanced, tr]);

  const activeQuickWorkflows = DOMAIN_QUICK_WORKFLOWS[domainTab] ?? [];

  const offlineTooltip = tr(
    "Requires an active FM27 live bridge connection",
    "Requer ligação ativa à bridge do FM27"
  );

  // Quick Flow button definitions (exact tool names: game_launch, game_load_career, game_save, game_continue, game_advance)
  const quickFlowButtons = [
    {
      key: "launch",
      label: tr("Launch", "Iniciar"),
      toolName: "game_launch",
      requiresLive: false,
      icon: Rocket,
      tooltip: tr("Launch Football Manager 27 (Preview first)", "Iniciar Football Manager 27 (Pré-visualizar primeiro)"),
    },
    {
      key: "load",
      label: tr("Load Career", "Carregar Carreira"),
      toolName: "game_load_career",
      requiresLive: true,
      icon: FolderInput,
      tooltip: connected
        ? tr("Preview loading the latest career save", "Pré-visualizar carregamento da carreira")
        : offlineTooltip,
    },
    {
      key: "save",
      label: tr("Save", "Guardar"),
      toolName: "game_save",
      requiresLive: true,
      icon: Save,
      tooltip: connected
        ? tr("Preview saving the active career in FM27", "Pré-visualizar gravação da carreira no FM27")
        : offlineTooltip,
    },
    {
      key: "continue",
      label: tr("Continue", "Continuar"),
      toolName: "game_continue",
      requiresLive: true,
      icon: Play,
      tooltip: connected
        ? tr("Preview pressing Continue in FM27", "Pré-visualizar Continuar no FM27")
        : offlineTooltip,
    },
    {
      key: "advance",
      label: tr("Advance", "Avançar"),
      toolName: "game_advance",
      requiresLive: true,
      icon: FastForward,
      tooltip: connected
        ? tr("Preview advancing calendar to next match or blocker", "Pré-visualizar avanço até ao próximo jogo ou bloqueio")
        : offlineTooltip,
    },
  ] as const;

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
                    ? "bg-emerald-500 shadow-[0_0_8px_rgba(16,185,129,0.65)]"
                    : "bg-zinc-400 dark:bg-zinc-500"
                )}
              />
              <span className="text-xs font-semibold text-foreground">
                {connected ? t("live.connected") : t("live.disconnected")}
              </span>
            </div>
            <Badge
              variant="outline"
              className="font-mono text-[11px] tabular-nums text-muted-foreground"
            >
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
              <span>{tr("Auto-poll 4s", "Auto-poll 4s")}</span>
            </label>

            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground">
              <Switch
                size="sm"
                checked={preferences.fogOfWar}
                onCheckedChange={(checked) => void updatePreferences({ fogOfWar: checked })}
              />
              <span className="flex items-center gap-1">
                {preferences.fogOfWar ? (
                  <EyeOff className="size-3 text-amber-600 dark:text-amber-400" />
                ) : (
                  <Eye className="size-3 text-emerald-600 dark:text-emerald-400" />
                )}
                {t("chat.fogOn")}
              </span>
            </label>

            <label
              className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground"
              title={tr(
                "Show low-level UI, bridge, desktop and server diagnostic tools",
                "Mostrar ferramentas técnicas de UI, bridge, desktop e servidor"
              )}
            >
              <Switch
                size="sm"
                checked={showAdvanced}
                onCheckedChange={setShowAdvanced}
              />
              <span className="flex items-center gap-1">
                <SlidersHorizontal className="size-3" />
                {tr("Advanced / Diagnostics", "Avançado / Diagnósticos")}
                {diagnosticCount > 0 && (
                  <span className="tabular-nums opacity-70">({diagnosticCount})</span>
                )}
              </span>
            </label>

            <Button
              type="button"
              size="xs"
              variant="outline"
              onClick={() => void handleCheckState()}
              disabled={probing}
            >
              <RefreshCw className={cn("size-3", probing && "animate-spin")} />
              {tr("Check State", "Verificar Estado")}
            </Button>
          </div>
        </div>

        {/* Quick Career Actions Row */}
        <div className="flex flex-wrap items-center gap-1.5 border-t border-border/60 pt-2">
          <span className="mr-1 text-[11px] font-medium text-muted-foreground">
            {tr("Quick Flow:", "Ações Rápidas:")}
          </span>
          {quickFlowButtons.map((act) => {
            const Icon = act.icon;
            const disabled = quickRunning != null || (act.requiresLive && !connected);
            return (
              <Button
                key={act.key}
                type="button"
                size="xs"
                variant={act.key === "continue" ? "default" : "secondary"}
                disabled={disabled}
                title={act.tooltip}
                onClick={() => void handleQuickFlowPreview(act.key, act.toolName, act.label)}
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
          {!connected && (
            <span className="ml-1 text-[11px] text-muted-foreground">
              {tr(
                "Connect FM27 live bridge to enable Career controls.",
                "Liga a bridge do FM27 para ativar os controlos de carreira."
              )}
            </span>
          )}
        </div>

        {/* Quick Flow Preview -> Apply Gate Banner */}
        {quickPreview && (
          <div
            className={cn(
              "flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs",
              quickPreview.result.ok
                ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-900 dark:text-emerald-200"
                : "border-rose-500/40 bg-rose-500/10 text-rose-900 dark:text-rose-200"
            )}
          >
            <div className="flex min-w-0 items-center gap-2">
              {quickPreview.result.ok ? (
                <ShieldCheck className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
              ) : (
                <XCircle className="size-4 shrink-0 text-rose-600 dark:text-rose-400" />
              )}
              <div className="min-w-0">
                <span className="font-semibold">
                  {quickPreview.label} · {tr("Dry-Run Preview", "Pré-visualização")}:
                </span>{" "}
                <span className="break-words">
                  {quickPreview.result.error ?? quickPreview.result.summary}
                </span>
                {quickPreview.plannedCount !== null && (
                  <Badge
                    variant="outline"
                    className="ml-2 border-emerald-500/40 text-[10px] tabular-nums text-emerald-700 dark:text-emerald-300"
                  >
                    {tr("Planned", "Previsto")}: {quickPreview.plannedCount}
                  </Badge>
                )}
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              <Button
                type="button"
                size="xs"
                variant="outline"
                onClick={() => {
                  const target = tools.find((item) => item.name === quickPreview.toolName);
                  if (target) {
                    setDomainTab(classifyToolDomain(target));
                    handleSelectTool(target);
                  }
                  setQuickPreview(null);
                }}
              >
                {tr("Configure", "Configurar")}
              </Button>
              <Button
                type="button"
                size="xs"
                variant="default"
                disabled={
                  !quickPreview.result.ok ||
                  quickRunning != null ||
                  (quickPreview.toolName !== "game_launch" && !connected)
                }
                onClick={() => void handleQuickFlowApply()}
              >
                {quickRunning === quickPreview.key ? (
                  <Loader2 className="size-3 animate-spin" />
                ) : (
                  <ShieldAlert className="size-3" />
                )}
                {tr("Apply", "Aplicar")} {quickPreview.label}
              </Button>
              <Button
                type="button"
                size="icon-xs"
                variant="ghost"
                aria-label={tr("Dismiss", "Fechar")}
                onClick={() => setQuickPreview(null)}
              >
                <X className="size-3" />
              </Button>
            </div>
          </div>
        )}

        {/* Blocker Alert Banner */}
        {(blockers.length > 0 || inLiveMatch) && (
          <div className="flex flex-wrap items-start justify-between gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-900 dark:text-amber-200">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" />
              <div className="flex flex-col gap-0.5">
                <div className="font-semibold">
                  {inLiveMatch
                    ? tr(
                        "Match Screen Active — writes are guarded until match completes",
                        "Ecrã de Jogo Ativo — escritas protegidas até o jogo terminar"
                      )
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
                        className="border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-900 dark:text-amber-200"
                      >
                        {b.title}: {b.detail}
                      </Badge>
                    ))}
                  </div>
                )}
              </div>
            </div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              className="border-amber-500/40 text-amber-900 hover:bg-amber-500/20 dark:text-amber-200"
              onClick={() => setDomainTab("inbox")}
            >
              <Inbox className="size-3" />
              {tr("Open Inbox", "Abrir Caixa")}
            </Button>
          </div>
        )}
      </div>

      {/* Cohesive Domain Board Tabs */}
      <div
        role="tablist"
        aria-label={tr("Management Domains", "Domínios de Gestão")}
        className="flex shrink-0 items-center gap-1 overflow-x-auto pb-0.5"
      >
        {domainTabs.map((tab) => {
          const active = domainTab === tab.id;
          const Icon = tab.icon;
          return (
            <Button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={active}
              size="xs"
              variant={active ? "default" : "outline"}
              onClick={() => setDomainTab(tab.id)}
              className="shrink-0 gap-1.5 tabular-nums"
            >
              <Icon className="size-3" />
              <span>{tab.label}</span>
              {tab.count != null && tab.count > 0 && (
                <span className="opacity-75">({tab.count})</span>
              )}
            </Button>
          );
        })}
      </div>

      {/* Main Content Area: Dedicated Inbox Split-Pane OR Domain Interactive Board */}
      {domainTab === "inbox" ? (
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-hidden lg:grid-cols-[360px_1fr]">
          {/* Inbox Left Pane */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
            <div className="flex items-center justify-between gap-2 border-b border-border bg-[var(--bg-elevated)] px-3 py-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold">
                <Inbox className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                <span>{tr("Live Inbox", "Caixa de Entrada")}</span>
                <Badge variant="secondary" className="tabular-nums text-[10px]">
                  {filteredInboxMessages.length}
                </Badge>
              </div>
              <Button
                type="button"
                size="xs"
                variant="outline"
                onClick={() => void handleLoadInbox()}
                disabled={inboxLoading || !connected}
                title={connected ? tr("Reload live inbox", "Recarregar caixa de entrada") : offlineTooltip}
              >
                <RefreshCw className={cn("size-3", inboxLoading && "animate-spin")} />
                {tr("Refresh", "Atualizar")}
              </Button>
            </div>

            {/* Filter Switcher: All / Unread / Important + Search */}
            <div className="flex flex-col gap-1.5 border-b border-border p-2">
              <div className="flex items-center gap-1">
                {(
                  [
                    ["all", tr("All", "Todas"), inboxCounts.all],
                    ["unread", tr("Unread", "Não lidas"), inboxCounts.unread],
                    ["important", tr("Important", "Importantes"), inboxCounts.important],
                  ] as [InboxFilterMode, string, number][]
                ).map(([mode, label, count]) => (
                  <Button
                    key={mode}
                    type="button"
                    size="xs"
                    variant={inboxFilter === mode ? "default" : "outline"}
                    aria-pressed={inboxFilter === mode}
                    onClick={() => setInboxFilter(mode)}
                    className="h-6 flex-1 px-1.5 text-[11px] tabular-nums"
                  >
                    <span>{label}</span>
                    <span className="ml-1 opacity-75">({count})</span>
                  </Button>
                ))}
              </div>
              <div className="relative">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3 -translate-y-1/2 text-muted-foreground" />
                <Input
                  value={inboxSearch}
                  onChange={(e) => setInboxSearch(e.target.value)}
                  placeholder={tr("Filter messages...", "Filtrar mensagens...")}
                  className="h-7 pl-7 text-xs"
                />
              </div>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto">
              {inboxLoading ? (
                <div className="flex h-40 items-center justify-center gap-2 text-xs text-muted-foreground">
                  <Loader2 className="size-4 animate-spin text-emerald-600 dark:text-emerald-400" />
                  <span>{tr("Fetching live inbox...", "A ler caixa de entrada...")}</span>
                </div>
              ) : filteredInboxMessages.length === 0 ? (
                <div className="flex flex-col items-center justify-center gap-2 p-6 text-center text-xs text-muted-foreground">
                  <MailOpen className="size-7 opacity-40" />
                  <p>
                    {!connected
                      ? tr(
                          "Connect to FM27 live bridge to read and answer inbox messages.",
                          "Liga-te à bridge do FM27 para ler e responder à caixa de entrada."
                        )
                      : tr(
                          "No inbox messages match the current view.",
                          "Nenhuma mensagem corresponde à vista atual."
                        )}
                  </p>
                  {inboxRawHint && (
                    <p className="rounded-md border border-border bg-[var(--bg-canvas)] px-2.5 py-1.5 text-[11px] text-muted-foreground">
                      {inboxRawHint}
                    </p>
                  )}
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    disabled={!connected}
                    title={connected ? undefined : offlineTooltip}
                    onClick={() => void handleLoadInbox()}
                  >
                    <RefreshCw className="size-3" />
                    {tr("Load Live Inbox", "Carregar Inbox")}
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
                        "flex w-full flex-col gap-1 border-b border-border/60 px-3 py-2.5 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
                        selected && "bg-emerald-500/12"
                      )}
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-1.5">
                          {msg.unread && (
                            <span
                              className="size-2 shrink-0 rounded-full bg-emerald-500"
                              aria-label={tr("Unread", "Não lida")}
                            />
                          )}
                          {msg.important && (
                            <Star className="size-3 shrink-0 fill-amber-500 text-amber-500" />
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
                            className="shrink-0 border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-800 dark:text-amber-300"
                          >
                            {tr("Decision", "Decisão")}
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

          {/* Inbox Right Pane: Full Reader, Attachments, Staff Advice, Mark/Open Action & Gated Reply */}
          <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
            {!selectedInboxMessage ? (
              <div className="flex h-full flex-col items-center justify-center gap-2 p-8 text-center text-xs text-muted-foreground">
                <Mail className="size-8 opacity-35" />
                <p>
                  {tr(
                    "Select an inbox message to read full details, inspect attachments/advice, and respond safely.",
                    "Seleciona uma mensagem para ler o conteúdo completo, ver anexos/conselhos e responder em segurança."
                  )}
                </p>
              </div>
            ) : (
              <div className="flex min-h-0 flex-1 flex-col">
                {/* Message Header + First-Class Inbox Controls */}
                <div className="flex flex-col gap-2 border-b border-border bg-[var(--bg-elevated)] p-3.5">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0">
                      <h3 className="text-sm font-semibold text-foreground">
                        {selectedInboxMessage.subject}
                      </h3>
                      <div className="mt-0.5 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                        <span>{inboxViewDetail?.sender ?? selectedInboxMessage.sender}</span>
                        {selectedInboxMessage.date && (
                          <>
                            <span>·</span>
                            <span className="tabular-nums">{selectedInboxMessage.date}</span>
                          </>
                        )}
                        <Badge variant="outline" className="h-4 px-1.5 font-mono text-[10px] tabular-nums">
                          #{selectedInboxMessage.index}
                        </Badge>
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {selectedInboxMessage.important && (
                        <Badge
                          variant="outline"
                          className="border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-800 dark:text-amber-300"
                        >
                          <Star className="mr-1 size-2.5 fill-current" />
                          {tr("Important", "Importante")}
                        </Badge>
                      )}
                      {selectedInboxMessage.isDecision && (
                        <Badge
                          variant="outline"
                          className="border-amber-500/40 bg-amber-500/15 text-[10px] text-amber-800 dark:text-amber-300"
                        >
                          {tr("Decision Required", "Decisão Obrigatória")}
                        </Badge>
                      )}
                    </div>
                  </div>

                  {/* First-class controls: game_inbox_read, game_inbox_view, game_inbox_mark, game_inbox_open_action */}
                  <div className="flex flex-wrap items-center gap-1.5 pt-1">
                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      disabled={!connected || inboxReadLoading}
                      title={connected ? "game_inbox_read" : offlineTooltip}
                      onClick={() => void handleInboxReadFull(selectedInboxMessage)}
                    >
                      {inboxReadLoading ? (
                        <Loader2 className="size-3 animate-spin" />
                      ) : (
                        <FileText className="size-3" />
                      )}
                      {tr("Read Full", "Ler Completo")}
                    </Button>

                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      disabled={!connected || inboxViewLoading}
                      title={connected ? "game_inbox_view" : offlineTooltip}
                      onClick={() => void handleInboxViewScreen(selectedInboxMessage)}
                    >
                      {inboxViewLoading ? (
                        <Loader2 className="size-3 animate-spin" />
                      ) : (
                        <Eye className="size-3" />
                      )}
                      {tr("View Attachments & Advice", "Ver Anexos e Conselhos")}
                    </Button>

                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      disabled={!connected || inboxActionBusy != null}
                      title={connected ? "game_inbox_mark (Preview -> Apply)" : offlineTooltip}
                      onClick={() => {
                        const targetAction = selectedInboxMessage.unread ? "read" : "unread";
                        void handlePreviewInboxMutatingAction(
                          "game_inbox_mark",
                          targetAction === "read"
                            ? tr("Mark Read", "Marcar como Lida")
                            : tr("Mark Unread", "Marcar como Não Lida"),
                          {
                            message_id: selectedInboxMessage.id,
                            action: targetAction,
                          }
                        );
                      }}
                    >
                      {inboxActionBusy === "game_inbox_mark" ? (
                        <Loader2 className="size-3 animate-spin" />
                      ) : (
                        <MailOpen className="size-3" />
                      )}
                      {selectedInboxMessage.unread
                        ? tr("Mark Read", "Marcar Lida")
                        : tr("Mark Unread", "Marcar Não Lida")}
                    </Button>

                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      disabled={!connected || inboxActionBusy != null}
                      title={connected ? "game_inbox_open_action (Preview -> Apply)" : offlineTooltip}
                      onClick={() =>
                        void handlePreviewInboxMutatingAction(
                          "game_inbox_open_action",
                          tr("Open Action Panel", "Abrir Painel de Ação"),
                          {
                            index: selectedInboxMessage.index,
                            dialog_accept: inboxOpenDialogAccept,
                          }
                        )
                      }
                    >
                      {inboxActionBusy === "game_inbox_open_action" ? (
                        <Loader2 className="size-3 animate-spin" />
                      ) : (
                        <ExternalLink className="size-3" />
                      )}
                      {tr("Open Action", "Abrir Ação")}
                    </Button>
                  </div>
                </div>

                {/* Scrollable Body + Detected Action Panels + Attachments + Staff Advice */}
                <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
                  {/* Pending Mutating Inbox Action Preview -> Apply Gate */}
                  {inboxPendingGate && (
                    <div className="flex flex-col gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-3 text-xs">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5 font-semibold text-emerald-800 dark:text-emerald-200">
                          <ShieldCheck className="size-4 text-emerald-600 dark:text-emerald-400" />
                          <span>
                            {tr("Preview Verified", "Pré-visualização Validada")}: {inboxPendingGate.label}
                          </span>
                          {inboxPendingGate.plannedCount !== null && (
                            <Badge
                              variant="outline"
                              className="border-emerald-500/40 text-[10px] tabular-nums text-emerald-700 dark:text-emerald-300"
                            >
                              {tr("Planned", "Previsto")}: {inboxPendingGate.plannedCount}
                            </Badge>
                          )}
                        </div>
                        <div className="flex items-center gap-1.5">
                          <Button
                            type="button"
                            size="xs"
                            variant="ghost"
                            onClick={() => setInboxPendingGate(null)}
                          >
                            {tr("Cancel", "Cancelar")}
                          </Button>
                          <Button
                            type="button"
                            size="xs"
                            variant="default"
                            disabled={inboxActionBusy != null || !connected}
                            onClick={() => void handleApplyInboxPendingGate()}
                          >
                            {inboxActionBusy === inboxPendingGate.tool ? (
                              <Loader2 className="size-3 animate-spin" />
                            ) : (
                              <ShieldAlert className="size-3" />
                            )}
                            {tr("Apply Action", "Aplicar Ação")}
                          </Button>
                        </div>
                      </div>
                      <p className="text-[11px] text-foreground">
                        {inboxPendingGate.previewResult.summary}
                      </p>
                      <StructuredPayloadView
                        payload={inboxPendingGate.previewResult.payload}
                        isPt={isPt}
                      />
                    </div>
                  )}

                  {/* Message Body */}
                  <div className="whitespace-pre-wrap text-xs leading-relaxed text-foreground">
                    {effectiveInboxBody ||
                      tr(
                        "(No body text returned yet — click Read Full or View Attachments & Advice.)",
                        "(Sem texto devolvido — clica em Ler Completo ou Ver Anexos e Conselhos.)"
                      )}
                  </div>

                  {/* Attached Action Panel Buttons (`game_inbox_open_action`) */}
                  {detectedInboxActions.length > 0 && (
                    <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-3">
                      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                        <span className="text-xs font-semibold text-foreground">
                          {tr("Attached Action Panels", "Painéis de Ação Anexados")}
                        </span>
                        <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-muted-foreground">
                          <Switch
                            size="sm"
                            checked={inboxOpenDialogAccept}
                            onCheckedChange={setInboxOpenDialogAccept}
                          />
                          <span>{tr("Accept confirmation dialog", "Aceitar diálogo de confirmação")}</span>
                        </label>
                      </div>
                      <div className="flex flex-wrap gap-1.5">
                        {detectedInboxActions.map((actLabel) => (
                          <Button
                            key={actLabel}
                            type="button"
                            size="xs"
                            variant="secondary"
                            disabled={!connected || inboxActionBusy != null}
                            onClick={() =>
                              void handlePreviewInboxMutatingAction(
                                "game_inbox_open_action",
                                `${tr("Open Action", "Abrir Ação")}: ${actLabel}`,
                                {
                                  index: selectedInboxMessage.index,
                                  action: actLabel,
                                  dialog_accept: inboxOpenDialogAccept,
                                }
                              )
                            }
                          >
                            <ExternalLink className="size-3" />
                            {actLabel}
                          </Button>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Screen Attachment Texts from `game_inbox_view` */}
                  {inboxViewDetail && inboxViewDetail.texts.length > 0 && (
                    <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-3">
                      <div className="mb-1.5 text-xs font-semibold text-foreground">
                        {tr("Attachments & Report Details", "Anexos e Detalhes do Relatório")}
                      </div>
                      <div className="flex flex-col gap-1 text-xs">
                        {inboxViewDetail.texts.slice(0, 30).map((entry, idx) => (
                          <div
                            key={`${entry.name}-${idx}`}
                            className="flex items-start justify-between gap-2 border-b border-border/40 py-1 last:border-b-0"
                          >
                            <span className="text-foreground">{entry.text}</span>
                            {entry.name && (
                              <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                                {entry.name}
                              </span>
                            )}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Staff Advice Cards (`game_advice_apply`) */}
                  {inboxViewDetail && inboxViewDetail.advice.length > 0 && (
                    <div className="flex flex-col gap-2 rounded-lg border border-sky-500/35 bg-sky-500/5 p-3">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
                          <Sparkles className="size-3.5 text-sky-600 dark:text-sky-400" />
                          <span>{tr("Staff Advice", "Conselhos da Equipa Técnica")}</span>
                          <Badge variant="secondary" className="text-[10px] tabular-nums">
                            {totalPendingAdviceItems} {tr("pending", "pendentes")}
                          </Badge>
                        </div>
                        <div className="flex items-center gap-1.5">
                          {selectedAdviceItems.length > 0 && (
                            <Button
                              type="button"
                              size="xs"
                              variant="outline"
                              disabled={!connected || inboxActionBusy != null}
                              onClick={() =>
                                void handlePreviewInboxMutatingAction(
                                  "game_advice_apply",
                                  tr(
                                    `Apply Selected Advice (${selectedAdviceItems.length})`,
                                    `Aplicar Conselhos Selecionados (${selectedAdviceItems.length})`
                                  ),
                                  {
                                    index: selectedInboxMessage.index,
                                    items: selectedAdviceItems,
                                  }
                                )
                              }
                            >
                              <Eye className="size-3" />
                              {tr("Preview Selected", "Pré-visualizar Selecionados")} ({selectedAdviceItems.length})
                            </Button>
                          )}
                          <Button
                            type="button"
                            size="xs"
                            variant="default"
                            disabled={!connected || inboxActionBusy != null || totalPendingAdviceItems === 0}
                            onClick={() =>
                              void handlePreviewInboxMutatingAction(
                                "game_advice_apply",
                                tr("Apply All Staff Advice", "Aplicar Todos os Conselhos"),
                                {
                                  index: selectedInboxMessage.index,
                                  items: "all",
                                }
                              )
                            }
                          >
                            <Eye className="size-3" />
                            {tr("Preview Apply All", "Pré-visualizar Aplicar Todos")}
                          </Button>
                        </div>
                      </div>

                      {inboxViewDetail.advice.map((card, cIdx) => (
                        <div
                          key={`${card.topic}-${cIdx}`}
                          className="rounded-md border border-border/70 bg-[var(--bg-surface)] p-2.5"
                        >
                          <div className="mb-1.5 flex items-center justify-between text-[11px]">
                            <span className="font-semibold text-foreground">{card.topic}</span>
                            <span className="text-muted-foreground">
                              {[card.provider, card.role].filter(Boolean).join(" · ")}
                            </span>
                          </div>
                          <div className="flex flex-col gap-1">
                            {card.items.map((item) => {
                              const checked = selectedAdviceItems.includes(item.index);
                              return (
                                <button
                                  key={item.index}
                                  type="button"
                                  disabled={item.done}
                                  onClick={() =>
                                    setSelectedAdviceItems((prev) =>
                                      prev.includes(item.index)
                                        ? prev.filter((id) => id !== item.index)
                                        : [...prev, item.index]
                                    )
                                  }
                                  className={cn(
                                    "flex w-full items-start justify-between gap-2 rounded-md border px-2.5 py-1.5 text-left text-xs transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                                    item.done
                                      ? "border-border/40 bg-muted/30 opacity-60"
                                      : checked
                                        ? "border-sky-500/45 bg-sky-500/10"
                                        : "border-border/60 bg-[var(--bg-canvas)] hover:bg-muted/40"
                                  )}
                                >
                                  <div className="flex min-w-0 items-start gap-2">
                                    <span
                                      className={cn(
                                        "mt-0.5 flex size-3.5 shrink-0 items-center justify-center rounded border",
                                        item.done || checked
                                          ? "border-sky-600 bg-sky-600 text-white"
                                          : "border-muted-foreground/40"
                                      )}
                                    >
                                      {(item.done || checked) && <Check className="size-2.5" />}
                                    </span>
                                    <div className="min-w-0">
                                      <div className="font-medium text-foreground">
                                        {item.subject || item.group}
                                        {item.detail ? ` — ${item.detail}` : ""}
                                      </div>
                                      <div className="text-[11px] text-muted-foreground">
                                        {item.advice}
                                      </div>
                                    </div>
                                  </div>
                                  <Badge variant="outline" className="shrink-0 text-[10px]">
                                    {item.done ? tr("Done", "Aplicado") : item.action}
                                  </Badge>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}

                  {/* Last Inbox Result Card */}
                  {inboxLastActionResult && !inboxPendingGate && (
                    <div className="rounded-lg border border-border bg-[var(--bg-canvas)] p-3 text-xs">
                      <div className="mb-2 flex items-center gap-1.5 font-medium">
                        {inboxLastActionResult.ok ? (
                          <CheckCircle2 className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                        ) : (
                          <XCircle className="size-3.5 text-rose-600 dark:text-rose-400" />
                        )}
                        <span className="text-foreground">{inboxLastActionResult.summary}</span>
                        <Badge variant="outline" className="ml-auto text-[10px]">
                          {inboxLastActionResult.preview
                            ? tr("Preview", "Pré-visualização")
                            : tr("Applied", "Aplicado")}
                        </Badge>
                      </div>
                      {inboxLastActionResult.error && (
                        <div className="mb-2 rounded-md border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-800 dark:text-rose-200">
                          {inboxLastActionResult.error}
                        </div>
                      )}
                      <StructuredPayloadView payload={inboxLastActionResult.payload} isPt={isPt} />
                    </div>
                  )}
                </div>

                {/* Reply Options (`game_inbox_options` -> `game_inbox_respond`) with P0 Unified Write Gate */}
                <div className="border-t border-border bg-[var(--bg-elevated)] p-3">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="text-xs font-semibold text-foreground">
                      {tr("Reply Options", "Opções de Resposta")}
                    </span>
                    <Button
                      type="button"
                      size="xs"
                      variant="ghost"
                      onClick={() => void handleLoadInboxOptions(selectedInboxMessage)}
                      disabled={inboxOptionsLoading || !connected}
                    >
                      <RefreshCw className={cn("size-3", inboxOptionsLoading && "animate-spin")} />
                      {tr("Reload Options", "Recarregar Opções")}
                    </Button>
                  </div>

                  {inboxOptionsLoading ? (
                    <div className="flex items-center gap-2 py-2 text-xs text-muted-foreground">
                      <Loader2 className="size-3.5 animate-spin text-emerald-600 dark:text-emerald-400" />
                      <span>{tr("Reading live options...", "A ler opções...")}</span>
                    </div>
                  ) : inboxOptions.length === 0 ? (
                    <p className="text-xs text-muted-foreground">
                      {tr(
                        "No silent reply options returned for this message. Use Open Action if it opens a screen.",
                        "Sem opções de resposta silenciosa para esta mensagem. Usa Abrir Ação se abrir um ecrã."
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
                              type="button"
                              size="xs"
                              variant={picked ? "default" : "outline"}
                              aria-pressed={picked}
                              onClick={() => {
                                setSelectedReplyOption(opt);
                                setInboxAcceptConfirmation(Boolean(opt.requiresConfirmation));
                                setInboxReplyGate(null);
                              }}
                            >
                              <span className="mr-1 font-mono text-[10px] opacity-70">
                                #{opt.optionIndex}
                              </span>
                              {opt.label}
                            </Button>
                          );
                        })}
                      </div>

                      {selectedReplyOption && (
                        <div className="flex flex-col gap-2 rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="text-amber-900 dark:text-amber-200">
                                {tr("Selected:", "Selecionada:")}{" "}
                                <strong className="text-foreground">
                                  {selectedReplyOption.label}
                                </strong>
                              </span>
                              <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-muted-foreground">
                                <Switch
                                  size="sm"
                                  checked={inboxAcceptConfirmation}
                                  onCheckedChange={(checked) => {
                                    setInboxAcceptConfirmation(checked);
                                    setInboxReplyGate(null);
                                  }}
                                />
                                <span>{tr("Accept confirmation", "Aceitar confirmação")}</span>
                              </label>
                            </div>
                            <div className="flex items-center gap-1.5">
                              <Button
                                type="button"
                                size="xs"
                                variant="outline"
                                disabled={inboxResponding || !connected}
                                onClick={() => void handleInboxRespond(true)}
                              >
                                {inboxResponding ? (
                                  <Loader2 className="size-3 animate-spin" />
                                ) : (
                                  <Eye className="size-3" />
                                )}
                                {tr("Preview (Dry Run)", "Pré-visualizar (Dry Run)")}
                              </Button>
                              <Button
                                type="button"
                                size="xs"
                                variant="default"
                                disabled={
                                  inboxResponding || !connected || !isInboxReplyPreviewValid
                                }
                                title={
                                  !isInboxReplyPreviewValid
                                    ? tr(
                                        "Run Preview first to unlock Apply Reply",
                                        "Executa primeiro a Pré-visualização para desbloquear Aplicar Resposta"
                                      )
                                    : undefined
                                }
                                onClick={() => void handleInboxRespond(false)}
                              >
                                {inboxResponding ? (
                                  <Loader2 className="size-3 animate-spin" />
                                ) : isInboxReplyPreviewValid ? (
                                  <Send className="size-3" />
                                ) : (
                                  <Lock className="size-3" />
                                )}
                                {tr("Apply Reply", "Aplicar Resposta")}
                              </Button>
                            </div>
                          </div>

                          <div className="flex items-center gap-1.5 text-[11px]">
                            {isInboxReplyPreviewValid ? (
                              <>
                                <ShieldCheck className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                                <span className="text-emerald-800 dark:text-emerald-300">
                                  {tr(
                                    "Preview verified for exact arguments — Apply Reply unlocked.",
                                    "Pré-visualização validada para os argumentos atuais — Aplicar Resposta desbloqueado."
                                  )}
                                </span>
                              </>
                            ) : (
                              <>
                                <Lock className="size-3 text-amber-700 dark:text-amber-300" />
                                <span className="text-amber-900 dark:text-amber-200">
                                  {tr(
                                    "Write Gate: run Preview (Dry Run) before Apply Reply unlocks.",
                                    "Write Gate: executa Pré-visualização (Dry Run) para desbloquear Aplicar Resposta."
                                  )}
                                </span>
                              </>
                            )}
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
        /* Cohesive Domain Interactive Board: Quick Workflows Strip + Action Workbench */
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden">
          {/* Top Domain Quick Workflows Strip */}
          {activeQuickWorkflows.length > 0 && (
            <div className="shrink-0 rounded-xl border border-border bg-[var(--bg-surface)] p-2.5">
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
                  <Zap className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                  <span>
                    {domainTab === "matchday"
                      ? tr(
                          "Match Day — Simulate Match & Pre-Match Workflows",
                          "Dia de Jogo — Simular Jogo e Preparação"
                        )
                      : tr("Quick Workflow Actions", "Ações Rápidas do Domínio")}
                  </span>
                </div>
                {domainTab === "matchday" && (
                  <Badge
                    variant="outline"
                    className="border-emerald-500/40 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300"
                  >
                    {tr("Instant Result Simulation (ADR 0014)", "Simulação de Resultado (ADR 0014)")}
                  </Badge>
                )}
              </div>

              <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-6">
                {activeQuickWorkflows.map((wf) => {
                  const matchedTool = tools.find(
                    (item) =>
                      item.name === wf.toolName || (wf.fallbackNames ?? []).includes(item.name)
                  );
                  const isHeroSimulate = domainTab === "matchday" && wf.toolName === "game_match_play";
                  const isSelected = matchedTool?.name === selectedToolName;
                  const needsLive = matchedTool ? toolRequiresLiveConnection(matchedTool) : wf.toolName.startsWith("game_");
                  const isMutating = matchedTool?.mutating ?? false;

                  return (
                    <button
                      key={wf.toolName}
                      type="button"
                      disabled={runningAction}
                      onClick={() => handleQuickWorkflowClick(wf)}
                      title={needsLive && !connected ? offlineTooltip : wf.toolName}
                      className={cn(
                        "flex flex-col justify-between gap-1 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                        isHeroSimulate
                          ? "border-emerald-500/50 bg-emerald-500/12 hover:bg-emerald-500/20"
                          : isSelected
                            ? "border-primary/50 bg-primary/10"
                            : "border-border/70 bg-[var(--bg-canvas)] hover:bg-muted/50",
                        needsLive && !connected && "opacity-65"
                      )}
                    >
                      <div className="flex items-start justify-between gap-1">
                        <span
                          className={cn(
                            "text-xs font-semibold leading-tight",
                            isHeroSimulate
                              ? "text-emerald-800 dark:text-emerald-200"
                              : "text-foreground"
                          )}
                        >
                          {isPt ? wf.labelPt : wf.labelEn}
                        </span>
                        <Badge
                          variant="outline"
                          className={cn(
                            "h-4 shrink-0 px-1 text-[9px]",
                            isMutating
                              ? "border-amber-500/40 bg-amber-500/10 text-amber-800 dark:text-amber-300"
                              : "border-sky-500/40 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                          )}
                        >
                          {isMutating ? tr("Preview", "Pré-vis.") : tr("Read", "Ler")}
                        </Badge>
                      </div>
                      <span className="line-clamp-2 text-[10px] leading-snug text-muted-foreground">
                        {isPt ? wf.hintPt : wf.hintEn}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* Split-Pane Workbench: Domain Action List + Parameter Workbench */}
          <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 overflow-hidden lg:grid-cols-[340px_1fr]">
            {/* Left: Virtualized Searchable Action List for active domain */}
            <div className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-border bg-[var(--bg-surface)]">
              <div className="flex flex-col gap-2 border-b border-border bg-[var(--bg-elevated)] p-2.5">
                <div className="relative">
                  <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    value={toolSearch}
                    onChange={(e) => setToolSearch(e.target.value)}
                    placeholder={tr("Filter domain actions...", "Filtrar ações do domínio...")}
                    className="h-8 pl-8 text-xs"
                  />
                  {toolSearch && (
                    <button
                      type="button"
                      aria-label={tr("Clear search", "Limpar pesquisa")}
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
                      ["all", tr("All", "Todas")],
                      ["read", tr("Read", "Leitura")],
                      ["write", tr("Write", "Escrita")],
                      ["live", tr("Live", "Em Direto")],
                    ] as [AccessFilter, string][]
                  ).map(([id, label]) => (
                    <Button
                      key={id}
                      type="button"
                      size="xs"
                      variant={accessFilter === id ? "default" : "ghost"}
                      aria-pressed={accessFilter === id}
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
                    <Loader2 className="size-4 animate-spin text-emerald-600 dark:text-emerald-400" />
                    <span>{tr("Loading catalog...", "A carregar catálogo...")}</span>
                  </div>
                ) : filteredTools.length === 0 ? (
                  <div className="flex h-40 flex-col items-center justify-center gap-1 p-4 text-center text-xs text-muted-foreground">
                    <Wrench className="size-6 opacity-40" />
                    <span>
                      {tr(
                        "No actions match this filter.",
                        "Nenhuma ação corresponde ao filtro."
                      )}
                    </span>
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
                      const isLiveTool = toolRequiresLiveConnection(item);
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
                            "flex flex-col justify-center gap-1 border-b border-border/60 px-3 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
                            selected && "bg-emerald-500/12",
                            highlighted && "ring-1 ring-inset ring-emerald-500/60"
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
                                  item.destructive
                                    ? "border-rose-500/40 bg-rose-500/10 text-rose-700 dark:text-rose-300"
                                    : item.mutating
                                      ? "border-amber-500/40 bg-amber-500/10 text-amber-800 dark:text-amber-300"
                                      : "border-sky-500/40 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                                )}
                              >
                                {item.mutating ? tr("Write", "Escrita") : tr("Read", "Leitura")}
                              </Badge>
                              {isLiveTool ? (
                                <Badge
                                  variant="outline"
                                  className="h-4 border-emerald-500/40 bg-emerald-500/10 px-1.5 text-[9px] text-emerald-700 dark:text-emerald-300"
                                >
                                  Live
                                </Badge>
                              ) : (
                                <Badge
                                  variant="outline"
                                  className="h-4 px-1.5 text-[9px] text-muted-foreground"
                                >
                                  {item.backend === "save" ? "Save" : tr("Local", "Local")}
                                </Badge>
                              )}
                            </div>
                          </div>
                          <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                            <span className="truncate font-mono text-[10px]">{item.name}</span>
                            <span className="shrink-0 text-[10px]">
                              {item.domainLabel || item.category}
                            </span>
                          </div>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>

            {/* Right: Dynamic Form + P0 Unified Write Gate + Formatted Result + History */}
            <div className="flex min-h-0 flex-col gap-3 overflow-y-auto pr-0.5">
              {!selectedTool ? (
                <Card className="flex flex-1 items-center justify-center bg-[var(--bg-surface)]">
                  <CardContent className="flex flex-col items-center gap-2 py-12 text-xs text-muted-foreground">
                    <Wrench className="size-8 opacity-40" />
                    <span>
                      {tr(
                        "Select a workflow above or an action on the left to configure and run it.",
                        "Seleciona um fluxo acima ou uma ação à esquerda para configurar e executar."
                      )}
                    </span>
                  </CardContent>
                </Card>
              ) : (
                <>
                  {highlightedFromChat === selectedTool.name && (
                    <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-900 dark:text-emerald-200">
                      <div className="flex items-center gap-2">
                        <Sparkles className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                        <span>
                          {tr(
                            "Prefilled from OpenCode proposal. Review parameters below and run Preview before applying.",
                            "Pré-preenchido a partir da proposta do OpenCode. Revê os parâmetros abaixo e executa Pré-visualização antes de aplicar."
                          )}
                        </span>
                      </div>
                      <Button
                        type="button"
                        size="icon-xs"
                        variant="ghost"
                        aria-label={tr("Dismiss", "Fechar")}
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
                            {selectedTool.domainLabel || selectedTool.category}
                          </Badge>
                          <Badge
                            variant="outline"
                            className={cn(
                              "text-[10px]",
                              selectedTool.destructive
                                ? "border-rose-500/40 bg-rose-500/10 text-rose-700 dark:text-rose-300"
                                : selectedTool.mutating
                                  ? "border-amber-500/40 bg-amber-500/10 text-amber-800 dark:text-amber-300"
                                  : "border-sky-500/40 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                            )}
                          >
                            {selectedTool.destructive
                              ? tr("Destructive Write", "Escrita Destrutiva")
                              : selectedTool.mutating
                                ? tr("Write (Preview Required)", "Escrita (Pré-visualização Obrigatória)")
                                : tr("Read-Only", "Só Leitura")}
                          </Badge>
                          {selectedToolHasExpect && (
                            <Badge
                              variant="outline"
                              className="border-sky-500/40 bg-sky-500/10 text-[10px] text-sky-700 dark:text-sky-300"
                            >
                              {tr("Expect Guard", "Guarda Expect")}
                            </Badge>
                          )}
                          {toolRequiresLiveConnection(selectedTool) && (
                            <Badge
                              variant="outline"
                              className="border-emerald-500/40 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300"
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
                          {tr(
                            "This action takes no parameters.",
                            "Esta ação não requer parâmetros."
                          )}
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
                                      <span className="ml-0.5 text-rose-600 dark:text-rose-400">
                                        *
                                      </span>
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
                                        handleFormValueChange(param.name, checked)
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
                                        handleFormValueChange(param.name, next);
                                      }
                                    }}
                                  >
                                    <SelectTrigger className="w-full text-xs">
                                      <SelectValue>
                                        {typeof val === "string" && val
                                          ? val
                                          : tr("Select value...", "Selecionar valor...")}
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
                                      handleFormValueChange(param.name, e.target.value)
                                    }
                                    className="bg-[var(--bg-canvas)] font-mono text-xs"
                                  />
                                ) : (
                                  <Input
                                    type={param.type === "number" ? "number" : "text"}
                                    value={typeof val === "string" ? val : ""}
                                    onChange={(e) =>
                                      handleFormValueChange(param.name, e.target.value)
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
                            {tr(
                              "Additional Proposal Arguments (JSON)",
                              "Argumentos Adicionais (JSON)"
                            )}
                          </span>
                          <Textarea
                            rows={2}
                            value={extraArgsJson}
                            onChange={(e) => handleExtraArgsChange(e.target.value)}
                            className="bg-[var(--bg-canvas)] font-mono text-xs"
                          />
                        </div>
                      )}

                      {/* P0 Unified Write Gate Status Indicator */}
                      {selectedTool.mutating && (
                        <div
                          className={cn(
                            "flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs",
                            isWorkbenchPreviewValid
                              ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-900 dark:text-emerald-200"
                              : "border-amber-500/35 bg-amber-500/10 text-amber-900 dark:text-amber-200"
                          )}
                        >
                          <div className="flex items-center gap-2">
                            {isWorkbenchPreviewValid ? (
                              <ShieldCheck className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                            ) : (
                              <Lock className="size-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
                            )}
                            <span>
                              {isWorkbenchPreviewValid
                                ? previewGate?.plannedCount != null
                                  ? isPt
                                    ? `Pré-visualização validada: ${previewGate.plannedCount} alteração(ões) prevista(s)${selectedToolHasExpect ? ` · expect=${previewGate.plannedCount} será enviado automaticamente` : ""}.`
                                    : `Preview verified: ${previewGate.plannedCount} planned change(s)${selectedToolHasExpect ? ` · expect=${previewGate.plannedCount} will be passed automatically` : ""}.`
                                  : tr(
                                      "Preview verified for exact current parameters — Apply is unlocked.",
                                      "Pré-visualização validada para os parâmetros atuais — Aplicar desbloqueado."
                                    )
                                : tr(
                                    "Write Gate: run Preview (Dry Run) for the current parameters to unlock Apply.",
                                    "Write Gate: executa Pré-visualização (Dry Run) para os parâmetros atuais para desbloquear Aplicar."
                                  )}
                            </span>
                          </div>
                          {isWorkbenchPreviewValid && previewGate?.summary && (
                            <span className="text-[11px] opacity-85">{previewGate.summary}</span>
                          )}
                        </div>
                      )}

                      {/* Safety Gate Buttons */}
                      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                        <Button
                          type="button"
                          size="xs"
                          variant="ghost"
                          onClick={() => {
                            setFormValues(initFormValues(selectedTool));
                            setExtraArgsJson("");
                            setPreviewGate(null);
                          }}
                        >
                          <RotateCcw className="size-3" />
                          {tr("Reset", "Repor")}
                        </Button>

                        <div className="flex items-center gap-2">
                          {selectedTool.mutating ? (
                            <>
                              <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={runningAction || selectedToolNeedsLive}
                                title={selectedToolNeedsLive ? offlineTooltip : undefined}
                                onClick={() => void handleRunWorkbenchAction(true)}
                              >
                                {runningAction ? (
                                  <Loader2 className="size-3.5 animate-spin" />
                                ) : (
                                  <Eye className="size-3.5" />
                                )}
                                {tr("Preview (Dry Run)", "Pré-visualizar (Dry Run)")}
                              </Button>
                              <Button
                                type="button"
                                size="sm"
                                variant={selectedTool.destructive ? "destructive" : "default"}
                                disabled={
                                  runningAction ||
                                  selectedToolNeedsLive ||
                                  !isWorkbenchPreviewValid
                                }
                                title={
                                  selectedToolNeedsLive
                                    ? offlineTooltip
                                    : !isWorkbenchPreviewValid
                                      ? tr(
                                          "Preview must succeed for the current parameters first",
                                          "A pré-visualização tem de ter sucesso com os parâmetros atuais primeiro"
                                        )
                                      : undefined
                                }
                                onClick={() => void handleRunWorkbenchAction(false)}
                              >
                                {runningAction ? (
                                  <Loader2 className="size-3.5 animate-spin" />
                                ) : isWorkbenchPreviewValid ? (
                                  <ShieldAlert className="size-3.5" />
                                ) : (
                                  <Lock className="size-3.5" />
                                )}
                                {tr("Apply Now", "Aplicar Agora")}
                              </Button>
                            </>
                          ) : (
                            <Button
                              type="button"
                              size="sm"
                              variant="default"
                              disabled={runningAction || selectedToolNeedsLive}
                              title={selectedToolNeedsLive ? offlineTooltip : undefined}
                              onClick={() => void handleRunWorkbenchAction(false)}
                            >
                              {runningAction ? (
                                <Loader2 className="size-3.5 animate-spin" />
                              ) : (
                                <Play className="size-3.5" />
                              )}
                              {tr("Run Action", "Executar Ação")}
                            </Button>
                          )}
                        </div>
                      </div>
                    </CardContent>
                  </Card>

                  {/* Formatted Structured Result Card */}
                  {lastResult && (
                    <Card className="bg-[var(--bg-surface)]">
                      <CardHeader className="pb-2">
                        <div className="flex items-center justify-between gap-2">
                          <CardTitle className="flex items-center gap-1.5 text-xs">
                            {lastResult.ok ? (
                              <CheckCircle2 className="size-4 text-emerald-600 dark:text-emerald-400" />
                            ) : (
                              <XCircle className="size-4 text-rose-600 dark:text-rose-400" />
                            )}
                            <span>{lastResult.summary}</span>
                          </CardTitle>
                          <div className="flex items-center gap-1.5">
                            <Badge
                              variant="outline"
                              className={cn(
                                "text-[10px]",
                                lastResult.preview
                                  ? "border-sky-500/40 text-sky-700 dark:text-sky-300"
                                  : "border-emerald-500/40 text-emerald-700 dark:text-emerald-300"
                              )}
                            >
                              {lastResult.preview
                                ? tr("Preview", "Pré-visualização")
                                : tr("Applied", "Aplicado")}
                            </Badge>
                            <Button
                              type="button"
                              size="icon-xs"
                              variant="ghost"
                              aria-label={tr("Copy JSON", "Copiar JSON")}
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
                          <div className="mb-2.5 rounded-lg border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-800 dark:text-rose-200">
                            {lastResult.error}
                          </div>
                        )}
                        <StructuredPayloadView payload={lastResult.payload} isPt={isPt} />
                      </CardContent>
                    </Card>
                  )}

                  {/* Recent Run History */}
                  {runHistory.length > 0 && (
                    <Card size="sm" className="bg-[var(--bg-surface)]">
                      <CardHeader className="pb-1.5">
                        <CardTitle className="flex items-center gap-1.5 text-xs">
                          <History className="size-3.5 text-muted-foreground" />
                          {tr("Recent Run History", "Histórico Recente")}
                        </CardTitle>
                      </CardHeader>
                      <CardContent className="flex flex-col gap-1">
                        {runHistory.map((entry) => (
                          <button
                            key={entry.id}
                            type="button"
                            onClick={() => setLastResult(entry.result)}
                            className="flex items-center justify-between gap-2 rounded-md border border-border/50 bg-[var(--bg-canvas)] px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          >
                            <div className="flex min-w-0 items-center gap-2">
                              {entry.result.ok ? (
                                <CheckCircle2 className="size-3 shrink-0 text-emerald-600 dark:text-emerald-400" />
                              ) : (
                                <XCircle className="size-3 shrink-0 text-rose-600 dark:text-rose-400" />
                              )}
                              <span className="truncate font-mono text-[11px] text-foreground">
                                {entry.result.tool}
                              </span>
                              <Badge variant="outline" className="h-4 px-1 text-[9px]">
                                {entry.result.preview
                                  ? tr("Preview", "Pré-vis.")
                                  : tr("Apply", "Aplicar")}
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
        </div>
      )}
    </div>
  );
}
