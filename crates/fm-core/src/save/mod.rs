//! Opening a save: the container, its directory, its metadata and where records begin.
//!
//! Nothing here knows what a table means. Layouts decide that, and they are read while a save is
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
