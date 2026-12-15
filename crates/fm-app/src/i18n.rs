//! Lightweight UI translation table for English and Portuguese.
//!
//! Keys are the canonical English UI strings so call sites can write `i18n::tr(lang, "Players")`
//! or `i18n::tr(lang, tab.label())` directly, and any unmapped string falls back to itself rather
//! than rendering empty text.

use serde::{Deserialize, Serialize};

/// Supported UI languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Portuguese,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Portuguese];

    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Portuguese => "Português",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Portuguese => "pt",
        }
    }
}

macro_rules! translations {
    ($($en:literal => $pt:literal),* $(,)?) => {
        #[cfg(test)]
        pub const ALL_KEYS: &[&str] = &[$($en),*];

        /// Translate a UI label into `lang`. Unmapped keys return `key` unchanged.
        pub fn tr(lang: Language, key: &str) -> &str {
            match lang {
                Language::English => key,
                Language::Portuguese => match key {
                    $($en => $pt,)*
                    other => other,
                },
            }
        }
    };
}

translations! {
    "Home" => "Início", "Players" => "Jogadores", "Clubs" => "Clubes", "Staff" => "Equipa Técnica",
    "Compare" => "Comparar", "Saves" => "Gravações", "Tables" => "Tabelas", "Squad" => "Plantel",
    "Fixtures" => "Calendário", "Manage" => "Gerir",
    "Career" => "Carreira", "Careers" => "Carreiras", "Inbox" => "Caixa de Entrada", "Tactics" => "Táticas",
    "Match Day" => "Dia de Jogo", "Recruitment" => "Recrutamento", "Club & Board" => "Clube e Direção",
    "Training" => "Treino", "Save Tools" => "Ferramentas de Gravação", "Diagnostics" => "Diagnóstico",
    "All Actions" => "Todas as Ações",
    "Review offer" => "Rever proposta", "Check State" => "Verificar Estado", "Checking…" => "A verificar…", "Launch" => "Iniciar",
    "Load Career" => "Carregar Carreira", "Load Selected" => "Carregar Selecionado",
    "Save" => "Guardar", "Continue" => "Continuar", "Advance" => "Avançar",
    "Auto-poll" => "Atualização automática", "Auto-poll · On" => "Atualização automática · Ativa",
    "Auto-poll · Off" => "Atualização automática · Inativa", "Cancel" => "Cancelar",
    "Fog of War" => "Nevoeiro de Guerra", "Fog of War · On" => "Nevoeiro de Guerra · Ativo",
    "Fog of War · Off" => "Nevoeiro de Guerra · Inativo", "Check Bridge Setup" => "Verificar Ligação",
    "Settings" => "Definições", "Dates & time" => "Datas e hora",
    "Appearance & updates" => "Aspeto e atualizações", "Money & wages" => "Dinheiro e salários",
    "Live game bridge" => "Ligação ao jogo", "Player photos & club logos" => "Fotos de jogadores e emblemas",
    "Local data" => "Dados locais", "Language" => "Idioma",
    "Command Palette" => "Paleta de Comandos", "Search commands…" => "Pesquisar comandos…",
    "Search commands..." => "Pesquisar comandos...", "Jump to tab" => "Ir para separador",
    "Actions" => "Ações", "Quick actions" => "Ações rápidas",
    "No matching commands" => "Nenhum comando encontrado", "Close" => "Fechar",
    "Import save" => "Importar gravação", "Importing…" => "A importar…", "Refresh data" => "Atualizar dados", "Reload" => "Recarregar",
    "Update data" => "Atualizar dados", "Back" => "Voltar", "Apply" => "Aplicar",
    "Preview" => "Pré-visualizar", "Clear" => "Limpar", "Manage Game" => "Gerir Jogo", "Search" => "Procurar",
    "Shortlist" => "Lista Preferencial", "Edit" => "Editar", "Stop editing" => "Parar edição",
    "Undo" => "Desfazer", "Undoing…" => "A desfazer…", "Reset" => "Repor",
    "Save & Test" => "Guardar e testar", "Use default" => "Usar predefinição",
    "Notes" => "Notas", "Custom Presets" => "Predefinições personalizadas",
    "Last played" => "Última jogada", "Latest" => "Último", "Show fewer" => "Mostrar menos",
    "Columns" => "Colunas", "Nationality" => "Nacionalidade", "Wage" => "Salário",
    "Value" => "Valor", "Est. Value" => "Valor Est.", "Contract" => "Contrato",
    "Best Role" => "Melhor Função", "Overview" => "Resumo", "Finances" => "Finanças",
    "Facilities & Stadium" => "Instalações e Estádio", "Affiliates & Sponsors" => "Afiliados e Patrocínios",
    "Not listed" => "Sem valor", "Reputation" => "Reputação", "Condition" => "Condição",
    "Match sharpness" => "Ritmo de jogo", "Position familiarity" => "Familiaridade posicional",
    // The Chat panel.
    "Use local Pi models" => "Usar modelos do Pi local",
    "This profile has no compatible local model." => "Este perfil não tem modelos locais compatíveis.",
    "Choose a compatible local model. No fallback." => "Escolhe um modelo local compatível. Não será selecionado outro automaticamente.",
    "Excluded models" => "Modelos excluídos",
    "Missing or invalid model ID" => "ID do modelo em falta ou inválido",
    "Ambiguous model ID" => "ID do modelo ambíguo",
    "Invalid or duplicate API or destination" => "API ou destino inválido ou duplicado",
    "Anthropic Messages transport is not supported" => "O transporte Anthropic Messages não é suportado",
    "Unsupported model transport" => "Transporte do modelo não suportado",
    "Model-specific destinations are not supported" => "Destinos específicos do modelo não são suportados",
    "Invalid or unsupported model metadata" => "Metadados do modelo inválidos ou não suportados",
    "Isolated" => "Isolado",
    "Reasoning" => "Raciocínio",
    "Choose…" => "Escolher…",
    "Model" => "Modelo",
    "Reload Pi models" => "Recarregar modelos do Pi",
    "Local Pi: review the provider, helper and destination in Settings → Chat before sending." => "Pi local: revê o fornecedor, o comando e o destino em Definições → Chat antes de enviar.",
    "Unsupported Pi profile. Use cliproxyapi on 127.0.0.1 and an absolute helper path. No fallback." => "Perfil Pi não suportado. Usa cliproxyapi em 127.0.0.1 e um comando com caminho absoluto. O envio está bloqueado.",
    "On send, Pi can run this program for each request and send its output as a key, along with your question and save context, to this endpoint. It may forward data and bill you. Trust both first." => "Ao enviar, o Pi pode executar este programa em cada pedido e enviar a chave devolvida, a pergunta e o contexto da gravação para este destino. O serviço pode reencaminhar os dados e cobrar. Confirma que confias em ambos.",
    "Profile changed or helper unavailable. Review and reload." => "Perfil alterado ou comando indisponível. Revê e recarrega.",
    "Revoke authorization" => "Revogar autorização",
    "Authorize this helper and destination for this session" => "Autorizar comando e destino nesta sessão",

    "Signals" => "Sinais", "Off" => "Desligadas", "On" => "Ligadas", "Agent" => "Agente", "Command" => "Comando", "Use this command" => "Usar este comando", "Custom" => "Personalizado",
    "Subscription" => "Subscrição", "API key" => "Chave de API",
    "Claude uses the login of your own Claude Code." => "O Claude usa a sessão do teu próprio Claude Code.",
    "Scoutr hides this variable from it, so an exported key is not billed:" => "O Scoutr esconde-lhe esta variável, para que uma chave exportada não seja cobrada:",
    "It isn't set where Scoutr started." => "Não está definida onde o Scoutr arrancou.", "It is set." => "Está definida.",
    "Scoutr never stores the key: Claude reads it from" => "O Scoutr nunca guarda a chave: o Claude lê-a de",
    "Claude: subscription or API key" => "Claude: subscrição ou chave de API",
    "The agent may propose a write; you open it in Manage and save it yourself." =>
        "O agente pode propor uma escrita; tu abre-la em Gerir e gravas tu.",
    "Write proposals" => "Propostas de escrita", "Ask the Chat" => "Perguntar ao Chat", "Type a question after ?" => "Escreve uma pergunta depois de ?", "Ask about your save…" => "Pergunta sobre a tua gravação…",
    "Conversations" => "Conversas", "New conversation" => "Nova conversa",
    "Close the Chat (Ctrl+J)" => "Fechar o Chat (Ctrl+J)",
    "This custom agent has no fence of its own: only Scoutr's refusal keeps it to Scoutr's tools." =>
        "Este agente personalizado não tem vedação própria: só a recusa do Scoutr o limita às ferramentas do Scoutr.",
    "Try again" => "Tentar de novo",
    "Fog of war: on" => "Nevoeiro de guerra: ligado", "Fog of war: off" => "Nevoeiro de guerra: desligado",
    "Read-only: the agent proposes, you apply" => "Só leitura: o agente propõe, tu aplicas",
    "Ready" => "Pronto", "Subscription or API key" => "Subscrição ou chave de API", "ACP command" => "Comando ACP",
    "Mention a player, club or staff (@)" => "Mencionar jogador, clube ou staff (@)", "Commands (/)" => "Comandos (/)",
    "Send (Enter) · Shift+Enter for a new line" => "Enviar (Enter) · Shift+Enter para nova linha",
    "Context used" => "Contexto usado",
    "Ask about your squad, a player or the next match. Each question carries what the window shows: the save, the club, the date, the view and the selection." =>
        "Pergunta sobre o plantel, um jogador ou o próximo jogo. Cada pergunta leva o que a janela mostra: a gravação, o clube, a data, a vista e a seleção.",
    "Starting the agent…" => "A iniciar o agente…", "Answering…" => "A responder…", "Loading…" => "A carregar…",
    "Not started" => "Por iniciar",
    "This agent couldn't resume this conversation. It stays readable here; your next question will start a new one." =>
        "Este agente não conseguiu retomar esta conversa. Fica legível aqui; a tua próxima pergunta iniciará uma nova.",
    "This agent couldn't resume the conversation, so a new one started." =>
        "Este agente não conseguiu retomar a conversa, por isso iniciou-se uma nova.",
    "That conversation is gone." => "Essa conversa já não existe.",
    "I've signed in, try again" => "Já iniciei sessão, tentar de novo", "Choose another agent" => "Escolher outro agente",
    "Sign-in needed" => "É preciso iniciar sessão", "The agent couldn't start" => "O agente não conseguiu arrancar",
    "No conversations in this career yet." => "Ainda não há conversas nesta carreira.", "Delete" => "Apagar",
    "From the agent" => "Do agente", "Stop" => "Parar", "Send" => "Enviar",
    "Thought" => "Raciocínio", "Consulted Scoutr" => "Consultou o Scoutr",
    "Blocked: the agent tried to use" => "Bloqueado: o agente tentou usar",
    "The agent ran a tool outside Scoutr" => "O agente usou uma ferramenta fora do Scoutr",
    "Copy" => "Copiar", "Plan" => "Plano", "Open in Manage" => "Abrir em Gerir", "Proposal" => "Proposta",
    "The agent wants to use" => "O agente quer usar", "Allowed" => "Permitido", "Refused" => "Recusado",
    "Cancelled" => "Cancelado", "You stopped the answer." => "Paraste a resposta.",
    "The agent refused to answer." => "O agente recusou responder.",
    "The answer reached the agent's token limit." => "A resposta chegou ao limite de tokens do agente.",
    "The agent stopped after too many steps." => "O agente parou após demasiados passos.",
    "Saved" => "Guardado", "Live bridge connected" => "Ligação ao jogo ativa", "date unreadable" => "data ilegível",
    "no date" => "sem data",
    "In-game date" => "Data no jogo", "Not imported yet" => "Ainda não importada", "Moving…" => "A mover…",
    "Remove" => "Remover", "More actions" => "Mais ações",
    "Refresh saves" => "Atualizar gravações",
    "Show careers and saves" => "Mostrar carreiras e gravações",
    "Expand sidebar (Ctrl+B)" => "Expandir barra lateral (Ctrl+B)",
    "Collapse sidebar (Ctrl+B)" => "Recolher barra lateral (Ctrl+B)",
    "Manage Game (Alt+8)" => "Gerir Jogo (Alt+8)",
    "Finding saves…" => "A procurar gravações…", "No saves yet" => "Ainda sem gravações",
    "Checking your Football Manager save folders." => "A verificar as pastas de gravações do Football Manager.",
    "New saves appear here automatically." => "As novas gravações aparecem aqui automaticamente.",
    "Finding your saves" => "A procurar as tuas gravações",
    "No saves found yet" => "Ainda não foram encontradas gravações",
    "Choose a save" => "Escolhe uma gravação",
    "Scoutr is checking the folders where Football Manager stores your saves." =>
        "O Scoutr está a verificar as pastas onde o Football Manager guarda as tuas gravações.",
    "Save a career in Football Manager to start exploring players, clubs and squads." =>
        "Guarda uma carreira no Football Manager para começar a explorar jogadores, clubes e plantéis.",
    "Choose a save in the sidebar to explore its players, clubs and squad." =>
        "Escolhe uma gravação na barra lateral para explorar os seus jogadores, clubes e plantel.",
    "Import" => "Importar",
    "Keep browsing while data imports" => "Podes continuar a navegar enquanto os dados são importados",
    "Move to Trash" => "Mover para o lixo",
    "Import this save to browse its players." => "Importa esta gravação para ver os jogadores.",
    "Scoutr reads the save once and keeps the players on this computer, so browsing stays fast." =>
        "O Scoutr lê a gravação uma vez e guarda os jogadores neste computador, para a consulta ser rápida.",
    "Search by name" => "Procurar por nome", "Search clubs" => "Procurar clubes",
    "Search staff" => "Procurar equipa técnica", "Club" => "Clube",
    "Position: ST, DC" => "Posição: ST, DC",
    "min" => "mín", "max" => "máx", "raw max" => "máx bruto", "YYYY-MM-DD" => "AAAA-MM-DD",
    "Name this filter" => "Dar nome a este filtro",
    "Jump to tab, player, club, or any of the 158 actions…" =>
        "Ir para separador, jogador, clube ou qualquer uma das 158 ações…",
    "Add a career note…" => "Adicionar uma nota da carreira…",
    "Filters" => "Filtros", "Ability, age, wage, contract and value filters" =>
        "Filtros de capacidade, idade, salário, contrato e valor",
    "Clear filters" => "Limpar filtros", "My club only" => "Só o meu clube",
    "Keep only players at the club your manager runs" => "Mostrar apenas jogadores do clube que o teu treinador gere",
    "Shortlist only" => "Só lista preferencial",
    "Keep only the players starred in this career" => "Mostrar apenas os jogadores marcados nesta carreira",
    "Men only" => "Só masculino", "Women only" => "Só feminino",
    "Saved filters" => "Filtros guardados", "Save filter" => "Guardar filtro",
    "Keep the filters and toggles as they stand under this name" =>
        "Guardar os filtros e opções atuais com este nome",
    "No saved filters yet." => "Ainda não há filtros guardados.",
    "Apply this saved filter" => "Aplicar este filtro guardado",
    "Delete this saved filter" => "Apagar este filtro guardado",
    "Columns:" => "Colunas:",
    "Age min" => "Idade mín", "Age max" => "Idade máx",
    "Max wage (raw)" => "Salário máx (bruto)", "Contract ends before" => "Contrato termina antes de",
    "Max value (raw)" => "Valor máx (bruto)", "Min familiarity" => "Familiaridade mín",
    "Familiarity applies with a position filter (1–20). Wage and value are raw save units." =>
        "A familiaridade aplica-se com um filtro de posição (1–20). Salário e valor estão em unidades brutas da gravação.",
    "Searching names…" => "A procurar nomes…",
    "Reading the imported players…" => "A ler os jogadores importados…",
    "Loading players…" => "A carregar jogadores…",
    "This snapshot contains no players." => "Este snapshot não contém jogadores.",
    "Check the search or filter error above." => "Verifica o erro de pesquisa ou filtro acima.",
    "No players match these filters. Try changing or clearing the filters." =>
        "Nenhum jogador corresponde a estes filtros. Tenta alterar ou limpar os filtros.",
    " · Scroll for columns · Click a row for profile" => " · Desliza para mais colunas · Clica numa linha para ver o perfil",
    " · Click a row for profile" => " · Clica numa linha para ver o perfil",
    "Sync shortlist from Live Game" => "Sincronizar a lista de observação do jogo",
    "Syncing…" => "A sincronizar…", "Highlight players of" => "Realçar jogadores do",
    "Choose optional columns for the Players table" => "Escolher colunas opcionais da tabela de jogadores",
    "Export CSV" => "Exportar CSV",
    "Ask your own agent about this save. It reaches Scoutr's tools only, and reads them as Manage does." =>
        "Pergunta ao teu próprio agente sobre esta gravação. Só acede às ferramentas do Scoutr e lê os dados tal como em Gerir.",
    "Run `claude` once in a terminal and log in." => "Corre `claude` uma vez num terminal e inicia sessão.",
    "Run `codex login` once in a terminal and sign in with ChatGPT." =>
        "Corre `codex login` uma vez num terminal e inicia sessão com o ChatGPT.",
    "Run `agy` once in a terminal and log in with Google." => "Corre `agy` uma vez num terminal e inicia sessão com o Google.",
    // Settings.
    "Date format" => "Formato de data", "Time format" => "Formato de hora",
    "Seconds" => "Segundos", "Hidden" => "Ocultos", "Show seconds" => "Mostrar segundos",
    "Time zone for saved files" => "Fuso horário das gravações",
    "Imported data timestamp" => "Data/hora dos dados importados",
    "Restore defaults" => "Repor predefinições",
    "Changes are saved automatically." => "As alterações são guardadas automaticamente.",
    "Choose how dates and times appear in Scoutr. The game and your save files are not changed." =>
        "Escolhe como as datas e horas aparecem no Scoutr. O jogo e as tuas gravações não são alterados.",
    "24-hour" => "24 horas", "12-hour (AM/PM)" => "12 horas (AM/PM)",
    "Local (device)" => "Local (dispositivo)", "Relative" => "Relativa",
    "Exact date & time" => "Data e hora exatas",
    "Data imported 2 days ago" => "Dados importados há 2 dias",
    "In-game" => "No jogo", "Last saved" => "Última gravação", "Data imported" => "Dados importados",
    "Theme" => "Tema", "Match system" => "Seguir o sistema", "Light" => "Claro", "Dark" => "Escuro",
    "Interface scale" => "Escala da interface", "Automatic import" => "Importação automática",
    "Choose how Scoutr looks and whether a save the game writes is imported automatically." =>
        "Escolhe o aspeto do Scoutr e se uma gravação escrita pelo jogo é importada automaticamente.",
    "Automatic import reads the save in the background and adds a snapshot. It can take up to a minute and about 400 MB per snapshot." =>
        "A importação automática lê a gravação em segundo plano e adiciona um snapshot. Pode demorar até um minuto e ocupar cerca de 400 MB por snapshot.",
    "Currency" => "Moeda", "Raw save units" => "Unidades brutas da gravação",
    "Divide raw values by (with a currency chosen)" => "Dividir valores brutos por (com moeda selecionada)",
    "1 · as stored" => "1 · como guardado",
    "Wage period" => "Período salarial", "As stored" => "Como guardado",
    "Weekly" => "Semanal", "Monthly" => "Mensal", "Yearly" => "Anual",
    "Transfer value" => "Valor de transferência",
    "Weekly wage" => "Salário semanal",
    "Display only. Scoutr never converts or rewrites the raw values in your save." =>
        "Apenas visualização. O Scoutr nunca converte nem reescreve os valores brutos da gravação.",
    "Checking installed graphics…" => "A verificar gráficos instalados…",
    "Choose folder" => "Escolher pasta", "Rescan" => "Procurar de novo",
    "Scoutr uses graphics already installed on your computer. Missing images are shown as initials." =>
        "O Scoutr usa os gráficos já instalados no teu computador. As imagens em falta aparecem como iniciais.",
    "Show technical details" => "Mostrar detalhes técnicos",
    "Hide technical details" => "Ocultar detalhes técnicos",
    "Your saves stay on your computer. Imported player data is stored locally for faster browsing." =>
        "As tuas gravações ficam no teu computador. Os dados importados são guardados localmente para navegação rápida.",
    "Searching standard Football Manager folders automatically" =>
        "A procurar automaticamente nas pastas habituais do Football Manager",
    "All processing is local" => "Todo o processamento é local",
    "Bridge address (blank uses FM_BRIDGE_ADDR or 127.0.0.1:27127)" =>
        "Endereço da ligação (vazio usa FM_BRIDGE_ADDR ou 127.0.0.1:27127)",
    "Fog of War for save actions in Manage" => "Nevoeiro de Guerra nas ações de gravação em Gerir",
    "Off · Full save data" => "Desligado · Dados completos da gravação",
    "On · Hide CA/PA & rivals" => "Ligado · Ocultar CA/PA e rivais",
    "Auto-poll Live Bridge (5s)" => "Atualização automática da ligação (5s)",
    "Refreshes live game connection state every 5 seconds on Manage and Home." =>
        "Atualiza o estado da ligação ao jogo a cada 5 segundos em Gerir e Início.",
    "Steam launch option (Linux / Proton)" => "Opção de arranque do Steam (Linux / Proton)",
    "Copy launch option" => "Copiar opção de arranque", "Copied" => "Copiado",
    "Check Bridge Setup (Doctor)" => "Verificar configuração da ligação (Doctor)",
    "Checking setup…" => "A verificar configuração…",
    "Preview Plugin Setup" => "Pré-visualizar instalação do plugin",
    "Install / Update Plugin" => "Instalar / Atualizar plugin", "Installing…" => "A instalar…",
    "Open Manage Workspace" => "Abrir área de Gestão",
    "Plugin Setup Completed" => "Instalação do plugin concluída",
    "Plugin Setup Preview (no files written)" => "Pré-visualização do plugin (sem escrever ficheiros)",
    "Connect directly to Football Manager through the FmAgent BepInEx plugin — no MCP client needed." =>
        "Liga-te diretamente ao Football Manager através do plugin BepInEx FmAgent — sem precisar de cliente MCP.",
    // Palette, Catalog, Saves, Tables, Compare, Fixtures.
    "Preferences" => "Preferências", "Free agent" => "Jogador livre",
    " · Scroll sideways for more columns" => " · Desliza para o lado para mais colunas",
    " · Click a club for its profile" => " · Clica num clube para ver o perfil",
    " · Click a row for the profile" => " · Clica numa linha para ver o perfil",
    "Reading the imported rows…" => "A ler os registos importados…",
    "Import this save to browse its clubs and staff." => "Importa esta gravação para ver clubes e equipa técnica.",
    "Loading records…" => "A carregar registos…",
    "This snapshot contains no records." => "Este snapshot não contém registos.",
    "No records match this name. Try a different name or clear the search." =>
        "Nenhum registo corresponde a este nome. Tenta outro nome ou limpa a pesquisa.",
    "Choose save folder" => "Escolher pasta de gravações",
    "No saves found" => "Nenhuma gravação encontrada",
    "Scoutr looks for .fm files in Football Manager’s usual save folders, including Steam/Proton and Documents. Choose a folder to search for this session." =>
        "O Scoutr procura ficheiros .fm nas pastas habituais do Football Manager, incluindo Steam/Proton e Documentos. Escolhe uma pasta para pesquisar nesta sessão.",
    "Restore" => "Restaurar", "Restore anyway" => "Restaurar na mesma",
    "No copies of this save yet; Back up writes the first one." =>
        "Ainda não há cópias desta gravação; Criar cópia guarda a primeira.",
    "Back up" => "Criar cópia", "Backups" => "Cópias de segurança",
    "Backing up: copying the save into its backup folder…" =>
        "A criar cópia: a copiar a gravação para a pasta de cópias…",
    "Restoring: replacing the save with the copy…" =>
        "A restaurar: a substituir a gravação pela cópia…",
    "Backup stopped" => "Cópia interrompida", "Restore stopped" => "Restauro interrompido",
    "Prune" => "Limpar", "Dry run" => "Simulação", "Prune catalog" => "Limpar catálogo",
    "Pruning: deleting the snapshots and vacuuming the catalog…" =>
        "A limpar: a apagar os snapshots e a compactar o catálogo…",
    "Prune stopped" => "Limpeza interrompida",
    "Load in Live Game" => "Carregar no Jogo",
    "copies of the selected save, catalog retention and edit undo history" =>
        "cópias da gravação selecionada, retenção do catálogo e histórico de desfazer edições",
    "No edit journals yet. Player edits and squad presets record journals here for undo." =>
        "Ainda não há registos de edição. As edições de jogadores e predefinições de plantel ficam registadas aqui para desfazer.",
    "copy on disk" => "cópia no disco", "edited copy missing" => "cópia editada em falta",
    "Refresh" => "Atualizar", "Edit history & undo" => "Histórico de edições e desfazer",
    "Choose table" => "Escolher tabela", "Read directly from the save file" => "Lido diretamente do ficheiro da gravação",
    "Season" => "Época", "All seasons" => "Todas as épocas",
    "Click a row to see every field it holds." => "Clica numa linha para ver todos os seus campos.",
    "Compare needs two imported snapshots: import the same save twice, or two saves." =>
        "Comparar precisa de dois snapshots importados: importa a mesma gravação duas vezes, ou duas gravações diferentes.",
    "Comparing the two snapshots…" => "A comparar os dois snapshots…",
    "reading the pair from the catalog…" => "a ler o par do catálogo…",
    "Older snapshot" => "Snapshot anterior", "Newer snapshot" => "Snapshot mais recente",
    "‹ older" => "‹ anterior", "newer ›" => "mais recente ›",
    "Table" => "Tabela", "Old rows" => "Antigas", "New rows" => "Novas",
    "Unchanged" => "Iguais", "Added" => "Adicionadas", "Removed" => "Removidas",
    "Keys+" => "Chaves+", "Keys-" => "Chaves-", "Changed" => "Alteradas",
    "Every row above is one table; select one to list the keys that differ." =>
        "Cada linha acima é uma tabela; seleciona uma para listar as chaves que mudaram.",
    "Show more" => "Mostrar mais", "Show less" => "Mostrar menos",
    "Copy value" => "Copiar valor", "Copy the whole old -> new value" => "Copiar o valor completo antigo -> novo",
    "All" => "Todos", "Upcoming" => "Próximos", "Played" => "Jogados",
    "Opposition Report" => "Relatório do Adversário",
    "Reading fixtures from the save file…" => "A ler o calendário do ficheiro da gravação…",
    "No fixtures found for the managed club in this save." =>
        "Não foram encontrados jogos para o clube gerido nesta gravação.",
    "No fixtures match this filter." => "Nenhum jogo corresponde a este filtro.",
    "MATCH PLAYER STATS" => "ESTATÍSTICAS DOS JOGADORES NO JOGO",
    "No per-player match stats available for this fixture." =>
        "Não há estatísticas individuais disponíveis para este jogo.",
    "Player" => "Jogador",
    // Home, Squad, Profiles, Compare & Edit.
    "Loading club dashboard…" => "A carregar o painel do clube…",
    "Reading squad, fixtures, finances and injuries from the selected save." =>
        "A ler plantel, calendário, finanças e lesões da gravação selecionada.",
    "Read this dashboard from the save again" => "Ler novamente este painel a partir da gravação",
    "Managed Club" => "Clube Gerido",
    "NEXT MATCH" => "PRÓXIMO JOGO",
    "No upcoming fixtures scheduled in this save." => "Não há próximos jogos agendados nesta gravação.",
    "RECENT RESULTS" => "RESULTADOS RECENTES",
    "No completed matches recorded yet." => "Ainda não há jogos terminados registados.",
    "SQUAD HEALTH" => "ESTADO DO PLANTEL",
    "First Team" => "Equipa Principal", "Avg Age" => "Idade Média", "Avg CA" => "CA Médio",
    "Expiring ≤ 6m" => "A expirar ≤ 6m", "Injured" => "Lesionados",
    "Loaned In" => "Emprestados (entr.)", "Loaned Out" => "Emprestados (saída)",
    "Suspended" => "Suspensos", "Active Injuries" => "Lesões Ativas",
    "FINANCES" => "FINANÇAS", "Balance" => "Saldo", "Income" => "Receitas", "Expenditure" => "Despesas",
    "Back to my club" => "Voltar ao meu clube",
    "Reading the club and its players out of the save…" => "A ler o clube e os seus jogadores da gravação…",
    "Live management:" => "Gestão em direto:",
    "Team Sheet" => "Equipa Titular", "Register Squad" => "Inscrever Plantel",
    "Squad Numbers" => "Números de Camisola", "Captains" => "Capitães",
    "Squad Planner" => "Planeamento do Plantel", "Dynamics" => "Dinâmica",
    "First-team lines" => "Linhas da equipa principal", "All-player lines" => "Linhas de todos os jogadores",
    "Avg age" => "Idade média", "Avg CA/PA" => "CA/PA médio",
    "Expiring ≤6m" => "A expirar ≤6m", "Loaned in" => "Emprestados (entr.)",
    "Loaned out" => "Emprestados (saída)", "Suspension records" => "Registos de suspensão",
    "Best XI & Roles" => "Melhor XI e Funções", "Best XI & Roles · Hide" => "Melhor XI e Funções · Ocultar",
    "First team only · On" => "Só equipa principal · Ligado",
    "First team only · Off" => "Só equipa principal · Desligado",
    "Apply Lineup in Live Game" => "Aplicar Onze no Jogo",
    "No eligible players found for this squad scope." => "Não foram encontrados jogadores elegíveis neste plantel.",
    "Bench:" => "Suplentes:",
    "Squad actions" => "Ações de plantel",
    "Custom edit…" => "Edição personalizada…", "Custom edit · Hide" => "Edição personalizada · Ocultar",
    "writes a new save copy" => "cria uma nova cópia da gravação",
    "The club this save names holds no players in it." => "O clube indicado nesta gravação não tem jogadores.",
    "Select a player above to inspect their full profile." => "Seleciona um jogador acima para ver o perfil completo.",
    "Edit stats" => "Editar atributos",
    "Return to the players table" => "Voltar à tabela de jogadores",
    "Open the Chat with this player named" => "Abrir o Chat com este jogador mencionado",
    "Comparing" => "A comparar",
    "Loading this player's full profile…" => "A carregar o perfil completo deste jogador…",
    "Reading one archived record; the save file is not reopened." =>
        "A ler um registo arquivado; o ficheiro da gravação não é reaberto.",
    "Profile unavailable" => "Perfil indisponível",
    "From the selected imported snapshot" => "Do snapshot importado selecionado",
    "Show this club's players in the table" => "Mostrar os jogadores deste clube na tabela",
    "Sharpness" => "Ritmo", "Best Roles:" => "Melhores Funções:", "Live:" => "Em direto:",
    "Manager Note" => "Nota do Treinador", "Manager Note:" => "Nota do Treinador:",
    "Add note" => "Adicionar nota", "Edit note" => "Editar nota", "Save note" => "Guardar nota",
    "Done" => "Concluído", "No note yet" => "Ainda sem nota",
    "Return to the club table" => "Voltar à tabela de clubes",
    "View squad" => "Ver plantel", "Transfer Budget" => "Orçamento de Transferências",
    "Stadium" => "Estádio", "Loading club profile…" => "A carregar o perfil do clube…",
    "Club Notes" => "Notas do Clube", "No notes recorded for this club." => "Sem notas registadas para este clube.",
    "Club Details" => "Detalhes do Clube", "Stadiums" => "Estádios",
    "Sponsorships" => "Patrocínios", "Affiliates" => "Afiliados",
    "Return to the staff table" => "Voltar à tabela da equipa técnica",
    "STAFF" => "EQUIPA TÉCNICA", "Contract end" => "Fim de contrato",
    "Offer Contract" => "Propor Contrato", "Dismiss Staff" => "Dispensar Staff",
    "Responsibilities" => "Responsabilidades",
    "Reading this staff member's fields…" => "A ler os campos deste membro da equipa técnica…",
    "Swap" => "Trocar", "Player comparison" => "Comparação de jogadores",
    "Profile & contract" => "Perfil e contrato", "Age" => "Idade",
    "Current ability" => "Capacidade atual", "Potential ability" => "Capacidade potencial",
    "Position" => "Posição", "Height" => "Altura", "Preferred foot" => "Pé preferido",
    "Read-only comparison from the selected imported snapshot. Missing values stay unavailable; they are not shown as zero." =>
        "Comparação só de leitura a partir do snapshot importado selecionado. Os valores em falta permanecem indisponíveis e não aparecem como zero.",
    "Editing fixed-width values only. Apply writes a new save copy and a journal; names, contracts and transfers remain read-only." =>
        "A editar apenas valores de largura fixa. Aplicar cria uma nova cópia da gravação e um registo; nomes, contratos e transferências permanecem só de leitura.",
    "Hide preview" => "Ocultar pré-visualização", "Apply to a copy" => "Aplicar numa cópia",
    "Discard" => "Descartar", "Reset all" => "Repor tudo",
    "Undo this edit" => "Desfazer esta edição",
    "Undo this bulk edit" => "Desfazer esta edição em massa",
    "Load edited copy in Live Game" => "Carregar cópia editada no Jogo",
    "I understand" => "Compreendo",
    "Borrowed layout confirmed" => "Esquema emprestado confirmado",
    "Apply single" => "Aplicar campo", "+ Add to multi-field" => "+ Adicionar a múltiplos campos",
    "Stage draft" => "Preparar rascunho", "Save Preset" => "Guardar Predefinição",
    "No saved custom presets yet." => "Ainda não há predefinições personalizadas guardadas.",
    "every field the save holds" => "todos os campos guardados na gravação",
    // Manage workspace & remaining placeholders.
    "Search all actions (name, domain, description)…" =>
        "Pesquisar todas as ações (nome, domínio, descrição)…",
    "Filter 63 writable fields…" => "Filtrar 63 campos editáveis…",
    "Value (e.g. 10000, 180, or 1)" => "Valor (ex.: 10000, 180 ou 1)",
    "Preset name (e.g. Match Ready)" => "Nome da predefinição (ex.: Pronto para Jogo)",
    "Automatically poll live game state every 5 seconds" =>
        "Verificar automaticamente o estado do jogo a cada 5 segundos",
    "When On, save queries hide CA/PA and other clubs' private data" =>
        "Quando ligado, as consultas à gravação ocultam CA/PA e dados privados de outros clubes",
    "Live match active" => "Jogo em direto ativo",
    "Start FM with the FmAgent plugin to run live actions, or use Save Tools offline." =>
        "Inicia o FM com o plugin FmAgent para correr ações em direto, ou usa Ferramentas de Gravação offline.",
    "Open Inbox" => "Abrir Caixa de Entrada", "Open Tactics" => "Abrir Táticas",
    "Open Match Day" => "Abrir Dia de Jogo", "Decision" => "Decisão",
    "Reply options:" => "Opções de resposta:",
    "Choose an action on the left to inspect its parameters and run it." =>
        "Escolhe uma ação à esquerda para ver os seus parâmetros e executá-la.",
    "This action takes no parameters." => "Esta ação não precisa de parâmetros.",
    "Read-only" => "Só leitura",
    "Write · Dry-run guarded" => "Escrita · Com pré-visualização",
    "Mutates game · Dry-run guarded" => "Altera o jogo · Com pré-visualização",
    "Run" => "Executar", "Running…" => "A executar…",
    "Preview (Dry Run)" => "Pré-visualizar (Simulação)",
    "Apply Change" => "Aplicar Alteração", "Default" => "Predefinido",
    "Yes (true)" => "Sim (verdadeiro)", "No (false)" => "Não (falso)",
    "Structured" => "Estruturado", "Raw JSON" => "JSON bruto",
    "Invalid JSON syntax" => "Sintaxe JSON inválida",
    "No entries added yet." => "Ainda não há entradas adicionadas.",
    "No items added yet." => "Ainda não há itens adicionados.",
    "+ Add" => "+ Adicionar",
    "Action results appear here as structured cards and tables." =>
        "Os resultados das ações aparecem aqui em cartões e tabelas estruturadas.",
    "Copy JSON" => "Copiar JSON", "Copied JSON" => "JSON copiado",
    "Apply Now" => "Aplicar Agora",
    "Review this preview before applying." => "Revê esta pré-visualização antes de aplicar.",
    "Run a new preview to apply the current form." =>
        "Executa uma nova pré-visualização para aplicar o formulário atual.",
    "Recent" => "Recentes", "Recent Actions" => "Ações Recentes",
    "Read" => "Leitura", "Write" => "Escrita", "Write !" => "Escrita !",
    // Manage boards
    "2D Tactical Pitch" => "Campo Tático 2D",
    "Click a player to edit tactical role" => "Clica num jogador para editar a função tática",
    "Click a player to adjust lineup slot" => "Clica num jogador para ajustar a posição no onze",
    "Click a player to prepare live substitution" => "Clica num jogador para preparar uma substituição",
    "Empty" => "Vazio", "Interest" => "Interesse", "Job Market" => "Mercado de Emprego",
    "Re-read" => "Reler", "Message" => "Mensagem", "From" => "De",
    "Message actions:" => "Ações da mensagem:", "Staff Advice" => "Conselhos da Equipa Técnica",
    "Preview All Advice" => "Pré-visualizar Todos os Conselhos",
    "Effectiveness" => "Eficácia", "Roles" => "Funções",
    "Live Tactics & Role Fit" => "Táticas em Direto e Adequação de Funções",
    "Tactic slots:" => "Espaços táticos:", "Slot" => "Espaço",
    "Overall" => "Geral", "Understanding" => "Compreensão",
    "Player Ability" => "Capacidade dos Jogadores", "Buy-in" => "Adesão",
    "Next Match" => "Próximo Jogo", "Warnings" => "Avisos", "Set Role" => "Definir Função",
    "Team Instructions" => "Instruções de Equipa",
    "In Possession" => "Com Bola", "Out of Possession" => "Sem Bola",
    "Opposition Instructions" => "Instruções sobre o Adversário",
    "Press" => "Pressionar", "Mark" => "Marcar", "Tackle" => "Desarme", "Foot" => "Pé",
    "Routine" => "Rotina", "Priorities" => "Prioridades", "Takers" => "Marcadores",
    "Penalties" => "Penáltis", "Set Pieces" => "Bolas Paradas", "Side" => "Lado",
    "Routine Slots" => "Posições da Rotina", "Duplicate" => "Duplicar",
    "+ New Routine" => "+ Nova Rotina", "Fallback" => "Alternativa",
    "Squad Ranking" => "Hierarquia do Plantel", "Coach Assign" => "Atribuição do Treinador",
    "Up" => "Subir", "Down" => "Descer",
    "Set Piece Takers" => "Marcadores de Bolas Paradas", "Active Type" => "Tipo Ativo",
    "Left Foot" => "Pé Esquerdo", "Right Foot" => "Pé Direito",
    "Penalty Takers" => "Marcadores de Penáltis", "+ Add Taker" => "+ Adicionar Marcador",
    "Data Hub" => "Centro de Dados", "Manager" => "Treinador",
    "Preferred Formation" => "Formação Preferida", "Tactical Style" => "Estilo Tático",
    "Playing Mentality" => "Mentalidade de Jogo", "Pressing Style" => "Estilo de Pressão",
    "Marking Style" => "Estilo de Marcação", "Coaching Style" => "Estilo de Treino",
    "Opp. Instr." => "Instr. Adv.", "Key Players" => "Jogadores-Chave",
    "Team news" => "Notícias da equipa",
    "Refresh Stats" => "Atualizar Estatísticas",
    "Live Match Controls" => "Controlos de Jogo em Direto",
    "Away" => "Fora", "Live" => "Em Direto", "Mentality" => "Mentalidade",
    "Dugout advice" => "Conselho do banco", "Touchline shouts:" => "Gritos da linha lateral:",
    "Team talk options:" => "Opções de palestra à equipa:", "Quick Pick" => "Seleção Rápida",
    "Sub On" => "Entrar", "Pick…" => "Escolher…",
    "Medical" => "Médico", "Live Squad Summary" => "Resumo do Plantel em Direto",
    "Captain" => "Capitão", "Vice-Captain" => "Subcapitão",
    "Planner season:" => "Época do planeamento:", "Current" => "Atual",
    "Next" => "Próxima", "Following" => "Seguinte", "Depth" => "Profundidade",
    "Issue" => "Problema", "Talk" => "Conversar", "Injuries" => "Lesões",
    "Transfer" => "Transferência", "Loan" => "Empréstimo", "Trade" => "Troca",
    "Accept" => "Aceitar", "Reject" => "Rejeitar", "Counteroffer" => "Contraproposta",
    "Ask Advice" => "Pedir Conselho", "Contract Negotiation" => "Negociação de Contrato",
    "Open Contract" => "Contrato em Aberto", "Sign / Propose" => "Assinar / Propor",
    "Cancel Negotiation" => "Cancelar Negociação", "Report" => "Relatório",
    "Offer" => "Proposta", "Scout Reports" => "Relatórios de Observação",
    "Live Shortlist" => "Lista Preferencial em Direto",
    "Respond" => "Responder", "Negotiate" => "Negociar",
    "Transfer Activity" => "Atividade de Transferências", "Wage Budget" => "Orçamento Salarial",
    "Spending" => "Gastos", "Transfer Impact" => "Impacto nas Transferências",
    "Wage Impact" => "Impacto Salarial",
    "No active transfer offers right now." => "Sem propostas de transferência ativas de momento.",
    "Withdraw" => "Retirar", "Offers for" => "Propostas para",
    "Selected Player" => "Jogador Selecionado",
    "Transfer Clauses" => "Cláusulas de Transferência",
    "Available Budget" => "Orçamento Disponível", "Spent" => "Gasto",
    "Selected" => "Selecionado", "Clause" => "Cláusula",
    "Transfer History" => "Histórico de Transferências",
    "Incoming" => "Entradas", "Outgoing" => "Saídas",
    "Focuses" => "Focos", "Assignments" => "Atribuições", "Range" => "Alcance",
    "Create Focus" => "Criar Foco", "Scouting Centre" => "Centro de Observação",
    "Assign Scout" => "Atribuir Observador", "Complete" => "Concluir",
    "Recruitment Focuses" => "Focos de Recrutamento",
    "Scout Assignments" => "Atribuições de Observadores", "Set Range" => "Definir Alcance",
    "Scouting Range" => "Alcance de Observação", "Budget remaining" => "Orçamento restante",
    "Prioritise" => "Priorizar", "Scout Priorities" => "Prioridades de Observação",
    "Club Vision & Board" => "Visão do Clube e Direção", "Board Grade" => "Nota da Direção",
    "Board Mood" => "Satisfação da Direção", "Supporters" => "Adeptos",
    "Available board requests:" => "Pedidos à direção disponíveis:",
    "Standings" => "Classificação", "Competition" => "Competição",
    "Unassigned" => "Por atribuir", "Scouting" => "Observação",
    "Transfers" => "Transferências", "Media" => "Comunicação Social",
    "Advice" => "Conselhos", "Match" => "Jogo", "Contracts" => "Contratos",
    "Board" => "Direção", "Toggle" => "Alternar", "Assign…" => "Atribuir…",
    "Staff Responsibilities" => "Responsabilidades da Equipa Técnica",
    "Set Intensity" => "Definir Intensidade",
    "Training Intensity Bands" => "Níveis de Intensidade de Treino",
    "Individual Training & Mentoring" => "Treino Individual e Mentoria",
    "Mentoring" => "Mentoria",
    // Profile, tables, and panes
    "Attributes" => "Atributos", "Info" => "Informação", "Traits" => "Traços", "History" => "Histórico",
    "All fields" => "Todos os campos", "Full record" => "Registo completo",
    "Every archived field, in the record's order · read-only · — is a field the record holds empty" =>
        "Todos os campos arquivados, pela ordem do registo · só leitura · — indica um campo vazio",
    "The archived record could not be decoded." => "Não foi possível descodificar o registo arquivado.",
    "The archived player record could not be decoded." => "Não foi possível descodificar o registo arquivado do jogador.",
    "No attributes are available in this snapshot." => "Não há atributos disponíveis neste snapshot.",
    "Player attributes" => "Atributos do jogador",
    "Football Manager ratings · 1–20" => "Avaliações do Football Manager · 1–20",
    "Technical" => "Técnicos", "Mental" => "Mentais", "Physical" => "Físicos",
    "Goalkeeping" => "Guarda-Redes",
    "Crossing" => "Cruzamentos", "Dribbling" => "Finta", "Finishing" => "Finalização",
    "First Touch" => "Primeiro Toque", "Heading" => "Cabeceamento", "Long Shots" => "Remates de Longe",
    "Marking" => "Marcação", "Passing" => "Passe", "Tackling" => "Desarme", "Technique" => "Técnica",
    "Aggression" => "Agressividade", "Anticipation" => "Antecipação", "Bravery" => "Bravura",
    "Composure" => "Compostura", "Concentration" => "Concentração", "Decisions" => "Decisões",
    "Determination" => "Determinação", "Flair" => "Imprevisibilidade", "Leadership" => "Liderança",
    "Off The Ball" => "Sem Bola", "Positioning" => "Posicionamento", "Teamwork" => "Trabalho de Equipa",
    "Vision" => "Visão de Jogo", "Work Rate" => "Índice de Trabalho",
    "Acceleration" => "Aceleração", "Agility" => "Agilidade", "Jumping Reach" => "Impulsão",
    "Natural Fitness" => "Aptidão Física", "Pace" => "Velocidade", "Stamina" => "Resistência",
    "Strength" => "Força",
    "Aerial Reach" => "Alcance Aéreo", "Command Of Area" => "Comando de Área",
    "Communication" => "Comunicação", "Eccentricity" => "Excentricidade", "Handling" => "Jogo de Mãos",
    "Kicking" => "Pontapé", "One on Ones" => "Um Para Um", "Punching" => "Soco (Tendência)",
    "Reflexes" => "Reflexos", "Rushing Out" => "Saída da Baliza", "Throwing" => "Lançamento",
    "Corners" => "Cantos", "Free Kick Taking" => "Livres", "Long Throws" => "Lançamentos Longos",
    "Penalty Taking" => "Penáltis",
    "Consistency" => "Consistência", "Dirtiness" => "Jogo Sujo",
    "Important Matches" => "Jogos Importantes", "Injury Proneness" => "Propensão a Lesões",
    "Versatility" => "Versatilidade",
    "Adaptability" => "Adaptabilidade", "Ambition" => "Ambição", "Controversy" => "Controvérsia",
    "Loyalty" => "Lealdade", "Pressure" => "Pressão", "Professionalism" => "Profissionalismo",
    "Sportsmanship" => "Desportivismo", "Temperament" => "Temperamento",
    "ratings" => "atributos",
    "Load progression" => "Carregar progressão", "Career progression" => "Progressão na carreira",
    "Loading progression across career snapshots…" => "A carregar a progressão entre snapshots da carreira…",
    "No career snapshots found for this player." => "Não foram encontrados snapshots da carreira para este jogador.",
    "Compare CA, PA, value, and wage across imported snapshots of this career." =>
        "Compara CA, PA, valor e salário entre snapshots importados desta carreira.",
    "Date" => "Data",
    "Import more saves from this career to track progression over time." =>
        "Importa mais gravações desta carreira para acompanhar a progressão ao longo do tempo.",
    "Reading the season history…" => "A ler o histórico de épocas…",
    "This snapshot was imported without the player-season-history table, so there is no season history to show. Import the save again with that table to read it." =>
        "Este snapshot foi importado sem a tabela player-season-history, pelo que não há histórico de épocas para mostrar. Importa novamente a gravação com essa tabela para a ler.",
    "The snapshot holds no past seasons for this player." =>
        "O snapshot não contém épocas anteriores para este jogador.",
    "Apps" => "Jgs", "Gls" => "Gol", "Rating" => "Nota",
    "League" => "Liga", "Cup" => "Taça", "International" => "Internacional", "Friendly" => "Amigável",
    "Other" => "Outro",
    "Season history" => "Histórico de épocas",
    "Past seasons from the snapshot's player-season-history table" =>
        "Épocas anteriores da tabela player-season-history do snapshot",
    "Preferred moves the player has learned" => "Movimentos preferidos aprendidos pelo jogador",
    "Player traits" => "Traços do jogador",
    "This player has learned no traits." => "Este jogador ainda não aprendeu nenhum traço.",
    "Player information" => "Informação do jogador",
    "Identity, playing profile, fitness, reputation and hidden ratings" =>
        "Identidade, perfil de jogo, forma física, reputação e atributos ocultos",
    "Natural 18+ · Accomp. 15–17" => "Natural 18+ · Eficaz 15–17",
    "Condition & match sharpness" => "Condição e ritmo de jogo",
    "Full name" => "Nome completo", "Date of birth" => "Data de nascimento",
    "Nation ID" => "ID da nação", "Second nationalities" => "Segundas nacionalidades",
    "Second nation IDs" => "IDs de segundas nações", "Home-grown nations" => "Países de formação",
    "Home-grown nation IDs" => "IDs de países de formação",
    "Natural positions" => "Posições naturais", "Accomplished positions" => "Posições eficazes",
    "Left foot" => "Pé esquerdo", "Right foot" => "Pé direito",
    "Very Strong" => "Muito Forte", "Strong" => "Forte", "Fairly Strong" => "Razoavelmente Forte",
    "Reasonable" => "Razoável", "Weak" => "Fraco", "Very Weak" => "Muito Fraco",
    "Personal details" => "Dados pessoais",
 "World" => "Mundial", "Domestic" => "Nacional",
    "Joined" => "No clube desde", "Registered team" => "Equipa registada",
    "Home-grown clubs" => "Clubes de formação", "Club & valuation" => "Clube e avaliação",
    "Amounts use your display currency; the save keeps its raw values." =>
        "Os valores usam a tua moeda de visualização; a gravação mantém os valores brutos.",
    "HIDDEN RATINGS · NOT NORMALLY SHOWN IN THE GAME" =>
        "ATRIBUTOS OCULTOS · NORMALMENTE NÃO VISÍVEIS NO JOGO",
    "Hidden attributes" => "Atributos ocultos", "Personality ratings" => "Atributos de personalidade",
    "Valuation, terms, loans, clauses and registration history" =>
        "Avaliação, termos, empréstimos, cláusulas e histórico de registos",
    "Valuation" => "Avaliação",
    "There is no contract information in this snapshot." => "Não há informação de contrato neste snapshot.",
    "No active contract is recorded for this player." => "Não há nenhum contrato ativo registado para este jogador.",
    "Contracted club" => "Clube contratante", "Contract type" => "Tipo de contrato",
    "Squad status" => "Estatuto no plantel", "Start date" => "Data de início", "End date" => "Data de fim",
    "Current deal" => "Contrato atual",
    "Wage uses your display currency and period; the save keeps its raw values." =>
        "O salário usa a tua moeda e período de visualização; a gravação mantém os valores brutos.",
    "Status" => "Estado", "On loan" => "Emprestado", "Parent club" => "Clube de origem",
    "Loan starts" => "Início do empréstimo", "Loan ends" => "Fim do empréstimo",
    "Loan agreement" => "Acordo de empréstimo", "Clauses" => "Cláusulas",
    "Registration history" => "Histórico de registos", "Until" => "Até",
    "Registration" => "Registo", "Est. value" => "Valor est.", "Not available" => "Não disponível",
    "Yes" => "Sim", "No" => "Não", "Decoder internals" => "Detalhes internos do descodificador",
    "Minimum Fee Release Clause" => "Cláusula de Rescisão Mínima",
    "Foreign Club Release Clause" => "Cláusula de Rescisão (Clubes Estrangeiros)",
    "Domestic Club Release Clause" => "Cláusula de Rescisão (Clubes Nacionais)",
    "Higher Division Release Clause" => "Cláusula de Rescisão (Divisão Superior)",
    "Relegation Release Clause" => "Cláusula de Rescisão por Despromoção",
    "Non-Promotion Release Clause" => "Cláusula de Rescisão por Não Subida",
    "Relegation Wage Drop" => "Redução Salarial por Despromoção",
    "Optional Club Extension" => "Extensão Opcional pelo Clube",
    "Appearance Fee" => "Prémio de Jogo", "Clean Sheet Bonus" => "Prémio de Baliza Inviolada",
    "International Cap Bonus" => "Prémio por Internacionalização",
    "Unused Substitute Fee" => "Prémio de Suplente Não Utilizado",
    "Goals & Assists Landmark Bonus" => "Prémio por Meta de Golos e Assistências",
    "Contract Clause" => "Cláusula Contratual",
    "Star Player" => "Estrela da Equipa", "Important Player" => "Jogador Importante",
    "Regular Starter" => "Titular Regular", "Squad Player" => "Jogador de Plantel",
    "Impact Sub" => "Suplente de Impacto", "Fringe Player" => "Jogador Secundário",
    "Emergency Backup" => "Opção de Emergência", "Breakthrough Prospect" => "Promessa em Ascensão",
    "Future Prospect" => "Promessa Futura", "Youngster" => "Jovem",
    "Full Time" => "Tempo Inteiro", "Part Time" => "Tempo Parcial", "Youth" => "Jovens",
    "Amateur" => "Amador", "Non Contract" => "Sem Contrato",
    "Star this player in the career's shortlist; the save is not changed" =>
        "Marcar este jogador na lista preferencial da carreira; a gravação não é alterada",
    "Remove this player from the career's shortlist" =>
        "Remover este jogador da lista preferencial da carreira",
    "Stage fixed-width changes and write them to a verified copy" =>
        "Preparar alterações de largura fixa e gravá-las numa cópia verificada",
    "Applied to a new save copy. The editor keeps the journal for undo." =>
        "Aplicado numa nova cópia da gravação. O editor mantém o registo para desfazer.",
    "The edit was undone into a new save copy." => "A edição foi desfeita numa nova cópia da gravação.",
    // Tables and columns
    "Name" => "Nome", "Short Name" => "Nome Curto", "Nation" => "Nação", "Job" => "Cargo",
    "Column" => "Coluna", "no club" => "sem clube",
    "The snapshot holds no player rows." => "O snapshot não contém registos de jogadores.",
    "No players match these filters." => "Nenhum jogador corresponde a estes filtros.",
    "Goalkeeper" => "Guarda-Redes", "Sweeper" => "Líbero", "Central Defender" => "Defesa Central",
    "Left Back" => "Lateral Esquerdo", "Right Back" => "Lateral Direito",
    "Left Wing-Back" => "Ala Esquerdo", "Right Wing-Back" => "Ala Direito",
    "Defensive Midfielder" => "Médio Defensivo", "Central Midfielder" => "Médio Centro",
    "Left Midfielder" => "Médio Esquerdo", "Right Midfielder" => "Médio Direito",
    "Attacking Midfielder" => "Médio Ofensivo", "Left Winger" => "Extremo Esquerdo",
    "Right Winger" => "Extremo Direito", "Striker" => "Ponta de Lança",
    "Nation names use the selected snapshot's nation table. Unmapped nations keep their save-local id." =>
        "Os nomes das nações usam a tabela de nações do snapshot selecionado. Nações sem nome mantêm o ID local da gravação.",
    "The save stores no nation names. This is the nation's position in the save's own nations table, the same number every table in this save uses for it. Names appear when a nation name map is available." =>
        "A gravação não guarda nomes de nações. Este é o índice da nação na tabela da gravação, o mesmo número usado em todas as tabelas. Os nomes aparecem quando existe um mapa de nações.",
 "Assistant Manager" => "Treinador Adjunto",
    "Head Physio" => "Fisioterapeuta Chefe", "Physio" => "Fisioterapeuta",
    "Scout" => "Olheiro", "Chief Scout" => "Olheiro Chefe",
    "Director Of Football" => "Diretor Desportivo",
    "Head Of Youth Development" => "Diretor de Formação",
    "Coach" => "Preparador", "Goalkeeping Coach" => "Treinador de Guarda-Redes",
    "Fitness Coach" => "Preparador Físico", "Set Piece Coach" => "Treinador de Bolas Paradas",
    "Sports Scientist" => "Cientista Desportivo", "Performance Analyst" => "Analista de Desempenho",
    "Recruitment Analyst" => "Analista de Recrutamento", "Loan Manager" => "Gestor de Empréstimos",
    "Technical Director" => "Diretor Técnico", "Chairman" => "Presidente",
    "Owner" => "Proprietário", "Director" => "Diretor", "Managing Director" => "Diretor-Geral",
    "Club Doctor" => "Médico do Clube",
    // Panes: Club, Staff, Compare, Home, Fixtures, Squad, Tables, Manage forms
    "This club is no longer in the imported snapshot." => "Este clube já não está no snapshot importado.",
    "The archived club profile is unreadable." => "O perfil arquivado do clube é ilegível.",
    "Unnamed" => "Sem nome", "Not imported in this snapshot" => "Não importado neste snapshot",
    "Not imported in this snapshot." => "Não importado neste snapshot.",
    "None recorded" => "Sem registos", "None recorded." => "Sem registos.", "Records" => "Registos",
    "Facilities" => "Instalações", "Men's" => "Masculino", "Women's" => "Feminino",
    "Unspecified" => "Não especificado",
    "State Of The Art" => "De Última Geração", "Exceptional" => "Excecional",
    "Superb" => "Soberbas", "Excellent" => "Excelentes", "Great" => "Ótimas",
    "Good" => "Boas", "Above Average" => "Acima da Média", "Average" => "Médias",
    "Adequate" => "Adequadas", "Fairly Basic" => "Razoavelmente Básicas",
    "Below Average" => "Abaixo da Média", "Basic" => "Básicas", "Limited" => "Limitadas",
    "Poor" => "Fracas", "Basic / Poor" => "Básicas / Fracas", "Minimal" => "Mínimas",
    "This staff member is no longer in the imported snapshot." =>
        "Este membro da equipa técnica já não está no snapshot importado.",
    "Unreadable row" => "Registo ilegível", "Archived row" => "Registo arquivado",
    "The archived row is not a JSON object." => "O registo arquivado não é um objeto JSON.",
    "Person" => "Pessoa", "Club and job" => "Clube e cargo", "Ability" => "Capacidade",
    "Personality" => "Personalidade", "Coaching" => "Treino", "Tactical" => "Tática",
    "Birth Date" => "Data de Nascimento", "Contract Start" => "Início de Contrato",
    "Contract End" => "Fim de Contrato", "Has Contract" => "Tem Contrato",
    "Full Name" => "Nome Completo", "First Name" => "Nome Próprio", "Last Name" => "Apelido",
    "Common Name" => "Nome Comum", "Club Name" => "Nome do Clube", "Gender" => "Género",
    "Total Capacity" => "Capacidade Total", "Seated Capacity" => "Lugares Sentados",
    "Expansion Capacity" => "Capacidade de Expansão", "Built Date" => "Data de Construção",
    "Rebuilt Date" => "Data de Reconstrução", "Pitch length" => "Comprimento do relvado",
    "Pitch width" => "Largura do relvado", "Corporate Facilities" => "Instalações Corporativas",
    "Training Facilities" => "Instalações de Treino", "Youth Facilities" => "Instalações de Formação",
    "Annual Value" => "Valor Anual", "Total Value" => "Valor Total", "Start" => "Início", "End" => "Fim",
    "Kind" => "Tipo", "Month" => "Mês", "Net" => "Líquido",
    "not imported" => "não importada",
    "rows imported before hashes existed; re-import that save to compare" =>
        "linhas importadas antes de existirem hashes; importa novamente esta gravação para comparar",
    "no row key; compared by row content" => "sem chave de linha; comparada pelo conteúdo",
    "added" => "adicionada", "removed" => "removida", "changed" => "alterada",
    "Live Match Active" => "Jogo em Direto Ativo",
    "A match is currently running in Football Manager. Use Match Day or Tactics to respond." =>
        "Há um jogo a decorrer no Football Manager. Usa Dia de Jogo ou Táticas para responder.",
    "Refresh Live Status" => "Atualizar Estado em Direto",
    "Manager Home Dashboard" => "Painel Principal do Treinador",
    "Welcome to Scoutr" => "Bem-vindo ao Scoutr",
    "Load your club's next match, squad health and finances from this save, or jump straight into Manage for live game control." =>
        "Carrega o próximo jogo, estado do plantel e finanças do teu clube a partir desta gravação, ou avança diretamente para Gerir.",
    "Select a save in the sidebar to view your club dashboard, or open Manage to connect to a running Football Manager session." =>
        "Seleciona uma gravação na barra lateral para ver o painel do clube, ou abre Gerir para te ligares a uma sessão ativa do Football Manager.",
 "Neutral" => "Neutro", "Rat" => "Nota", "Sub" => "Supl.",
    "Team" => "Equipa", "First team" => "Equipa principal", "not for sale" => "não está à venda",
    "This save does not name the club its human manager runs, so there is no squad to show. The managed-clubs table in the Tables tab is where that row would be." =>
        "Esta gravação não indica o clube gerido pelo treinador humano, pelo que não há plantel para mostrar. A tabela managed-clubs no separador Tabelas é onde esse registo estaria.",
    "Starting the edit…" => "A iniciar a edição…",
    "Restoring the fields through the journal…" => "A restaurar os campos através do registo…",
    "Core" => "Base", "No writable fields match this filter." => "Nenhum campo editável corresponde a este filtro.",
    "Set =" => "Definir =", "At least >=" => "Pelo menos >=", "Add +/-" => "Somar +/-",
    "Multi-field draft:" => "Rascunho de vários campos:",
    "Transfer Status" => "Estado de Transferência", "Move Squad" => "Mover de Plantel",
    "until" => "até",
    "This build has no registered layout. Confirm you have a backup before writing." =>
        "Esta versão não tem esquema registado. Confirma que tens uma cópia de segurança antes de gravar.",
    "List of integers" => "Lista de inteiros", "List of items" => "Lista de itens",
    "Number" => "Número", "UID:Field" => "UID:Campo", "Group" => "Grupo", "Term" => "Termo",
    "Amount / option:N" => "Valor / option:N", "Fee Type" => "Tipo de Verba",
    "Loan Term" => "Termo de Empréstimo", "Bonus" => "Prémio", "Promise" => "Promessa",
    "Loan Option" => "Opção de Empréstimo", "remove (optional)" => "remove (opcional)",
    "Type" => "Tipo", "Field" => "Campo", "Option" => "Opção",
    "Writing a verified copy and its journal…" => "A gravar uma cópia verificada e o seu registo…",
    "Reversing the edit through its journal…" => "A reverter a edição através do registo…",
    "This build has no registered layout. The save would be written with a borrowed layout; confirm you have a backup before applying." =>
        "Esta versão não tem esquema registado. A gravação será escrita com um esquema emprestado; confirma que tens uma cópia de segurança antes de aplicar.",
    "Left" => "Esquerdo", "Right" => "Direito", "Either" => "Ambos",
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn language_metadata_and_serde_round_trip() {
        assert_eq!(Language::default(), Language::English);
        assert_eq!(Language::ALL, [Language::English, Language::Portuguese]);
        assert_eq!(Language::English.label(), "English");
        assert_eq!(Language::English.code(), "en");
        assert_eq!(Language::Portuguese.label(), "Português");
        assert_eq!(Language::Portuguese.code(), "pt");

        for lang in Language::ALL {
            let encoded = serde_json::to_string(&lang).expect("serialize language");
            let decoded: Language = serde_json::from_str(&encoded).expect("deserialize language");
            assert_eq!(decoded, lang);
        }
        assert_eq!(
            serde_json::to_string(&Language::Portuguese).unwrap(),
            "\"portuguese\""
        );
    }

    #[test]
    fn every_registered_key_has_non_empty_english_and_portuguese_translations() {
        let mut seen = HashSet::new();
        for &key in ALL_KEYS {
            assert!(seen.insert(key), "duplicate i18n key {key:?}");
            let en = tr(Language::English, key);
            let pt = tr(Language::Portuguese, key);
            assert!(!en.trim().is_empty(), "empty English string for {key:?}");
            assert!(!pt.trim().is_empty(), "empty Portuguese string for {key:?}");
            assert_ne!(
                en, pt,
                "Portuguese translation for {key:?} fell through untranslated"
            );
        }
    }

    #[test]
    fn unknown_key_falls_back_to_itself() {
        assert_eq!(tr(Language::English, "Custom key"), "Custom key");
        assert_eq!(tr(Language::Portuguese, "Custom key"), "Custom key");
    }
}
