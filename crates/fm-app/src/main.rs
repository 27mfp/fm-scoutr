//! Scoutr, the desktop window over the native save reader and its SQLite catalog.
//!
//! The window is deliberately thin: it discovers saves, starts imports, and reads committed
//! snapshots. Decoding a save and writing the catalog stay in `fm-core` and `fm-store`.

mod app;
mod chat;
mod custom_presets;
mod filters;
mod graphics;
mod i18n;
mod icons;
mod labels;
mod names;
mod nations;
mod notes;
mod panes;
#[cfg(test)]
mod perf_bench;
mod player_compare;
mod player_edit;
mod preferences;
#[cfg(test)]
mod property_tests;
mod saved_filters;
mod saves;
mod shortlist;
mod widgets;

use panes::{
    club_profile, compare_view, dashboard_view, fixtures_view, manage_boards, manage_forms,
    manage_view, saves_list, saves_view, squad_view, staff_profile, tables_view, tactical_ai,
};
use widgets::{catalog_table, players_table, table_width};

use std::path::PathBuf;
use std::time::Instant;

use fm_core::paths;
use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};

const APP_NAME: &str = "Scoutr";

fn main() -> std::process::ExitCode {
    // `fm-scoutr mcp` is the Chat's tool server: stdout carries protocol, so this runs first.
    if let Some(code) = chat::serve_if_asked() {
        return code;
    }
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
                        title: Some(APP_NAME.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let view =
                        cx.new(|cx| app::FmScoutr::new(catalog.clone(), started, window, cx));
                    app::bind_switcher_keys(cx, view.downgrade());
                    // gpui-component's theme, inputs and tables render inside a Root.
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .expect("open the Scoutr window");
            println!(
                "fm-scoutr: window opened {:.1} ms after launch",
                started.elapsed().as_secs_f64() * 1000.0
            );
        });
    std::process::ExitCode::SUCCESS
}

/// The catalog the app imports into and reads from: the user's data directory, the same place
/// the README names. `FM_SCOUTR_CATALOG` points a verification run at a scratch catalog.
fn catalog_path() -> PathBuf {
    if let Some(path) = paths::env_override("FM_SCOUTR_CATALOG", "FM_SCOUT_CATALOG") {
        return PathBuf::from(path);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    paths::data_path(&data, "catalog.sqlite3")
}
