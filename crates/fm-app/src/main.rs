//! `fm-scout`: the desktop window over the native save reader and its SQLite catalog.
//!
//! The window is deliberately thin: it discovers saves, starts imports, and reads committed
//! snapshots. Decoding a save and writing the catalog stay in `fm-core` and `fm-store`.

mod app;
mod catalog_table;
mod compare_view;
mod filters;
mod graphics;
mod icons;
mod labels;
mod names;
mod players_table;
mod preferences;
mod saves;
mod saves_list;
mod saves_view;
mod squad_view;
mod table_width;
mod tables_view;

use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};

fn main() {
    let started = Instant::now();
    let catalog = catalog_path();
    Application::new()
        .with_assets(icons::ScoutrAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            // The app is read for hours, so it opens dark rather than following the session.
            Theme::change(ThemeMode::Dark, None, cx);
            let bounds = Bounds::centered(None, size(px(1320.0), px(900.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Scoutr".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| app::FmScout::new(catalog.clone(), started, window, cx));
                    app::bind_switcher_keys(cx, view.downgrade());
                    // gpui-component's theme, inputs and tables render inside a Root.
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .expect("open the fm-scout window");
            println!(
                "fm-scout: window opened {:.1} ms after launch",
                started.elapsed().as_secs_f64() * 1000.0
            );
        });
}

/// The catalog the app imports into and reads from: the user's data directory, the same place
/// the README names. `FM_SCOUT_CATALOG` points a verification run at a scratch catalog.
fn catalog_path() -> PathBuf {
    if let Some(path) = std::env::var_os("FM_SCOUT_CATALOG") {
        return PathBuf::from(path);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    data.join("fm-scout/catalog.sqlite3")
}
