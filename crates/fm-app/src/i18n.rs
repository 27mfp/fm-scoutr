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
