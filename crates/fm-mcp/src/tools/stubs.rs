//! Tools the catalog advertises but this build does not wire to a backend.
//!
//! They stay listed on purpose: a client that reads the catalog learns what the server intends to
//! offer, and the call itself says which tool is missing instead of failing as unknown.

/// The advertised-but-unwired tools, in catalog order.
pub const NAMES: &[&str] = &[
    "fm_continue",
    "tactics_set",
    "lineup_set",
    "transfers_search",
    "transfer_offer_make",
    "transfer_offer_respond",
    "contract_renew",
    "inbox_list",
    "inbox_reply",
    "match_play",
    "board_requests",
    "finances_get",
];

pub fn not_wired(name: &str) -> String {
    format!("{name} is not wired yet: this build configures no game bridge, save files or catalog.")
}
