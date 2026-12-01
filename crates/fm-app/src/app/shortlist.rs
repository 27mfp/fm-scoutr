//! Starring players into the selected career's shortlist, and the table's view of it.

use super::*;

impl FmScoutr {
    /// The career the loaded rows belong to, as the snapshot's container names it.
    pub(super) fn shortlist_career(&self) -> Option<String> {
        self.selected_snapshot()
            .map(|snapshot| snapshot.save_name.clone())
            .or_else(|| self.selected_entry().map(|entry| entry.name.clone()))
    }

    pub(super) fn shortlisted_uids(&self) -> HashSet<i64> {
        self.shortlist_career()
            .map(|career| self.shortlist.players(&career))
            .unwrap_or_default()
    }

    pub(super) fn is_shortlisted(&self, uid: i64) -> bool {
        self.shortlist_career()
            .is_some_and(|career| self.shortlist.contains(&career, uid))
    }

    /// Star or unstar a player and write the shortlist file at once. A failed write keeps the
    /// star on screen and says so, rather than silently losing it at the next launch.
    pub(super) fn toggle_shortlist(&mut self, uid: i64, cx: &mut Context<Self>) {
        let Some(career) = self.shortlist_career() else {
            return;
        };
        self.shortlist.toggle(&career, uid);
        self.shortlist_error = crate::shortlist::save_to(&self.shortlist_path, &self.shortlist)
            .err()
            .map(|error| format!("Could not save the shortlist: {error}"));
        self.show_shortlist_in_table(cx);
        if self.shortlist_filter {
            self.refilter_players(cx);
        }
        cx.notify();
    }

    /// Give the table the stars to draw, and what a click on one does.
    pub(super) fn show_shortlist_in_table(&mut self, cx: &mut Context<Self>) {
        let Some(table) = self.table.clone() else {
            return;
        };
        let starred = Rc::new(self.shortlisted_uids());
        let view = cx.entity().downgrade();
        table.update(cx, |state, cx| {
            let delegate = state.delegate_mut();
            delegate.set_shortlisted(starred);
            delegate.set_on_star(Rc::new(move |uid, _window, cx| {
                if let Some(view) = view.upgrade() {
                    view.update(cx, |this, cx| this.toggle_shortlist(uid, cx));
                }
            }));
            cx.notify();
        });
    }
}
