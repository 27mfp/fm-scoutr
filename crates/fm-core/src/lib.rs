//! Read Football Manager save containers and records natively.
//!
//! The container layer is layout-free: it maps a save, parses the trailer directory and
//! decompresses named sections. Layouts decide what the bytes mean, and they differ per
//! build, so they live beside the decoders rather than in the container.

mod bytes;
pub mod clubs;
pub mod container;
mod contracts;
pub mod fixtures;
pub mod info;
pub mod layouts;
pub mod players;
pub mod scan;
pub mod staff;
pub mod stadiums;
pub mod tables;

pub use container::{Container, DirectoryEntry, Error, Result};
pub use info::{Date, SaveInfo};
