//! The window's markup, one module per pane.

macro_rules! on {
    ($cx:expr, |$this:tt, $c:tt| $body:expr) => {
        $cx.listener(|$this, _: &ClickEvent, _, $c| {
            let _ = $body;
        })
    };
    ($cx:expr, move |$this:tt, $c:tt| $body:expr) => {
        $cx.listener(move |$this, _: &ClickEvent, _, $c| {
            let _ = $body;
        })
    };
}

macro_rules! on_w {
    ($cx:expr, |$this:tt, $w:tt, $c:tt| $body:expr) => {
        $cx.listener(|$this, _: &ClickEvent, $w, $c| {
            let _ = $body;
        })
    };
    ($cx:expr, move |$this:tt, $w:tt, $c:tt| $body:expr) => {
        $cx.listener(move |$this, _: &ClickEvent, $w, $c| {
            let _ = $body;
        })
    };
}

pub(crate) mod catalog;
pub(crate) mod chat;
pub(crate) mod compare;
pub(crate) mod player_compare;
pub(crate) mod player_edit;
pub(crate) mod player_profile;
pub(crate) mod player_profile_sections;
pub(crate) mod players;
pub(crate) mod saves;
pub(crate) mod settings;
pub(crate) mod shell;
pub(crate) mod squad;
pub(crate) mod staff_profile;
pub(crate) mod tables;

pub(crate) mod club_profile;
pub(crate) mod fixtures;
pub(crate) mod home;
pub(crate) mod manage;
pub(crate) mod manage_boards;
pub(crate) mod palette;
pub(crate) mod ui;
