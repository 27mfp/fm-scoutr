//! Opening a save: the container, its directory, its metadata and where records begin.
//!
//! Nothing else here knows what a table means. `file` is the one place that pairs an open
//! container with a table read; layouts say what the bytes mean and are read while a save is
//! opened, so they live beside the container rather than beside the decoders in `crate::tables`.

pub(crate) mod bytes;
pub mod container;
pub mod file;
pub mod info;
pub(crate) mod json;
pub mod layouts;
pub mod scan;
pub(crate) mod tagged;

pub use json::json_string;
