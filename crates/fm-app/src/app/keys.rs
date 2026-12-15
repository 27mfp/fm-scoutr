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
        ShowManage,
        ShowHome,
        ShowFixtures,
        ShowNewGens,
        ToggleSidebar,
        ToggleCommandPalette,
        ToggleChat,
        CloseOverlay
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
        KeyBinding::new("alt-8", ShowManage, None),
        KeyBinding::new("alt-9", ShowHome, None),
        KeyBinding::new("alt-0", ShowFixtures, None),
        KeyBinding::new("alt-n", ShowNewGens, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-k", ToggleCommandPalette, None),
        KeyBinding::new("ctrl-j", ToggleChat, None),
        // Inputs can consume a keystroke before a window-wide binding sees it.
        // Match their context as well, including the multiline Chat composer.
        KeyBinding::new("ctrl-j", ToggleChat, Some("Input")),
        // The Chat's box sends on Enter; Shift+Enter is the multi-line input's own new line.
        KeyBinding::new(
            "shift-enter",
            gpui_component::input::Enter { secondary: true },
            Some("Input"),
        ),
        KeyBinding::new("escape", CloseOverlay, None),
    ]);
    let sidebar = view.clone();
    cx.on_action(move |_: &ToggleSidebar, cx| {
        let _ = sidebar.update(cx, |this, cx| {
            this.sidebar_collapsed = !this.sidebar_collapsed;
            cx.notify();
        });
    });
    let palette = view.clone();
    cx.on_action(move |_: &ToggleCommandPalette, cx| {
        let _ = palette.update(cx, |this, cx| {
            this.palette_open = !this.palette_open;
            this.palette_selected = 0;
            cx.notify();
        });
    });
    let chat = view.clone();
    cx.on_action(move |_: &ToggleChat, cx| {
        // Opening focuses the box, which needs the window; the key arrives while the window is
        // being updated, so the toggle waits for that update to end.
        let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
            return;
        };
        let chat = chat.clone();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                chat.update(cx, |this, cx| this.toggle_chat(w, cx))
            });
        });
    });
    let esc = view.clone();
    cx.on_action(move |_: &CloseOverlay, cx| {
        let _ = esc.update(cx, |this, cx| {
            if this.palette_open {
                this.palette_open = false;
                cx.notify();
            }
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
    let manage = view.clone();
    let home = view.clone();
    let fixtures = view.clone();
    let newgens = view.clone();
    cx.on_action(move |_: &ShowSaves, cx| {
        let _ = view.update(cx, |this, cx| this.set_view(View::Saves, cx));
    });
    cx.on_action(move |_: &ShowTables, cx| {
        let _ = tables.update(cx, |this, cx| this.set_view(View::Tables, cx));
    });
    cx.on_action(move |_: &ShowSquad, cx| {
        let _ = squad.update(cx, |this, cx| this.set_view(View::Squad, cx));
    });
    cx.on_action(move |_: &ShowManage, cx| {
        let _ = manage.update(cx, |this, cx| this.set_view(View::Manage, cx));
    });
    cx.on_action(move |_: &ShowHome, cx| {
        let _ = home.update(cx, |this, cx| this.set_view(View::Home, cx));
    });
    cx.on_action(move |_: &ShowNewGens, cx| {
        let _ = newgens.update(cx, |this, cx| this.set_view(View::NewGens, cx));
    });
    cx.on_action(move |_: &ShowFixtures, cx| {
        let _ = fixtures.update(cx, |this, cx| this.set_view(View::Fixtures, cx));
    });
}
