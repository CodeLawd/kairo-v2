//! Local SQLite lyrics library and workspace song-file reconciliation.

mod hymnal;
mod import;
mod library;
pub mod online;
mod online_service;

pub use import::{parse_open_lyrics, parse_section_label};
pub use kairo_domain::lyrics::HYMNAL_NAME;
pub use library::{FolderSync, LyricsError, LyricsService};
pub use online_service::song_match_key;
