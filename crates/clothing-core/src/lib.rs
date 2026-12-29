//! Clothing Manager core engine.
//!
//! All business logic lives here. The desktop UI (Tauri) and the planned MCP
//! server are thin adapters over [`engine::Engine`]; nothing is implemented twice.

pub mod archive;
pub mod catalog;
pub mod db;
pub mod engine;
pub mod error;
pub mod expand;
pub mod fixes;
pub mod fsutil;
pub mod import;
pub mod inspect;
pub mod jobs;
pub mod locks;
pub mod merge;
pub mod organization;
pub mod outfits;
pub mod project;
pub mod packs;
pub mod preview;
pub(crate) mod recognize;
pub mod report;
pub mod settings;
pub mod shopmeta;
pub mod streaming;
pub mod deploy;
pub mod sync;
pub mod testkit;
pub mod texstudio;
pub mod txn;
pub mod update;
pub mod validate;
pub mod variants;
pub mod watch;

pub use engine::Engine;
pub use error::{CoreError, Result};
pub use gta_formats;
pub use rusqlite;
pub use texture_tools;
