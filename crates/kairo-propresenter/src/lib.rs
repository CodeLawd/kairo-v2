//! Reads a ProPresenter library from this computer: songs, themes,
//! playlists, media, timers and messages. ProPresenter 22 keeps them in a
//! database; versions 7 to 21 in a folder of files, which [`files`] turns
//! into the same documents. Read only: the database is copied first, so
//! ProPresenter can stay open and nothing of its is touched.

mod design;
mod files;
mod json;
mod song;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kairo_domain::lyrics::propresenter::ProPresenterSong;
use kairo_domain::overlay::{OverlayContentKind, OverlayTheme};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::json::{at, list, num, text};
pub use crate::song::sounds_sung;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("ProPresenter's library could not be read: {0}")]
    Io(#[from] std::io::Error),
    #[error("ProPresenter's library could not be read: {0}")]
    Database(#[from] rusqlite::Error),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// `Library/Name`, which playlists refer to.
    pub path: String,
    pub song: ProPresenterSong,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Stable across imports.
    pub id: String,
    pub name: String,
    pub kind: OverlayContentKind,
    pub theme: OverlayTheme,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongPlaylist {
    pub name: String,
    /// [`Song::path`] of each song, in order.
    pub songs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaPlaylist {
    pub name: String,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimerLength {
    Seconds(f64),
    /// 24-hour `HH:MM`.
    Until(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub id: String,
    pub name: String,
    pub length: TimerLength,
    pub overrun: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub text: String,
}

/// Everything found. A document that cannot be read is left out and counted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub songs: Vec<Song>,
    pub themes: Vec<Theme>,
    /// The design most songs use, and the one most scripture slides use.
    pub lyrics_look: Option<Theme>,
    pub scripture_look: Option<Theme>,
    pub playlists: Vec<SongPlaylist>,
    pub media: Vec<MediaPlaylist>,
    pub timers: Vec<Timer>,
    pub messages: Vec<Message>,
    /// Presentations that are not songs, so they stay behind.
    pub other_presentations: usize,
    pub unreadable: usize,
}

const DATABASE: &str = "DocumentStore/workspace-v1.sqlite3";

/// The workspace ProPresenter used last, or `None` when there is none. A
/// version 22 database comes first: the upgrade leaves the old files behind.
pub fn find_workspace() -> Option<PathBuf> {
    let support = dirs::config_dir()?.join("RenewedVision/ProPresenter");
    database_in(&support.join("Workspaces")).or_else(|| files::find(&support))
}

/// The workspace `folder` is, or the newest one inside it.
pub fn workspace_in(folder: &Path) -> Option<PathBuf> {
    database_in(folder).or_else(|| files::folder_in(folder))
}

fn database_in(folder: &Path) -> Option<PathBuf> {
    if folder.join(DATABASE).is_file() {
        return Some(folder.to_path_buf());
    }
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let changed = std::fs::metadata(entry.path().join(DATABASE))
                .and_then(|m| m.modified())
                .ok()?;
            Some((changed, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

/// Reads the workspace. Blocking: a large library takes seconds.
pub fn read(workspace: &Path) -> Result<Library, Error> {
    let (documents, unreadable) = if workspace.join(DATABASE).is_file() {
        documents(workspace)?
    } else {
        files::documents(workspace)?
    };
    let mut library = assemble(&documents, &Assets::load(workspace));
    library.unreadable = unreadable;
    Ok(library)
}

/// One document: what it is, its path for presentations and themes, whether
/// it is this computer's own part of a shared document, and its contents.
pub(crate) struct Document {
    kind: String,
    path: String,
    root: Value,
}

fn documents(workspace: &Path) -> Result<(Vec<Document>, usize), Error> {
    let copy = tempfile::tempdir()?;
    let database = workspace.join(DATABASE);
    let target = copy.path().join("workspace.sqlite3");
    std::fs::copy(&database, &target)?;
    // Changes ProPresenter has not folded into the main file yet.
    let log = PathBuf::from(format!("{}-wal", database.display()));
    if log.exists() {
        std::fs::copy(log, copy.path().join("workspace.sqlite3-wal"))?;
    }
    let db = Connection::open_with_flags(&target, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut query = db.prepare(
        "SELECT kind, coalesce(core_path, ''), snapshot FROM workspace_streams
         WHERE snapshot IS NOT NULL AND kind IN
           ('Presentation', 'Theme', 'PlaylistLibrary', 'PlaylistMedia', 'Timers', 'Messages')
         ORDER BY kind, core_path, scope",
    )?;
    let rows = query.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    let mut found = Vec::new();
    let mut unreadable = 0;
    for row in rows {
        let (kind, path, snapshot) = row?;
        match decode(&snapshot) {
            Ok(root) => found.push(Document { kind, path, root }),
            Err(error) => {
                tracing::warn!(%kind, %path, %error, "[ProPresenter] unreadable document");
                unreadable += 1;
            }
        }
    }
    Ok((found, unreadable))
}

fn decode(snapshot: &[u8]) -> Result<Value, String> {
    let doc = loro::LoroDoc::new();
    doc.import(snapshot).map_err(|e| e.to_string())?;
    let mut value = serde_json::to_value(doc.get_deep_value()).map_err(|e| e.to_string())?;
    Ok(value["root"].take())
}

/// Media files by ProPresenter's asset id.
#[derive(Default)]
pub(crate) struct Assets(HashMap<String, PathBuf>);

impl Assets {
    fn load(workspace: &Path) -> Self {
        let file = workspace.join("DocumentStore/media-projection-cache-v1.json");
        let cache: Value = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self::from_cache(&cache, workspace)
    }

    fn from_cache(cache: &Value, workspace: &Path) -> Self {
        let mut files = HashMap::new();
        for document in cache["documents"].as_object().into_iter().flatten() {
            for reference in list(at(document.1, "projection.references")) {
                let relative = text(at(
                    reference,
                    "source.File.local_url.relative_file_path.Local.path",
                ));
                // Only files inside the workspace.
                let inside = !relative.is_empty()
                    && Path::new(relative)
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)));
                if inside {
                    files.insert(
                        text(&reference["asset_id"]).to_lowercase(),
                        workspace.join(relative),
                    );
                }
            }
        }
        Self(files)
    }

    /// The file behind a media element, when it is on this computer.
    pub(crate) fn file(&self, media: &Value) -> Option<PathBuf> {
        self.0
            .get(&text(&media["asset_id"]).to_lowercase())
            .cloned()
            // The older files name the file itself.
            .or_else(|| media["file"].as_str().map(PathBuf::from))
            .filter(|path| path.is_file())
    }
}

fn assemble(documents: &[Document], assets: &Assets) -> Library {
    let mut library = Library::default();
    let mut lyric_looks = Looks::default();
    let mut scripture_looks = Looks::default();
    for doc in documents {
        match doc.kind.as_str() {
            "Presentation" => {
                let scripture = doc.root["bible_reference"].is_object();
                if !scripture && let Some(song) = song::read(&doc.root) {
                    if let Some(slide) = song::first_slide(&doc.root) {
                        lyric_looks.add(design::theme(slide, OverlayContentKind::Lyrics, assets));
                    }
                    library.songs.push(Song {
                        path: doc.path.clone(),
                        song,
                    });
                } else {
                    library.other_presentations += 1;
                    if scripture && let Some(slide) = song::first_slide(&doc.root) {
                        scripture_looks.add(design::theme(
                            slide,
                            OverlayContentKind::Scripture,
                            assets,
                        ));
                    }
                }
            }
            "Theme" => library.themes.extend(design::themes(doc, assets)),
            _ => {}
        }
    }
    library.lyrics_look =
        lyric_looks.most_used("lyrics", "ProPresenter lyrics", OverlayContentKind::Lyrics);
    library.scripture_look = scripture_looks.most_used(
        "scripture",
        "ProPresenter scripture",
        OverlayContentKind::Scripture,
    );
    let roots = |kind: &'static str| documents.iter().filter(move |d| d.kind == kind);
    for doc in roots("PlaylistLibrary") {
        for node in list(&doc.root["playlists"]) {
            song_playlists(node, &library.songs, &mut library.playlists);
        }
    }
    for doc in roots("PlaylistMedia") {
        for node in list(&doc.root["playlists"]) {
            media_playlists(node, assets, &mut library.media);
        }
    }
    library.timers = timers(roots("Timers").map(|d| &d.root));
    library.messages = roots("Messages")
        .flat_map(|d| list(&d.root["messages"]))
        .filter_map(|m| {
            let words = without_tokens(text(&m["message_text"]));
            (!words.is_empty()).then(|| Message {
                id: format!("pp-{}", text(&m["uuid"]).to_lowercase()),
                text: words,
            })
        })
        .collect();
    library
}

/// A message without its `${id}` places for timers and names, which Kairo
/// cannot fill in.
fn without_tokens(message: &str) -> String {
    let mut out = String::new();
    let mut rest = message;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        out += rest[..start].trim_end_matches(' ');
        rest = &rest[start + end + 1..];
    }
    (out + rest).trim().to_owned()
}

/// Counts equal designs, keeping the order they were met in.
#[derive(Default)]
struct Looks(Vec<(OverlayTheme, usize)>);

impl Looks {
    fn add(&mut self, theme: Option<OverlayTheme>) {
        let Some(theme) = theme else { return };
        match self.0.iter_mut().find(|(known, _)| *known == theme) {
            Some((_, count)) => *count += 1,
            None => self.0.push((theme, 1)),
        }
    }

    fn most_used(self, id: &str, name: &str, kind: OverlayContentKind) -> Option<Theme> {
        // `rev`: `max_by_key` keeps the last of equals, and the first should win.
        let (theme, _) = self.0.into_iter().rev().max_by_key(|(_, count)| *count)?;
        Some(Theme {
            id: format!("pp-look-{id}"),
            name: name.into(),
            kind,
            theme,
        })
    }
}

/// Playlists sit in groups of any depth; only those with songs are kept.
fn song_playlists(node: &Value, songs: &[Song], out: &mut Vec<SongPlaylist>) {
    let mut held = Vec::new();
    for child in list(&node["children"]) {
        let path = text(at(
            child,
            "meta.Kind.item.ItemType.presentation.document_path.RelativeFilePath.local.path",
        ));
        let path = path.strip_prefix("Libraries/").unwrap_or(path);
        let path = path.strip_suffix(".pro").unwrap_or(path);
        if songs.iter().any(|s| s.path == path) {
            held.push(path.to_owned());
        }
        song_playlists(child, songs, out);
    }
    if !held.is_empty() {
        out.push(SongPlaylist {
            name: text(at(node, "meta.name")).to_owned(),
            songs: held,
        });
    }
}

fn media_playlists(node: &Value, assets: &Assets, out: &mut Vec<MediaPlaylist>) {
    let mut files = Vec::new();
    for child in list(&node["children"]) {
        for action in list(at(child, "meta.Kind.item.ItemType.cue.actions")) {
            files.extend(assets.file(at(action, "ActionTypeData.media.element")));
        }
        media_playlists(child, assets, out);
    }
    if !files.is_empty() {
        out.push(MediaPlaylist {
            name: text(at(node, "meta.name")).to_owned(),
            files,
        });
    }
}

/// Names are shared between computers and lengths are kept on each, so one
/// timer's two halves are joined by id.
fn timers<'a>(roots: impl Iterator<Item = &'a Value>) -> Vec<Timer> {
    type Half = (String, String, Option<(TimerLength, bool)>);
    let mut halves: Vec<Half> = Vec::new();
    for raw in roots.flat_map(|root| list(&root["timers"])) {
        let id = text(&raw["uuid"]).to_lowercase();
        let index = halves.iter().position(|h| h.0 == id).unwrap_or_else(|| {
            halves.push((id, String::new(), None));
            halves.len() - 1
        });
        if !text(&raw["name"]).is_empty() {
            halves[index].1 = text(&raw["name"]).to_owned();
        }
        let length = &raw["configuration"]["TimerType"];
        let overrun = raw["configuration"]["allows_overrun"] == true;
        if let Some(seconds) = num(at(length, "countdown.duration")) {
            halves[index].2 = Some((TimerLength::Seconds(seconds), overrun));
        } else if let Some(seconds) = num(at(length, "countdown_to_time.time_of_day")) {
            // Seconds on a 12-hour clock; period 1 is the afternoon.
            let afternoon = num(at(length, "countdown_to_time.period")) == Some(1.0);
            let mut minutes = (seconds / 60.0) as u32 % (24 * 60);
            if afternoon && minutes < 12 * 60 {
                minutes += 12 * 60;
            }
            let clock = format!("{:02}:{:02}", minutes / 60, minutes % 60);
            halves[index].2 = Some((TimerLength::Until(clock), overrun));
        }
    }
    halves
        .into_iter()
        .filter_map(|(id, name, rest)| {
            let (length, overrun) = rest?;
            Some(Timer {
                id: format!("pp-{id}"),
                name,
                length,
                overrun,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
