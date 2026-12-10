//! #236: every supported language is an equivalence class, not a prefix match.
use super::*;
#[test]
fn selection_and_readback_agree_for_aliases_without_crossing_languages() {
    let languages = [
        ("Danish", "Dansk"),
        ("German", "Deutsch"),
        ("British English", "English"),
        ("US English", "English (US)"),
        ("Spanish", "Español"),
        ("Latin American Spanish", "Español latinoamericano"),
        ("French", "Français"),
        ("Italian", "Italiano"),
        ("Dutch", "Nederlands"),
        ("Norwegian", "Norsk"),
        ("Polish", "Polski"),
        ("Portuguese", "Português"),
        ("Swedish", "Svenska"),
        ("Turkish", "Türkçe"),
        ("Greek", "Ελληνικά"),
        ("Russian", "Русский"),
        ("Arabic", "اَلْعَرَبِيَّةُ"),
        ("Korean", "한국어"),
        ("Japanese", "日本語"),
        ("Simplified Chinese", "简体中文"),
    ];
    for (i, (alias, native)) in languages.iter().enumerate() {
        for (j, (other_alias, other_native)) in languages.iter().enumerate() {
            for a in [alias, native] {
                for b in [other_alias, other_native] {
                    assert_eq!(same(a, b), i == j, "{a:?}, {b:?}");
                }
            }
        }
        for rotate in 0..languages.len() {
            let menu = languages
                .iter()
                .cycle()
                .skip(rotate)
                .take(languages.len())
                .map(|(_, n)| e(n, n, true, &["FloatingElement"]))
                .collect();
            let selected = option(menu, alias)
                .unwrap()
                .expect("one exact selectable option");
            assert_eq!(selected.path, *native);
        }
    }
}

// #232: the caption and sibling value must refer to the same shown General dropdown,
// independent of locale or the bridge's text enumeration order.
#[test]
fn the_game_language_field_is_identified_by_row_not_by_a_matching_value_elsewhere() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
    use crate::game::ui::fake;
    for caption in ["Idioma do Jogo", "Language", "Game Language"] {
        for rotate in [0, 1, 5, 11] {
            let mut tree = formats_rows(caption, "English");
            tree.rotate_left(rotate);
            let server = ScriptedServer::start(move |request| {
                let r: Value = serde_json::from_str(request).unwrap();
                assert_eq!(r["op"], "ui_find");
                json!({"id":r["id"],"ok":true,"result":fake::find(&tree,&r)}).to_string()
            });
            let _env = BridgeEnv::set(server.addr());
            let target = formats_language_field(&e("", "0/2", true, &[]))
                .unwrap()
                .expect("language field");
            assert_eq!(target.path, format!("{FORMATS_ROW}/1/0/0/0/0/0/0"));
            assert_eq!(read_field(&target).unwrap(), "English");
        }
    }
}
