//! The tab and sidebar shortcuts, as actions bound for the whole window.

use super::*;

gpui::actions!(
    fm_scoutr,
    [
        ShowPlayers,
        ShowClubs,
        ShowStaff,
        ShowCompare,
        ShowSaves,
        ShowTables,
        ShowSquad,
        ToggleSidebar
    ]
);

/// Bind the table shortcuts. They are actions rather than a key handler on the window so they
/// fire wherever the focus sits: a key handler only sees keys once a node on the focus path
/// listens for them, and a search box takes the focus the moment it is clicked.
pub fn bind_switcher_keys(cx: &mut App, view: WeakEntity<FmScoutr>) {
    cx.bind_keys([
        KeyBinding::new("alt-1", ShowPlayers, None),
        KeyBinding::new("alt-2", ShowClubs, None),
        KeyBinding::new("alt-3", ShowStaff, None),
        KeyBinding::new("alt-4", ShowCompare, None),
        KeyBinding::new("alt-5", ShowSaves, None),
        KeyBinding::new("alt-6", ShowTables, None),
        KeyBinding::new("alt-7", ShowSquad, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
    ]);
    let sidebar = view.clone();
    cx.on_action(move |_: &ToggleSidebar, cx| {
        let _ = sidebar.update(cx, |this, cx| {
            this.sidebar_collapsed = !this.sidebar_collapsed;
            cx.notify();
        });
    });
    let players = view.clone();
    cx.on_action(move |_: &ShowPlayers, cx| {
        let _ = players.update(cx, |this, cx| this.set_view(View::Players, cx));
    });
    let clubs = view.clone();
    cx.on_action(move |_: &ShowClubs, cx| {
        let _ = clubs.update(cx, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Clubs), cx)
        });
    });
    let staff = view.clone();
    cx.on_action(move |_: &ShowStaff, cx| {
        let _ = staff.update(cx, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Staff), cx)
        });
    });
    let compare = view.clone();
    cx.on_action(move |_: &ShowCompare, cx| {
        let _ = compare.update(cx, |this, cx| this.set_view(View::Compare, cx));
    });
    let tables = view.clone();
    let squad = view.clone();
    cx.on_action(move |_: &ShowSaves, cx| {
        let _ = view.update(cx, |this, cx| this.set_view(View::Saves, cx));
    });
    cx.on_action(move |_: &ShowTables, cx| {
        let _ = tables.update(cx, |this, cx| this.set_view(View::Tables, cx));
    });
    cx.on_action(move |_: &ShowSquad, cx| {
        let _ = squad.update(cx, |this, cx| this.set_view(View::Squad, cx));
    });
}
