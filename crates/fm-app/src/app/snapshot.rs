//! Reading the selected snapshot: players, catalog rows, filters, FTS5 search, profiles, and CSV.

use super::*;
use Worker as W;

pub(super) const NAME_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);
pub(super) const MAX_SEARCH_MATCHES: u32 = 200_000;

fn read_cat_view(c: &Catalog, view: CatalogView, sid: i64) -> SRes<CatalogTable> {
    let mut tbl = view.read(c, sid)?;
    ret!(view != CatalogView::Clubs => Ok(tbl));
    let names = crate::nations::for_snapshot(c, sid)?;
    for row in &mut tbl.rows {
        let Some(cell) = row.cells.get_mut(2) else {
            continue;
        };
        let id = cell.as_deref().and_then(|s| s.parse().ok());
        if let Some(n) = id.and_then(|id| names.get(&id)) {
            *cell = Some(n.clone());
        }
    }
    Ok(tbl)
}

impl FmScoutr {
    pub(super) fn load_selected_snapshot(&mut self) {
        let Some(sid) = self.selected_snapshot_id() else {
            self.clear_players();
            return self.clear_catalog();
        };
        ret!(self.loaded_for == Some(sid));
        self.clear_players();
        (self.loaded_for, self.players_state) = (Some(sid), LoadState::Loading);
        let path = self.catalog_path.clone();
        self.spawn(move || {
            let t = Instant::now();
            let res = ro_cat(&path, |c| {
                let rows = c.players(sid)?;
                let nations = crate::nations::for_snapshot(c, sid).unwrap_or_default();
                let mut uids = HashMap::with_capacity(rows.len());
                let ps = rows.into_iter().map(|r| {
                    let _ = r.unique_id.map(|u| uids.insert(r.uid, u));
                    PlayerView::new(r)
                });
                Ok((ps.collect(), uids, nations, ms(t)))
            });
            W::Players(sid, res)
        });
    }
    pub(super) fn clear_players(&mut self) {
        (self.players, self.nations_map) = (Rc::default(), Rc::default());
        (self.visible, self.players_state) = (Rc::default(), LoadState::Empty);
        self.person_uids.clear();
        (self.table, self.player_table_subscription) = (None, None);
        (self.player_profile, self.player_history, self.export) = (None, None, None);
        (self.compare_candidate, self.player_comparison) = (None, None);
        (self.compare_error, self.player_edit, self.edit_error) = (None, None, None);
        (self.loaded_for, self.my_club_filter, self.shortlist_filter) = (None, false, false);
    }
    pub(super) fn clear_catalog(&mut self) {
        self.clubs_catalog.clear();
        self.staff_catalog.clear();
        self.graphics = Rc::new(self.graphics.with_catalog(Default::default()));
    }
    pub(super) fn load_catalog_rows(&mut self) {
        let save_id = some!(self.selected_snapshot_id() => self.clear_catalog());
        if self.clubs_catalog.loaded_for != Some(save_id) {
            self.graphics = Rc::new(self.graphics.with_catalog(Default::default()));
        }
        let order = match self.view {
            View::Catalog(CatalogView::Staff) => [CatalogView::Staff, CatalogView::Clubs],
            _ => [CatalogView::Clubs, CatalogView::Staff],
        };
        let mut pending = Vec::new();
        for v in order {
            let s = self.catalog_mut(v);
            if s.loaded_for != Some(save_id) {
                s.clear();
                (s.loaded_for, s.state) = (Some(save_id), LoadState::Loading);
                pending.push(v);
            }
        }
        ret!(pending.is_empty());
        let path = self.catalog_path.clone();
        self.spawn_tx(move |tx| {
            let cat = Catalog::open_read_only(&path).map_err(|e| e.to_string());
            for view in pending {
                let t = Instant::now();
                let rd = |c: &Catalog| read_cat_view(c, view, save_id).map_err(|e| e.to_string());
                let ev = match cat.as_ref().map_err(Clone::clone).and_then(rd) {
                    Ok(tbl) => W::CatalogRows(view, save_id, tbl, ms(t)),
                    Err(error) => W::CatalogRowsFailed {
                        view,
                        save_id,
                        error,
                    },
                };
                let _ = tx.send(ev);
            }
        });
    }
    pub(super) fn open_player_profile(&mut self, ord: usize, row: PlayerRow, cx: &mut Cx<'_>) {
        let save_id = some!(self.selected_snapshot_id());
        let (uid, ordinal) = (row.uid, ord as i64);
        let pe = self.player_edit.as_ref();
        if pe.is_some_and(|e| e.uid != uid as u32) {
            (self.player_edit, self.edit_error) = (None, None);
        }
        let detail = PlayerProfileLoad::Loading;
        self.player_profile = Some(OpenPlayerProfile {
            save_id,
            ordinal,
            row,
            detail,
        });
        self.player_profile_all_fields = false;
        self.player_profile_section = ProfileSection::default();
        let path = self.catalog_path.clone();
        self.spawn_cx(cx, move || {
            let result = ro_cat(&path, |c| {
                let j = c.player_profile(save_id, ordinal, uid)?;
                let ns = crate::nations::for_snapshot(c, save_id)?;
                Ok(j.map(|s| crate::nations::profile_json(s, &ns)))
            });
            W::PlayerProfile {
                save_id,
                ordinal,
                uid,
                result,
            }
        });
    }
    pub(super) fn filter_by_club(&mut self, club: &str, w: &mut Win, cx: &mut Cx<'_>) {
        set_inp(&self.inputs.club, club.to_owned(), w, cx);
        (self.player_profile, self.player_edit, self.edit_error) = (None, None, None);
        self.refilter(cx);
    }
    pub(super) fn load_player_history(&mut self, cx: &mut Cx<'_>) {
        let p = some!(&self.player_profile);
        let (save_id, uid) = (p.save_id, p.row.uid);
        let ok = |h: &PlayerHistory| {
            (h.save_id, h.uid) == (save_id, uid) && !matches!(h.load, HistoryLoad::Failed(_))
        };
        ret!(self.player_history.as_ref().is_some_and(ok));
        let load = HistoryLoad::Loading;
        self.player_history = Some(PlayerHistory { save_id, uid, load });
        let path = self.catalog_path.clone();
        self.spawn_cx(cx, move || {
            let result = ro_cat(&path, |c| {
                let r = c.player_season_history(save_id, uid)?;
                Ok(r.map(|r| player_profile_data::season_lines(&r)))
            });
            W::PlayerHistory {
                save_id,
                uid,
                result,
            }
        });
    }
    pub(super) fn select_for_comparison(&mut self, row: PlayerRow, json: &str, cx: &mut Cx<'_>) {
        use crate::player_compare::{SelectionOutcome as O, choose};
        match ComparePlayer::from_profile(&row, json) {
            Ok(player) => {
                match choose(self.compare_candidate.take(), player) {
                    O::Candidate(p) => self.compare_candidate = Some(p),
                    O::Comparison(pair) => self.player_comparison = Some(pair),
                    O::Cleared => self.compare_candidate = None,
                }
                self.compare_error = None;
            }
            Err(e) => self.compare_error = Some(e),
        }
        cx.notify();
    }
    pub(super) fn refilter(&mut self, cx: &mut Cx<'_>) {
        match self.view {
            View::Players => self.refilter_players(cx),
            View::Catalog(v) => self.refilter_catalog(v, cx),
            _ => {}
        }
    }
    pub(super) fn queue_name_query(&mut self, kind: &'static str, text: &str, cx: &mut Cx<'_>) {
        ret!(text.is_empty() => (self.name_search, self.search_error) = (None, None));
        let save_id = some!(self.selected_snapshot_id() => {
            self.name_search = None;
            self.search_error = Some("the name search needs an imported snapshot".into());
        });
        let same = |s: &NameSearch| s.save_id == save_id && s.kind == kind && s.text == text;
        ret!(self.name_search.as_ref().is_some_and(same));
        (self.search_error, self.name_request) = (None, self.name_request + 1);
        let (request, path) = (self.name_request, self.catalog_path.clone());
        let (tx, q, text) = (self.sender.clone(), text.to_owned(), text.to_owned());
        let timer = cx.background_executor().timer(NAME_DEBOUNCE);
        let _debounce = cx.spawn(async move |_, _| {
            timer.await;
            thread::spawn(move || {
                let result = ro_cat(&path, |c| {
                    let v = c.search_kind(save_id, kind, &q, MAX_SEARCH_MATCHES)?;
                    Ok(v.into_iter().collect())
                });
                let _ = tx.send(W::NameMatches { request, result });
            });
        });
        let matches = None;
        self.name_search = Some(NameSearch {
            request,
            save_id,
            kind,
            text,
            matches,
            _debounce,
        });
    }
    pub(super) fn name_matches(&self) -> Option<&HashSet<i64>> {
        self.name_search.as_ref()?.matches.as_ref()
    }
    pub(super) fn name_query_pending(&self) -> bool {
        let ns = self.name_search.as_ref();
        ns.is_some_and(|s| s.matches.is_none())
    }
    pub(super) fn refilter_catalog(&mut self, view: CatalogView, cx: &mut Cx<'_>) {
        let q = inp_trim(self.inputs.catalog_search(view), cx);
        self.queue_name_query(view.table(), &q, cx);
        let rows = &self.catalog(view).rows;
        let vis: Vec<u32> = if q.is_empty() {
            (0..rows.len() as u32).collect()
        } else if let Some(u) = self.name_matches() {
            let it = (0..rows.len() as u32).filter(|&i| u.contains(&rows[i as usize].uid));
            it.collect()
        } else {
            Vec::new()
        };
        let vis = Rc::new(vis);
        let slot = self.catalog_mut(view);
        slot.visible = vis.clone();
        if let Some(t) = slot.table.clone() {
            t.update(cx, |s, cx| (s.delegate_mut().show(vis), cx.notify()));
        }
        cx.notify();
    }
    pub(super) fn refilter_players(&mut self, cx: &mut Cx<'_>) {
        let t = self.inputs.texts(cx);
        let fields = FilterFields {
            search: &t[0],
            club: &t[1],
            position: &t[2],
            ca_min: &t[3],
            ca_max: &t[4],
            pa_min: &t[5],
            pa_max: &t[6],
            age_min: &t[7],
            age_max: &t[8],
            wage_max: &t[9],
            contract_before: &t[10],
            value_max: &t[11],
            familiarity_min: &t[12],
            my_club: self.my_club_filter,
        };
        let mut filter = match PlayerFilter::parse(fields) {
            Ok(f) => f,
            Err(e) => return (self.filter_error = Some(e), cx.notify()).1,
        };
        let gdr = self.same_gender_filter.then(|| self.managed_club_gender());
        filter.club_gender = gdr.flatten();
        (self.filter, self.filter_error) = (filter, None);
        let search = self.filter.search.clone();
        self.queue_name_query("players", &search, cx);
        let mc = self.managed_club.as_ref().filter(|_| self.my_club_filter);
        let my_uid = mc.map(|(u, _)| i64::from(*u));
        let app = |u| self.filter.apply(&self.players, u, my_uid);
        let mut vis = if search.is_empty() {
            app(None)
        } else {
            self.name_matches().map_or_else(Vec::new, |u| app(Some(u)))
        };
        if self.shortlist_filter {
            let (st, ps) = (self.shortlisted_uids(), &self.players);
            vis.retain(|&i| ps.get(i as usize).is_some_and(|p| st.contains(&p.row.uid)));
        }
        self.visible = Rc::new(vis);
        if let Some(t) = self.table.clone() {
            let vis = self.visible.clone();
            t.update(cx, |s, cx| players_table::show_rows(s, vis, cx));
        }
        cx.notify();
    }
    pub(super) fn export_csv(&mut self, cx: &mut Cx<'_>) {
        let res = self.write_csv(cx);
        let err = |e: &String| format!("CSV export failed: {e}");
        println!("fm-scoutr: {}", res.as_ref().map_or_else(err, Clone::clone));
        self.export = Some(res);
        cx.notify();
    }
    fn write_csv(&self, cx: &Cx<'_>) -> Res<String> {
        let par = self.catalog_path.parent();
        let dir = par.map_or("exports".into(), |p| p.join("exports"));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = self.selected_entry().map_or("", |e| e.name.as_str());
        let path = dir.join(format!("{}-{}.csv", slug(name), self.view.slug()));
        let (hdr, mut ls): (String, Vec<String>) = match self.view {
            View::Players => {
                let tbl = self.table.as_ref();
                let ord = tbl.map_or(&self.visible[..], |t| t.read(cx).delegate().visible_order());
                let ps = ord.iter().filter_map(|&i| self.players.get(i as usize));
                (CSV_HEADER.into(), ps.map(|p| csv_line(&p.row)).collect())
            }
            View::Catalog(v) => {
                let s = self.catalog(v);
                let tbl = s.table.as_ref();
                let ord = tbl.map_or(&s.visible[..], |t| t.read(cx).delegate().visible_order());
                let rs = ord.iter().filter_map(|&i| s.rows.get(i as usize));
                let ls = rs.map(|r| catalog_table::csv_line(s.headers, r)).collect();
                (catalog_table::csv_header(s.headers), ls)
            }
            _ => (String::new(), Vec::new()),
        };
        let n = ls.len();
        ls.insert(0, hdr);
        let csv = format!("{}\n", ls.join("\n"));
        std::fs::write(&path, csv).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("Exported {n} rows to {}", path.display()))
    }
}
