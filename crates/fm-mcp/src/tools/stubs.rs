//! Tools the registry advertises but this build does not wire to a backend.
//!
//! They stay listed on purpose: a client that reads the registry learns what the server intends
//! to offer, and the call itself says which tool is missing instead of failing as unknown. The
//! message tells the truth per tool — where the same capability does exist, it names it.

pub fn not_wired(name: &str) -> String {
    match name {
        "inbox_reply" => {
            "inbox_reply is not wired: a silent news reply goes through game_inbox_respond, \
             which takes the index and option_index that game_inbox reports per row; writing a \
             reply of one's own is not implemented in this build"
                .to_string()
        }
        _ => format!(
            "{name} is not wired yet: no backend answers it in this build — the game bridge has \
             no op for it and the save does not hold what it would write; the wired surface is \
             in tools/fmagent/plugin/README.md and the open work is in the issues"
        ),
    }
}
