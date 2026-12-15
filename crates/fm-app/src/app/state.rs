//! The window's small state types: the view it shows, load and import progress, the open
//! player profile and the filter inputs.

use super::*;

/// The table the window is showing. The two catalog views read the store's browsable rows; the
/// players view keeps its own decoded rows because it filters on more than a name, and the saves
/// view lists copies of the save rather than rows of any kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Players,
    Catalog(CatalogView),
    Compare,
    Saves,
    Tables,
    Squad,
    Manage,
    Home,
    Fixtures,
    NewGens,
}

impl View {
    /// The switcher's label, and the heading above the table.
    pub(super) fn label(self) -> &'static str {
        match self {
            View::Players => "Players",
            View::Catalog(CatalogView::Clubs) => "Clubs",
            View::Catalog(CatalogView::Staff) => "Staff",
            View::Compare => "Compare",
            View::Saves => "Saves",
            View::Tables => "Tables",
            View::Squad => "Squad",
            View::Manage => "Manage",
            View::Home => "Home",
            View::Fixtures => "Fixtures",
            View::NewGens => "NewGens",
        }
    }

    /// What the table's rows are called, one per row: for counts and empty messages.
    pub(super) fn noun(self) -> &'static str {
        match self {
            View::Players => "players",
            View::Catalog(CatalogView::Clubs) => "clubs",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "tables",
            View::Saves => "backups",
            View::Tables => "rows",
            View::Squad => "squad players",
            View::Manage => "actions",
            View::Home => "cards",
            View::Fixtures => "fixtures",
            View::NewGens => "portraits",
        }
    }

    /// The same word for a single row, which the table's empty message needs.
    pub(super) fn row_noun(self) -> &'static str {
        match self {
            View::Players => "player",
            View::Catalog(CatalogView::Clubs) => "club",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "table",
            View::Saves => "backup",
            View::Tables => "row",
            View::Squad => "player",
            View::Manage => "action",
            View::Home => "card",
            View::Fixtures => "fixture",
            View::NewGens => "portrait",
        }
    }

    /// The export's file-name suffix.
    pub(super) fn slug(self) -> &'static str {
        match self {
            View::Players => "players",
            View::Catalog(CatalogView::Clubs) => "clubs",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "compare",
            View::Saves => "saves",
            View::Tables => "tables",
            View::Squad => "squad",
            View::Manage => "manage",
            View::Home => "home",
            View::Fixtures => "fixtures",
            View::NewGens => "newgens",
        }
    }

    /// Shortcut hint for tooltips.
    pub(super) fn shortcut_hint(self) -> &'static str {
        match self {
            View::Players => "Alt+1",
            View::Catalog(CatalogView::Clubs) => "Alt+2",
            View::Catalog(CatalogView::Staff) => "Alt+3",
            View::Compare => "Alt+4",
            View::Saves => "Alt+5",
            View::Tables => "Alt+6",
            View::Squad => "Alt+7",
            View::Manage => "Alt+8",
            View::Home => "Alt+9",
            View::Fixtures => "Alt+0",
            View::NewGens => "Alt+N",
        }
    }

    /// The views a reader can pick, in the order the switcher lists them.
    pub(super) const ALL: [View; 11] = [
        View::Players,
        View::Catalog(CatalogView::Clubs),
        View::Catalog(CatalogView::Staff),
        View::Compare,
        View::Saves,
        View::Tables,
        View::Squad,
        View::Manage,
        View::Home,
        View::Fixtures,
        View::NewGens,
    ];
}

pub(super) struct ImportState {
    pub(super) save: PathBuf,
    pub(super) completed: usize,
    pub(super) total: usize,
    pub(super) table: String,
    pub(super) rows: usize,
    pub(super) lines: Vec<String>,
    pub(super) error: Option<String>,
}

#[derive(Clone)]
pub(crate) enum LoadState {
    Empty,
    Loading,
    Ready,
    Failed(String),
}

/// The debounced name query: one in flight per table, keyed by the snapshot it searches.
pub(super) struct NameSearch {
    pub(super) request: u64,
    pub(super) save_id: i64,
    pub(super) kind: &'static str,
    pub(super) text: String,
    pub(super) matches: Option<HashSet<i64>>,
    pub(super) _debounce: gpui::Task<()>,
}

/// A player profile belongs to an imported snapshot, not the current live save file.
/// The lightweight table row is available instantly; the full archived JSON arrives later.
#[derive(Clone)]
pub(super) struct OpenPlayerProfile {
    pub(super) save_id: i64,
    pub(super) ordinal: i64,
    pub(super) row: PlayerRow,
    pub(super) detail: PlayerProfileLoad,
}

/// The open player's season history, read from the catalog on a worker when its tab is shown.
pub(super) struct PlayerHistory {
    pub(super) save_id: i64,
    pub(super) uid: i64,
    pub(super) load: HistoryLoad,
}

pub(super) enum HistoryLoad {
    Loading,
    /// The snapshot was imported without the `player-season-history` table.
    NotImported,
    Ready(Vec<super::player_profile_data::SeasonLine>),
    Failed(String),
}

/// Multi-snapshot career progression for the currently open player.
pub(super) struct PlayerProgression {
    pub(super) career: String,
    pub(super) uid: i64,
    pub(super) load: ProgressionLoad,
}

pub(super) enum ProgressionLoad {
    Loading,
    Ready(Vec<fm_store::PlayerProgressionPoint>),
    Failed(String),
}

#[derive(Clone)]
pub(super) enum PlayerProfileLoad {
    Loading,
    Ready(Rc<str>),
    Failed(String),
}

/// The filter inputs, created once with the window so their focus and edit history survive
/// redraws.
pub(super) struct Inputs {
    /// The Players tab's name search. Clubs and Staff each keep their own, below, so a query
    /// typed in one tab never filters another.
    pub(super) search: Entity<InputState>,
    pub(super) clubs_search: Entity<InputState>,
    pub(super) staff_search: Entity<InputState>,
    pub(super) club: Entity<InputState>,
    pub(super) position: Entity<InputState>,
    pub(super) ca_min: Entity<InputState>,
    pub(super) ca_max: Entity<InputState>,
    pub(super) pa_min: Entity<InputState>,
    pub(super) pa_max: Entity<InputState>,
    pub(super) age_min: Entity<InputState>,
    pub(super) age_max: Entity<InputState>,
    pub(super) wage_max: Entity<InputState>,
    pub(super) contract_before: Entity<InputState>,
    pub(super) value_max: Entity<InputState>,
    pub(super) familiarity_min: Entity<InputState>,
}

impl Inputs {
    pub(super) fn new(
        lang: crate::i18n::Language,
        window: &mut Window,
        cx: &mut Context<FmScoutr>,
    ) -> Self {
        let tr = |k: &'static str| crate::i18n::tr(lang, k);
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search by name"))),
            clubs_search: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search clubs"))),
            staff_search: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search staff"))),
            club: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Club"))),
            position: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Position: ST, DC"))),
            ca_min: cx.new(|cx| InputState::new(window, cx).placeholder(tr("min"))),
            ca_max: cx.new(|cx| InputState::new(window, cx).placeholder(tr("max"))),
            pa_min: cx.new(|cx| InputState::new(window, cx).placeholder(tr("min"))),
            pa_max: cx.new(|cx| InputState::new(window, cx).placeholder(tr("max"))),
            age_min: cx.new(|cx| InputState::new(window, cx).placeholder(tr("min"))),
            age_max: cx.new(|cx| InputState::new(window, cx).placeholder(tr("max"))),
            wage_max: cx.new(|cx| InputState::new(window, cx).placeholder(tr("raw max"))),
            contract_before: cx.new(|cx| InputState::new(window, cx).placeholder(tr("YYYY-MM-DD"))),
            value_max: cx.new(|cx| InputState::new(window, cx).placeholder(tr("raw max"))),
            familiarity_min: cx.new(|cx| InputState::new(window, cx).placeholder("1–20")),
        }
    }

    pub(super) fn apply_language(
        &self,
        lang: crate::i18n::Language,
        window: &mut Window,
        cx: &mut Context<FmScoutr>,
    ) {
        let pairs: [(&Entity<InputState>, &'static str); 14] = [
            (&self.search, "Search by name"),
            (&self.clubs_search, "Search clubs"),
            (&self.staff_search, "Search staff"),
            (&self.club, "Club"),
            (&self.position, "Position: ST, DC"),
            (&self.ca_min, "min"),
            (&self.ca_max, "max"),
            (&self.pa_min, "min"),
            (&self.pa_max, "max"),
            (&self.age_min, "min"),
            (&self.age_max, "max"),
            (&self.wage_max, "raw max"),
            (&self.contract_before, "YYYY-MM-DD"),
            (&self.value_max, "raw max"),
        ];
        for (input, key) in pairs {
            let ph = crate::i18n::tr(lang, key);
            input.update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        }
    }

    pub(super) fn states(&self) -> [&Entity<InputState>; 13] {
        [
            &self.search,
            &self.club,
            &self.position,
            &self.ca_min,
            &self.ca_max,
            &self.pa_min,
            &self.pa_max,
            &self.age_min,
            &self.age_max,
            &self.wage_max,
            &self.contract_before,
            &self.value_max,
            &self.familiarity_min,
        ]
    }

    /// The name search a catalog tab reads and shows: one per tab.
    pub(super) fn catalog_search(&self, view: CatalogView) -> &Entity<InputState> {
        match view {
            CatalogView::Clubs => &self.clubs_search,
            CatalogView::Staff => &self.staff_search,
        }
    }

    /// Every search box, for the change subscription: the Players filters and both catalog
    /// searches.
    pub(super) fn all(&self) -> impl Iterator<Item = &Entity<InputState>> {
        self.states()
            .into_iter()
            .chain([&self.clubs_search, &self.staff_search])
    }

    pub(super) fn texts(&self, cx: &App) -> [String; 13] {
        self.states()
            .map(|state| state.read(cx).value().to_string())
    }
}
