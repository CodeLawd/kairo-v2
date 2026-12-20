//! Song libraries of other presentation apps, read into the same
//! [`Library`] the ProPresenter import fills, so one import brings any of
//! them into Kairo. Each reader only reads: nothing in the other app's
//! folders is changed.
//!
//! Formats, as their own sources and OpenLP's importers describe them:
//! - FreeShow: `Documents/FreeShow/Shows/*.show`, JSON `[id, show]`;
//!   projects in `Config/projects.json`.
//! - OpenLP: `songs/songs.sqlite`, lyrics as OpenLP's song XML.
//! - OpenSong: one XML file per song under `OpenSong/Songs`.
//! - ProPresenter 6: `.pro6` XML, slide text as base64 RTF.
//! - EasyWorship 6 and 7: `Songs.db` and `SongWords.db`, words as RTF.

mod easyworship;
mod freeshow;
mod openlp;
mod opensong;
mod parts;
mod pro6;

use std::path::{Path, PathBuf};

pub use kairo_propresenter::{Library, Song, SongPlaylist};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The library could not be read: {0}")]
    Io(#[from] std::io::Error),
    #[error("The library could not be read: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("{0}")]
    Format(String),
}

/// An app Kairo can bring songs over from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum App {
    EasyWorship,
    FreeShow,
    OpenLp,
    OpenSong,
    ProPresenter6,
}

impl App {
    pub const ALL: [App; 5] = [
        App::EasyWorship,
        App::FreeShow,
        App::OpenLp,
        App::OpenSong,
        App::ProPresenter6,
    ];

    pub fn name(self) -> &'static str {
        match self {
            App::EasyWorship => "EasyWorship",
            App::FreeShow => "FreeShow",
            App::OpenLp => "OpenLP",
            App::OpenSong => "OpenSong",
            App::ProPresenter6 => "ProPresenter 6",
        }
    }

    /// Stable id, for menus and choices.
    pub fn id(self) -> &'static str {
        match self {
            App::EasyWorship => "easyworship",
            App::FreeShow => "freeshow",
            App::OpenLp => "openlp",
            App::OpenSong => "opensong",
            App::ProPresenter6 => "propresenter6",
        }
    }

    pub fn from_id(id: &str) -> Option<App> {
        App::ALL.into_iter().find(|a| a.id() == id)
    }

    /// Where the app keeps its library on this computer, when it is there.
    pub fn find(self) -> Option<PathBuf> {
        let home = dirs::home_dir();
        let documents = dirs::document_dir().or_else(|| home.as_ref().map(|h| h.join("Documents")));
        let candidates: Vec<PathBuf> = match self {
            App::FreeShow => freeshow::folders(documents.as_deref()),
            App::OpenLp => openlp::folders(),
            App::OpenSong => documents.iter().map(|d| d.join("OpenSong")).collect(),
            App::ProPresenter6 => documents.iter().map(|d| d.join("ProPresenter6")).collect(),
            App::EasyWorship => easyworship::folders(),
        };
        candidates
            .into_iter()
            .find_map(|folder| self.library_in(&folder))
    }

    /// The library inside `folder`, which may be the library itself or a
    /// folder above it, as someone picking it by hand might choose.
    pub fn library_in(self, folder: &Path) -> Option<PathBuf> {
        if !folder.exists() {
            return None;
        }
        match self {
            App::FreeShow => freeshow::library_in(folder),
            App::OpenLp => openlp::library_in(folder),
            App::OpenSong => opensong::library_in(folder),
            App::ProPresenter6 => pro6::library_in(folder),
            App::EasyWorship => easyworship::library_in(folder),
        }
    }

    /// Reads the library at `path` (from [`App::find`] or [`App::library_in`]).
    /// Blocking: a large library takes seconds.
    pub fn read(self, path: &Path) -> Result<Library, Error> {
        match self {
            App::FreeShow => freeshow::read(path),
            App::OpenLp => openlp::read(path),
            App::OpenSong => opensong::read(path),
            App::ProPresenter6 => pro6::read(path),
            App::EasyWorship => easyworship::read(path),
        }
    }
}

/// Every file under `folder` whose name passes `keep`, depth first, sorted
/// so the order is the same on every run. Hidden files are skipped.
pub(crate) fn files_under(folder: &Path, keep: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if keep(&path) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// A copy of an SQLite file (and its write-ahead log) to read while the
/// other app may still have it open.
pub(crate) fn sqlite_copy(
    file: &Path,
    dir: &tempfile::TempDir,
) -> Result<rusqlite::Connection, Error> {
    let name = file.file_name().unwrap_or_default();
    let target = dir.path().join(name);
    std::fs::copy(file, &target)?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", file.display()));
        if side.exists() {
            std::fs::copy(&side, format!("{}{suffix}", target.display()))?;
        }
    }
    // The copy is ours, so opening it writable lets SQLite fold in the log.
    Ok(rusqlite::Connection::open(&target)?)
}
