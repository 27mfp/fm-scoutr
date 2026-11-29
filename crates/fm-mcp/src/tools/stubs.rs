//! Tools the catalog advertises but this build does not wire to a backend.
//!
//! They stay listed on purpose: a client that reads the catalog learns what the server intends to
//! offer, and the call itself says which tool is missing instead of failing as unknown.

pub fn not_wired(name: &str) -> String {
    format!("{name} is not wired yet: this build configures no game bridge, save files or catalog.")
}
