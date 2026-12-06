//! Reading the selected snapshot: the players and catalog rows, their filters and name
//! search, the profile drawer and the CSV export.

use super::*;

pub(super) const NAME_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);

/// The upper bound on uids an FTS5 name search may return; a snapshot holds well under this.
pub(super) const MAX_SEARCH_MATCHES: u32 = 200_000;

impl FmScoutr {
    /// Follow the selection into the catalog: load the snapshot the selected save was imported
    /// as, or say there is none.
    pub(super) fn load_selected_snapshot(&mut self) {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.clear_players();
            self.clear_catalog();
            return;
        };
        if self.loaded_for == Some(save_id) {
            return;
        }
        self.clear_players();
        self.loaded_for = Some(save_id);
        self.players_state = LoadState::Loading;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event = match fm_store::Catalog::open_read_only(&path).and_then(|catalog| {
                let rows = catalog.players(save_id)?;
                let nations = crate::nations::for_snapshot(&catalog, save_id).unwrap_or_default();
                Ok((rows, nations))
            }) {
                Ok((rows, nations)) => Worker::Players {
                    save_id,
                    rows,
                    nations,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::PlayersFailed {
                    save_id,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
    }

    pub(super) fn clear_players(&mut self) {
        self.players = Rc::new(Vec::new());
        self.nations_map = Rc::new(HashMap::new());
        self.person_uids.clear();
        self.visible = Rc::new(Vec::new());
        self.table = None;
        self.player_table_subscription = None;
        self.player_profile = None;
        self.player_history = None;
        self.compare_candidate = None;
        self.player_comparison = None;
        self.compare_error = None;
        self.player_edit = None;
        self.edit_error = None;
        self.my_club_filter = false;
        self.shortlist_filter = false;
        self.players_state = LoadState::Empty;
        self.loaded_for = None;
        self.export = None;
    }

    /// Drop the browsable rows, so a view can never show another save's clubs or staff.
    pub(super) fn clear_catalog(&mut self) {
        self.clubs_catalog.clear();
        self.staff_catalog.clear();
    }

    /// Read both Clubs and Staff for the selected snapshot off the UI thread on one SQLite
    /// connection, prioritizing whichever catalog tab is currently visible and skipping any slot
    /// already loaded for this snapshot.
    pub(super) fn load_catalog_rows(&mut self) {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.clear_catalog();
            return;
        };
        let order = match self.view {
            View::Catalog(CatalogView::Staff) => [CatalogView::Staff, CatalogView::Clubs],
            _ => [CatalogView::Clubs, CatalogView::Staff],
        };
        let mut pending = Vec::new();
        for view in order {
            let slot = self.catalog_mut(view);
            if slot.loaded_for == Some(save_id) {
                continue;
            }
            slot.clear();
            slot.loaded_for = Some(save_id);
            slot.state = LoadState::Loading;
            pending.push(view);
        }
        if pending.is_empty() {
            return;
        }
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let catalog = match fm_store::Catalog::open_read_only(&path) {
                Ok(catalog) => catalog,
                Err(error) => {
                    let msg = error.to_string();
                    for view in pending {
                        let _ = sender.send(Worker::CatalogRowsFailed {
                            view,
                            save_id,
                            error: msg.clone(),
                        });
                    }
                    return;
                }
            };
            for view in pending {
                let started = Instant::now();
                let event = match view.read(&catalog, save_id).and_then(|mut table| {
                    if view == CatalogView::Clubs {
                        let names = crate::nations::for_snapshot(&catalog, save_id)?;
                        for row in &mut table.rows {
                            if let Some(cell) = row.cells.get_mut(2)
                                && let Some(name) = cell
                                    .as_ref()
                                    .and_then(|id| id.parse::<i64>().ok())
                                    .and_then(|id| names.get(&id))
                            {
                                *cell = Some(name.clone());
                            }
                        }
                    }
                    Ok(table)
                }) {
                    Ok(table) => Worker::CatalogRows {
                        view,
                        save_id,
                        table,
                        ms: started.elapsed().as_secs_f64() * 1000.0,
                    },
                    Err(error) => Worker::CatalogRowsFailed {
                        view,
                        save_id,
                        error: error.to_string(),
                    },
                };
                let _ = sender.send(event);
            }
        });
    }

    /// A single table click opens a non-destructive, dismissible overlay. Only the selected
    /// player's archived JSON is decoded, so 77k-row tables remain responsive.
    pub(super) fn open_player_profile(
        &mut self,
        ordinal: usize,
        row: PlayerRow,
        cx: &mut Context<Self>,
    ) {
        let Some(save_id) = self.selected_snapshot_id() else {
            return;
        };
        let uid = row.uid;
        if self
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid != uid as u32)
        {
            self.player_edit = None;
            self.edit_error = None;
        }
        self.player_profile = Some(OpenPlayerProfile {
            save_id,
            ordinal: ordinal as i64,
            row,
            detail: PlayerProfileLoad::Loading,
        });
        self.player_profile_all_fields = false;
        self.player_profile_section = ProfileSection::default();
        let ordinal = ordinal as i64;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| {
                    let json = catalog.player_profile(save_id, ordinal, uid)?;
                    let names = crate::nations::for_snapshot(&catalog, save_id)?;
                    Ok(json.map(|json| crate::nations::profile_json(json, &names)))
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::PlayerProfile {
                save_id,
                ordinal,
                uid,
                result,
            });
        });
        cx.notify();
    }

    /// Follow a profile's club link: the Players club filter is set to that club's name and the
    /// drawer closes on the filtered table. The other filters stay as they were.
    pub(super) fn filter_by_club(
        &mut self,
        club: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let club = club.to_owned();
        self.inputs
            .club
            .update(cx, |state, cx| state.set_value(club, window, cx));
        self.player_profile = None;
        self.player_edit = None;
        self.edit_error = None;
        self.refilter(cx);
    }

    /// Read the open player's season history on a worker, once per player and snapshot; a
    /// failed read is tried again the next time the tab is shown.
    pub(super) fn load_player_history(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = &self.player_profile else {
            return;
        };
        let (save_id, uid) = (profile.save_id, profile.row.uid);
        if self.player_history.as_ref().is_some_and(|history| {
            (history.save_id, history.uid) == (save_id, uid)
                && !matches!(history.load, HistoryLoad::Failed(_))
        }) {
            return;
        }
        self.player_history = Some(PlayerHistory {
            save_id,
            uid,
            load: HistoryLoad::Loading,
        });
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.player_season_history(save_id, uid))
                .map(|rows| rows.map(|rows| player_profile_data::season_lines(&rows)))
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::PlayerHistory {
                save_id,
                uid,
                result,
            });
        });
        cx.notify();
    }

    /// Choose a player for comparison, or complete the pair when one is already selected.
    ///
    /// The archived profile has already been decoded for the drawer, so this is a local state
    /// change: no worker, no catalog query and no new read of the save.
    pub(super) fn select_for_comparison(
        &mut self,
        row: PlayerRow,
        json: String,
        cx: &mut Context<Self>,
    ) {
        match ComparePlayer::from_profile(&row, &json) {
            Ok(player) => {
                match crate::player_compare::choose(self.compare_candidate.take(), player) {
                    crate::player_compare::SelectionOutcome::Candidate(player) => {
                        self.compare_candidate = Some(player);
                    }
                    crate::player_compare::SelectionOutcome::Comparison(pair) => {
                        self.player_comparison = Some(pair);
                    }
                    crate::player_compare::SelectionOutcome::Cleared => {
                        self.compare_candidate = None;
                    }
                }
                self.compare_error = None;
            }
            Err(error) => self.compare_error = Some(error),
        }
        cx.notify();
    }

    /// Rebuild the visible indices of whichever table is showing.
    pub(super) fn refilter(&mut self, cx: &mut Context<Self>) {
        match self.view {
            View::Players => self.refilter_players(cx),
            View::Catalog(view) => self.refilter_catalog(view, cx),
            View::Compare => {}
            View::Saves => {}
            View::Tables => {}
            View::Squad => {}
            View::Manage => {}
            View::Home => {}
            View::Fixtures => {}
        }
    }

    /// Schedule the FTS5 read only when the name, row kind or snapshot changes. Dropping the
    /// previous timer cancels an unstarted read; request ids discard stale reads already running.
    pub(super) fn queue_name_query(
        &mut self,
        kind: &'static str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            self.name_search = None;
            self.search_error = None;
            return;
        }
        let Some(save_id) = self.selected_snapshot_id() else {
            self.name_search = None;
            self.search_error = Some(String::from("the name search needs an imported snapshot"));
            return;
        };
        if self.name_search.as_ref().is_some_and(|search| {
            search.save_id == save_id && search.kind == kind && search.text == text
        }) {
            return;
        }

        self.search_error = None;
        self.name_request += 1;
        let request = self.name_request;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        let query = text.to_owned();
        let timer = cx.background_executor().timer(NAME_DEBOUNCE);
        let debounce = cx.spawn(async move |_, _| {
            timer.await;
            thread::spawn(move || {
                let result = fm_store::Catalog::open_read_only(&path)
                    .and_then(|catalog| {
                        catalog.search_kind(save_id, kind, &query, MAX_SEARCH_MATCHES)
                    })
                    .map(|uids| uids.into_iter().collect())
                    .map_err(|error| error.to_string());
                let _ = sender.send(Worker::NameMatches { request, result });
            });
        });
        self.name_search = Some(NameSearch {
            request,
            save_id,
            kind,
            text: text.to_owned(),
            matches: None,
            _debounce: debounce,
        });
    }

    pub(super) fn name_matches(&self) -> Option<&HashSet<i64>> {
        self.name_search.as_ref()?.matches.as_ref()
    }

    pub(super) fn name_query_pending(&self) -> bool {
        self.name_search
            .as_ref()
            .is_some_and(|search| search.matches.is_none())
    }

    pub(super) fn refilter_catalog(&mut self, view: CatalogView, cx: &mut Context<Self>) {
        let search = self
            .inputs
            .catalog_search(view)
            .read(cx)
            .value()
            .to_string();
        let search = search.trim();
        self.queue_name_query(view.table(), search, cx);
        let visible: Vec<u32> = {
            let rows = &self.catalog(view).rows;
            if search.is_empty() {
                (0..rows.len() as u32).collect()
            } else {
                match self.name_matches() {
                    Some(uids) => rows
                        .iter()
                        .enumerate()
                        .filter(|(_, row)| uids.contains(&row.uid))
                        .map(|(index, _)| index as u32)
                        .collect(),
                    None => Vec::new(),
                }
            }
        };
        let visible = Rc::new(visible);
        let table = {
            let slot = self.catalog_mut(view);
            slot.visible = visible.clone();
            slot.table.clone()
        };
        if let Some(table) = table {
            table.update(cx, |state, cx| {
                // The delegate keeps the sort it holds: a search reorders what it keeps.
                state.delegate_mut().show(visible);
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(super) fn refilter_players(&mut self, cx: &mut Context<Self>) {
        let [
            search,
            club,
            position,
            ca_min,
            ca_max,
            pa_min,
            pa_max,
            age_min,
            age_max,
            wage_max,
            contract_before,
            value_max,
            familiarity_min,
        ] = self.inputs.texts(cx);
        let mut filter = match PlayerFilter::parse(FilterFields {
            search: &search,
            club: &club,
            position: &position,
            ca_min: &ca_min,
            ca_max: &ca_max,
            pa_min: &pa_min,
            pa_max: &pa_max,
            age_min: &age_min,
            age_max: &age_max,
            wage_max: &wage_max,
            contract_before: &contract_before,
            value_max: &value_max,
            familiarity_min: &familiarity_min,
            my_club: self.my_club_filter,
        }) {
            Ok(filter) => filter,
            Err(error) => {
                self.filter_error = Some(error);
                cx.notify();
                return;
            }
        };
        filter.club_gender = self
            .same_gender_filter
            .then(|| self.managed_club_gender())
            .flatten();
        self.filter = filter;
        self.filter_error = None;
        let search = self.filter.search.clone();
        self.queue_name_query("players", &search, cx);
        let my_club_uid = if self.my_club_filter {
            self.managed_club.as_ref().map(|(uid, _)| i64::from(*uid))
        } else {
            None
        };
        let mut visible = if search.is_empty() {
            self.filter.apply(&self.players, None, my_club_uid)
        } else {
            self.name_matches()
                .map(|uids| self.filter.apply(&self.players, Some(uids), my_club_uid))
                .unwrap_or_default()
        };
        if self.shortlist_filter {
            let starred = self.shortlisted_uids();
            visible.retain(|&index| {
                self.players
                    .get(index as usize)
                    .is_some_and(|player| starred.contains(&player.row.uid))
            });
        }
        self.visible = Rc::new(visible);
        if let Some(table) = self.table.clone() {
            let visible = self.visible.clone();
            table.update(cx, |state, cx| {
                // The delegate keeps the sort it holds: a filter reorders what it keeps.
                players_table::show_rows(state, visible, cx);
            });
        }
        cx.notify();
    }

    /// Write the visible rows to a CSV beside the catalog, with the same columns as the table.
    pub(super) fn export_csv(&mut self, cx: &mut Context<Self>) {
        let result = self.write_csv(cx);
        match &result {
            Ok(message) => println!("fm-scoutr: {message}"),
            Err(error) => println!("fm-scoutr: CSV export failed: {error}"),
        }
        self.export = Some(result);
        cx.notify();
    }

    pub(super) fn write_csv(&self, cx: &Context<Self>) -> Result<String, String> {
        let directory = self
            .catalog_path
            .parent()
            .map(|parent| parent.join("exports"))
            .unwrap_or_else(|| PathBuf::from("exports"));
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        let name = self
            .selected_entry()
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        let path = directory.join(format!("{}-{}.csv", slug(&name), self.view.slug()));
        let (header, lines) = match self.view {
            View::Players => {
                let order: &[u32] = match self.table.as_ref() {
                    Some(table) => table.read(cx).delegate().visible_order(),
                    None => self.visible.as_slice(),
                };
                (
                    String::from(CSV_HEADER),
                    order
                        .iter()
                        .filter_map(|&index| self.players.get(index as usize))
                        .map(|player| csv_line(&player.row))
                        .collect::<Vec<_>>(),
                )
            }
            View::Catalog(view) => {
                let slot = self.catalog(view);
                let order: &[u32] = match slot.table.as_ref() {
                    Some(table) => table.read(cx).delegate().visible_order(),
                    None => slot.visible.as_slice(),
                };
                (
                    catalog_table::csv_header(slot.headers),
                    order
                        .iter()
                        .filter_map(|&index| slot.rows.get(index as usize))
                        .map(|row| catalog_table::csv_line(slot.headers, row))
                        .collect::<Vec<_>>(),
                )
            }
            // The Compare pane lists differences rather than rows of its own, and only the two
            // table views offer an export; the arm keeps the match exhaustive.
            View::Compare | View::Squad => (String::new(), Vec::new()),
            // The Saves pane lists copies rather than rows, and offers no export either.
            View::Saves => (String::new(), Vec::new()),
            // The Tables, Manage, Home and Fixtures panes do not export catalog rows.
            View::Tables | View::Manage | View::Home | View::Fixtures => {
                (String::new(), Vec::new())
            }
        };
        let mut csv = String::with_capacity(lines.len() * 48 + header.len());
        csv.push_str(&header);
        csv.push('\n');
        for line in &lines {
            csv.push_str(line);
            csv.push('\n');
        }
        let exported = lines.len();
        std::fs::write(&path, csv).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(format!("Exported {exported} rows to {}", path.display()))
    }
}
