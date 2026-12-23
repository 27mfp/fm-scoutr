export type Language = "en" | "pt";

const MESSAGES = {
  en: {
    // Nav groups
    "nav.group.career": "Career",
    "nav.group.scouting": "Scouting",
    "nav.group.system": "System",

    // Views
    "view.home": "Home",
    "view.squad": "Squad",
    "view.fixtures": "Fixtures",
    "view.manage": "Manage",
    "view.players": "Players",
    "view.staff": "Staff",
    "view.clubs": "Clubs",
    "view.compare": "Compare",
    "view.saves": "Saves",
    "view.tables": "Tables",
    "view.newgens": "NewGens",
    "view.settings": "Settings",

    // Save switcher & freshness
    "saves.noCareer": "No save selected",
    "saves.chooseFolder": "Choose save folder",
    "saves.refresh": "Refresh saves",
    "saves.import": "Import save",
    "saves.updateData": "Update data",
    "saves.notImported": "Not imported",
    "saves.stale": "Modified since import",
    "saves.upToDate": "Up to date",
    "saves.importing": "Importing snapshot...",
    "saves.careers": "Careers",
    "saves.lastPlayed": "Last played",
    "saves.count": "{count} saves",

    // Topbar & Live Bridge
    "live.connected": "Live Connected",
    "live.disconnected": "Live Offline",
    "live.match": "Live Match",
    "live.blockers": "{count} blocker(s)",
    "topbar.search": "Search...",
    "topbar.chat": "AI Agent",

    // Command Palette
    "cmd.placeholder": "Jump to view, player, club, manage tool or AI action...",
    "cmd.empty": "No matching commands or records.",
    "cmd.group.views": "Views",
    "cmd.group.actions": "Quick Actions",
    "cmd.group.chat": "OpenCode AI",
    "cmd.group.players": "Players",
    "cmd.group.clubs": "Clubs",
    "cmd.group.manage": "Manage Tools",
    "cmd.action.toggleSidebar": "Toggle Sidebar",
    "cmd.action.toggleChat": "Toggle AI Chat Panel",
    "cmd.action.importSave": "Import / Update Active Save",
    "cmd.action.newChat": "New AI Conversation",
    "cmd.action.toggleTheme": "Switch Dark / Light Theme",
    "cmd.action.toggleLang": "Switch Language (EN / PT)",

    // Chat Panel
    "chat.title": "AI Assistant",
    "chat.agent": "Agent",
    "chat.available": "Available",
    "chat.unavailable": "Unavailable",
    "chat.newConversation": "New chat",
    "chat.history": "History",
    "chat.searchHistory": "Search conversations...",
    "chat.noHistory": "No saved conversations yet.",
    "chat.exportMarkdown": "Export Markdown",
    "chat.close": "Close chat",
    "chat.model": "Model",
    "chat.searchModels": "Search models or providers...",
    "chat.noModels": "No models match.",
    "chat.recentModels": "Recent",
    "chat.effort": "Effort",
    "chat.speed": "Speed",
    "chat.readOnly": "Read-only",
    "chat.proposalsOn": "Proposals on",
    "chat.fogOn": "Fog of War",
    "chat.fogOff": "Full Vision",
    "chat.welcomeTitle": "Tactical & Scouting Copilot",
    "chat.welcomeSubtitle": "Grounded in your active save snapshot via Scoutr MCP tools.",
    "chat.placeholder": "Ask about tactics, signings, squad depth... (@ context, / commands)",
    "chat.send": "Send",
    "chat.stop": "Stop",
    "chat.thinking": "Reasoning",
    "chat.consultedScoutr": "Consulted Scoutr · {count}",
    "chat.proposalTitle": "Proposed Manage Action",
    "chat.openInManage": "Open in Manage",
    "chat.permissionTitle": "Permission Requested",
    "chat.foreignBlocked": "Blocked non-Scoutr tool",
    "chat.jumpLatest": "Jump to latest",
    "chat.context": "Context",
    "chat.addContext": "Add context",
    "chat.tokens": "Context usage",
    "chat.copied": "Copied to clipboard",
    "chat.exported": "Conversation exported to Markdown",
  },
  pt: {
    // Nav groups
    "nav.group.career": "Carreira",
    "nav.group.scouting": "Scouting",
    "nav.group.system": "Sistema",

    // Views
    "view.home": "Início",
    "view.squad": "Plantel",
    "view.fixtures": "Jogos",
    "view.manage": "Gestão",
    "view.players": "Jogadores",
    "view.staff": "Equipa Técnica",
    "view.clubs": "Clubes",
    "view.compare": "Comparar",
    "view.saves": "Gravações",
    "view.tables": "Tabelas",
    "view.newgens": "NewGens",
    "view.settings": "Definições",

    // Save switcher & freshness
    "saves.noCareer": "Nenhuma gravação",
    "saves.chooseFolder": "Escolher pasta",
    "saves.refresh": "Atualizar lista",
    "saves.import": "Importar gravação",
    "saves.updateData": "Atualizar dados",
    "saves.notImported": "Não importada",
    "saves.stale": "Alterada após importação",
    "saves.upToDate": "Atualizada",
    "saves.importing": "A importar snapshot...",
    "saves.careers": "Carreiras",
    "saves.lastPlayed": "Última jogada",
    "saves.count": "{count} gravações",

    // Topbar & Live Bridge
    "live.connected": "Jogo Ligado",
    "live.disconnected": "Jogo Offline",
    "live.match": "Jogo em Curso",
    "live.blockers": "{count} bloqueio(s)",
    "topbar.search": "Pesquisar...",
    "topbar.chat": "Agente IA",

    // Command Palette
    "cmd.placeholder": "Ir para vista, jogador, clube, ação de gestão ou IA...",
    "cmd.empty": "Sem resultados encontrados.",
    "cmd.group.views": "Vistas",
    "cmd.group.actions": "Ações Rápidas",
    "cmd.group.chat": "OpenCode IA",
    "cmd.group.players": "Jogadores",
    "cmd.group.clubs": "Clubes",
    "cmd.group.manage": "Ferramentas de Gestão",
    "cmd.action.toggleSidebar": "Alternar Barra Lateral",
    "cmd.action.toggleChat": "Alternar Painel de Chat IA",
    "cmd.action.importSave": "Importar / Atualizar Gravação Ativa",
    "cmd.action.newChat": "Nova Conversa IA",
    "cmd.action.toggleTheme": "Alternar Tema Escuro / Claro",
    "cmd.action.toggleLang": "Alternar Idioma (EN / PT)",

    // Chat Panel
    "chat.title": "Assistente IA",
    "chat.agent": "Agente",
    "chat.available": "Disponível",
    "chat.unavailable": "Indisponível",
    "chat.newConversation": "Nova conversa",
    "chat.history": "Histórico",
    "chat.searchHistory": "Pesquisar conversas...",
    "chat.noHistory": "Ainda sem conversas guardadas.",
    "chat.exportMarkdown": "Exportar Markdown",
    "chat.close": "Fechar chat",
    "chat.model": "Modelo",
    "chat.searchModels": "Pesquisar modelos ou fornecedores...",
    "chat.noModels": "Nenhum modelo encontrado.",
    "chat.recentModels": "Recentes",
    "chat.effort": "Esforço",
    "chat.speed": "Velocidade",
    "chat.readOnly": "Só leitura",
    "chat.proposalsOn": "Propostas ativas",
    "chat.fogOn": "Nevoeiro de Guerra",
    "chat.fogOff": "Visão Total",
    "chat.welcomeTitle": "Copiloto Tático e de Scouting",
    "chat.welcomeSubtitle": "Ligado ao snapshot da tua gravação através das ferramentas MCP do Scoutr.",
    "chat.placeholder": "Pergunta sobre tática, reforços, plantel... (@ contexto, / comandos)",
    "chat.send": "Enviar",
    "chat.stop": "Parar",
    "chat.thinking": "Raciocínio",
    "chat.consultedScoutr": "Consultou Scoutr · {count}",
    "chat.proposalTitle": "Ação de Gestão Proposta",
    "chat.openInManage": "Abrir no Manage",
    "chat.permissionTitle": "Pedido de Permissão",
    "chat.foreignBlocked": "Ferramenta externa bloqueada",
    "chat.jumpLatest": "Ir para o fim",
    "chat.context": "Contexto",
    "chat.addContext": "Adicionar contexto",
    "chat.tokens": "Uso de contexto",
    "chat.copied": "Copiado",
    "chat.exported": "Conversa exportada para Markdown",
  },
} as const;

export type MessageKey = keyof typeof MESSAGES.en;

export function t(
  key: MessageKey,
  lang: Language = "en",
  vars?: Record<string, string | number>
): string {
  const dict = MESSAGES[lang] ?? MESSAGES.en;
  let text: string = dict[key] ?? MESSAGES.en[key] ?? key;
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      text = text.replace(`{${k}}`, String(v));
    }
  }
  return text;
}
