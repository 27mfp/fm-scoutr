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

/// Every key registered in [`tr`], used by tests to guarantee complete coverage.
#[cfg(test)]
pub const ALL_KEYS: &[&str] = &[
    // Top-level UI tabs
    "Home",
    "Players",
    "Clubs",
    "Staff",
    "Compare",
    "Saves",
    "Tables",
    "Squad",
    "Fixtures",
    "Manage",
    // Manage domain sub-tabs (Squad & Staff are listed above)
    "Career",
    "Inbox",
    "Tactics",
    "Match Day",
    "Recruitment",
    "Club & Board",
    "Training",
    "Save Tools",
    "Diagnostics",
    "All Actions",
    // Top live bar controls
    "Check State",
    "Checking…",
    "Launch",
    "Load Career",
    "Load Selected",
    "Save",
    "Continue",
    "Advance",
    "Auto-poll",
    "Auto-poll · On",
    "Auto-poll · Off",
    "Cancel",
    "Fog of War",
    "Fog of War · On",
    "Fog of War · Off",
    "Check Bridge Setup",
    // Settings headings
    "Settings",
    "Dates & time",
    "Appearance & updates",
    "Money & wages",
    "Live game bridge",
    "Player photos & club logos",
    "Local data",
    "Language",
    // Command Palette labels
    "Command Palette",
    "Search commands…",
    "Search commands...",
    "Jump to tab",
    "Actions",
    "Quick actions",
    "No matching commands",
    "Close",
    // Common buttons (Compare & Settings are listed above)
    "Import save",
    "Refresh data",
    "Update data",
    "Back",
    "Apply",
    "Preview",
    "Clear",
    "Manage Game",
    "Shortlist",
    "Edit",
    "Stop editing",
    "Undo",
    "Undoing…",
    "Reset",
    "Save & Test",
    "Use default",
    "Notes",
    "Custom Presets",
    // Wave 3 labels: save badges, column pickers, club & player profile sections
    "Last played",
    "Latest",
    "Show fewer",
    "Columns",
    "Nationality",
    "Wage",
    "Value",
    "Est. Value",
    "Contract",
    "Best Role",
    "Overview",
    "Finances",
    "Facilities & Stadium",
    "Affiliates & Sponsors",
    "Not listed",
    "Reputation",
    "Condition",
    "Match sharpness",
    "Position familiarity",
];

/// Translate a UI label into `lang`. Unmapped keys return `key` unchanged.
pub fn tr(lang: Language, key: &'static str) -> &'static str {
    match lang {
        Language::English => key,
        Language::Portuguese => match key {
            // Top-level UI tabs
            "Home" => "Início",
            "Players" => "Jogadores",
            "Clubs" => "Clubes",
            "Staff" => "Equipa Técnica",
            "Compare" => "Comparar",
            "Saves" => "Gravações",
            "Tables" => "Tabelas",
            "Squad" => "Plantel",
            "Fixtures" => "Calendário",
            "Manage" => "Gerir",
            // Manage domain sub-tabs
            "Career" => "Carreira",
            "Inbox" => "Caixa de Entrada",
            "Tactics" => "Táticas",
            "Match Day" => "Dia de Jogo",
            "Recruitment" => "Recrutamento",
            "Club & Board" => "Clube e Direção",
            "Training" => "Treino",
            "Save Tools" => "Ferramentas de Gravação",
            "Diagnostics" => "Diagnóstico",
            "All Actions" => "Todas as Ações",
            // Top live bar controls
            "Check State" => "Verificar Estado",
            "Checking…" => "A verificar…",
            "Launch" => "Iniciar",
            "Load Career" => "Carregar Carreira",
            "Load Selected" => "Carregar Selecionado",
            "Save" => "Guardar",
            "Continue" => "Continuar",
            "Advance" => "Avançar",
            "Auto-poll" => "Atualização automática",
            "Auto-poll · On" => "Atualização automática · Ativa",
            "Auto-poll · Off" => "Atualização automática · Inativa",
            "Cancel" => "Cancelar",
            "Fog of War" => "Nevoeiro de Guerra",
            "Fog of War · On" => "Nevoeiro de Guerra · Ativo",
            "Fog of War · Off" => "Nevoeiro de Guerra · Inativo",
            "Check Bridge Setup" => "Verificar Ligação",
            // Settings headings
            "Settings" => "Definições",
            "Dates & time" => "Datas e hora",
            "Appearance & updates" => "Aspeto e atualizações",
            "Money & wages" => "Dinheiro e salários",
            "Live game bridge" => "Ligação ao jogo",
            "Player photos & club logos" => "Fotos de jogadores e emblemas",
            "Local data" => "Dados locais",
            "Language" => "Idioma",
            // Command Palette labels
            "Command Palette" => "Paleta de Comandos",
            "Search commands…" => "Pesquisar comandos…",
            "Search commands..." => "Pesquisar comandos...",
            "Jump to tab" => "Ir para separador",
            "Actions" => "Ações",
            "Quick actions" => "Ações rápidas",
            "No matching commands" => "Nenhum comando encontrado",
            "Close" => "Fechar",
            // Common buttons
            "Import save" => "Importar gravação",
            "Refresh data" => "Atualizar dados",
            "Update data" => "Atualizar dados",
            "Back" => "Voltar",
            "Apply" => "Aplicar",
            "Preview" => "Pré-visualizar",
            "Clear" => "Limpar",
            "Manage Game" => "Gerir Jogo",
            "Shortlist" => "Lista Preferencial",
            "Edit" => "Editar",
            "Stop editing" => "Parar edição",
            "Undo" => "Desfazer",
            "Undoing…" => "A desfazer…",
            "Reset" => "Repor",
            "Save & Test" => "Guardar e testar",
            "Use default" => "Usar predefinição",
            "Notes" => "Notas",
            "Custom Presets" => "Predefinições personalizadas",
            // Wave 3 labels: save badges, column pickers, club & player profile sections
            "Last played" => "Última jogada",
            "Latest" => "Último",
            "Show fewer" => "Mostrar menos",
            "Columns" => "Colunas",
            "Nationality" => "Nacionalidade",
            "Wage" => "Salário",
            "Value" => "Valor",
            "Est. Value" => "Valor Est.",
            "Contract" => "Contrato",
            "Best Role" => "Melhor Função",
            "Overview" => "Resumo",
            "Finances" => "Finanças",
            "Facilities & Stadium" => "Instalações e Estádio",
            "Affiliates & Sponsors" => "Afiliados e Patrocínios",
            "Not listed" => "Sem valor",
            "Reputation" => "Reputação",
            "Condition" => "Condição",
            "Match sharpness" => "Ritmo de jogo",
            "Position familiarity" => "Familiaridade posicional",
            other => other,
        },
    }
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
