//! What the Lyrics page reads and asks for. The application implements
//! [`LyricsBackend`] over its services; tests drive a scripted fake.
//!
//! Electron reached these through `window.api.lyrics`, `setlist`,
//! `libraries`, `songUsage` and `transfer`, and the renderer stores
//! (`useBootstrapStore.lyrics`, `useSetlistStore`, `useLibraries`).

use std::sync::Arc;

use kairo_domain::collections::{LibrariesCommand, LibraryState, SetlistCommand, SetlistState};
use kairo_domain::lyrics::{
    LyricsImportPreview, LyricsImportSource, LyricsOnlinePreview, LyricsOnlineResult,
    LyricsProvider, LyricsSong, LyricsSongSection,
};
use kairo_domain::program::{ProgramTransition, TransitionKind};
use kairo_domain::usage::SongUsageEntry;

/// Everything the page starts from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricsSnapshot {
    /// The library (`useBootstrapStore.lyrics`).
    pub songs: Vec<LyricsSong>,
    /// The song libraries.
    pub libraries: LibraryState,
    /// The setlists ("playlists" on screen).
    pub setlists: SetlistState,
    /// `lyrics.glossColor`, normalised.
    pub gloss_color: String,
    /// The main output's lyrics-theme background, drawn under each card.
    pub card_background: CardBackground,
    /// `presentation.transition`: how slides change on every screen without
    /// a transition of its own.
    pub transition: ProgramTransition,
    /// The screens that show the slides, on or off.
    pub screens: Vec<ScreenTransition>,
    /// Offer the shipped hymnal: neither added nor turned down yet.
    pub offer_hymnal: bool,
    /// The hymnal has not been introduced yet: greet with its dialog first.
    pub greet_hymnal: bool,
}

/// A screen, and how slides change on it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTransition {
    pub id: String,
    pub name: String,
    pub on: bool,
    /// `None`: as on every other screen.
    pub kind: Option<TransitionKind>,
}

/// What a lyric card draws under its lines: the projected lyrics theme's
/// background (an image, else a colour), as the scripture cards do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardBackground {
    /// `0xRRGGBB`.
    pub color: Option<u32>,
    /// A still image's file path.
    pub image: Option<String>,
    /// The background's opacity, 0 to 1.
    pub opacity: f32,
}

/// A push from the core.
#[derive(Clone, Debug, PartialEq)]
pub enum LyricsFeed {
    /// The library as the core holds it (an import elsewhere, a `.kairo`
    /// file, a folder sync). Merged, never replacing edits held here.
    Songs(Vec<LyricsSong>),
    Libraries(LibraryState),
    Setlists(SetlistState),
    /// `lyrics.glossColor` changed.
    GlossColor(String),
    /// The lyrics theme's background changed.
    CardBackground(CardBackground),
    /// `presentation.transition` changed.
    Transition(ProgramTransition),
    /// The screens, or a transition of theirs, changed.
    Screens(Vec<ScreenTransition>),
    /// Whether a lyric slide is what the screens show now.
    OnScreen(bool),
    /// File → Import → Song lyrics (`useImportRequest(['lyrics'])`).
    OpenImport,
}

/// A web hit to fetch or import (`{ provider, url, title, artist }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineSource {
    pub provider: LyricsProvider,
    pub url: String,
    pub title: String,
    pub artist: String,
}

impl OnlineSource {
    pub fn of(result: &LyricsOnlineResult) -> Self {
        Self {
            provider: result.provider,
            url: result.url.clone(),
            title: result.title.clone(),
            artist: result.artist.clone(),
        }
    }
}

/// What a `.kairo` export carries (`exportKairo`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KairoExport {
    /// "Export songs…": the picker, these songs ticked.
    Pick(Vec<String>),
    Songs(Vec<String>),
    Setlist(String),
    Library,
}

/// One request. Each runs off the UI thread and answers once.
#[derive(Clone, Debug, PartialEq)]
pub enum LyricsCall {
    /// `lyrics.search` (full text); answers [`LyricsAnswer::Songs`].
    Search(String),
    /// `lyrics.searchOnline`; answers [`LyricsAnswer::Online`].
    SearchOnline(String),
    /// `lyrics.previewOnline`; answers [`LyricsAnswer::Preview`].
    PreviewOnline(OnlineSource),
    /// `lyrics.import({ type: 'online', ... })`; answers [`LyricsAnswer::Song`].
    ImportOnline(OnlineSource),
    /// `lyrics.toggleFavorite`; answers [`LyricsAnswer::Favorite`].
    ToggleFavorite(String),
    /// `lyrics.delete`, with the setlist and library clean-up.
    Delete(String),
    /// `setlist.command`; answers [`LyricsAnswer::Setlists`].
    Setlist(SetlistCommand),
    /// Imported songs onto a playlist, a new one when `list_id` is `None`;
    /// answers [`LyricsAnswer::Setlists`], a new list first.
    AddToSetlist {
        list_id: Option<String>,
        song_ids: Vec<String>,
    },
    /// `libraries.command` for songs; answers [`LyricsAnswer::Libraries`].
    Libraries(LibrariesCommand),
    /// `songUsage.list(from, to)`; answers [`LyricsAnswer::Usage`].
    UsageList { from: f64, to: f64 },
    /// `songUsage.exportCsv(from, to)`: the save dialog and the file;
    /// answers [`LyricsAnswer::Saved`] (`None` when cancelled).
    UsageExport { from: f64, to: f64 },
    /// `exportKairo(...)`.
    ExportKairo(KairoExport),
    /// `importKairo()`.
    ImportKairo,
    /// `lyrics.pushSlide(songId, slideIndex)`; `next` is the song and slide
    /// that Next would show after it, for the stage screens.
    PushSlide {
        song_id: String,
        index: usize,
        next: Option<(String, usize)>,
    },
    /// Saves `presentation.transition`; [`LyricsFeed::Transition`] follows.
    SetTransition(ProgramTransition),
    /// Saves one transition for every screen, dropping any of their own;
    /// both feeds follow.
    UseOneTransition(TransitionKind),
    /// Saves transitions of their own for these screens, by id;
    /// [`LyricsFeed::Screens`] follows.
    SetScreenTransitions(Vec<(String, TransitionKind)>),
    /// `lyrics.update(id, song)`; answers [`LyricsAnswer::Song`] (an error
    /// when the song no longer exists).
    Update(LyricsSong),
    /// `lyrics.import(source)`; answers [`LyricsAnswer::Song`].
    Import(LyricsImportSource),
    /// Batched `lyrics.import(sources)` in a single transaction; answers
    /// [`LyricsAnswer::ImportBatch`].
    ImportBatch(Vec<LyricsImportSource>),
    /// `lyrics.previewFile(source)`: parsed, not saved, with the library
    /// duplicate; answers [`LyricsAnswer::ImportPreview`].
    PreviewFile(LyricsImportSource),
    /// Batched `lyrics.previewFile(sources)` loading the library once; answers
    /// [`LyricsAnswer::ImportPreviews`].
    PreviewFiles(Vec<LyricsImportSource>),
    /// `lyrics.getSong(id)`; answers [`LyricsAnswer::Song`] (an error when gone).
    GetSong(String),
    /// `lyrics.translateSections`; answers [`LyricsAnswer::Sections`].
    Translate {
        sections: Vec<LyricsSongSection>,
        source_language: String,
        title: String,
        artist: String,
    },
    /// The file picker for song files; answers [`LyricsAnswer::Files`]
    /// (empty when cancelled).
    PickSongFiles,
    /// Reads dropped files; answers [`LyricsAnswer::Files`].
    ReadSongFiles(Vec<std::path::PathBuf>),
    /// Adds the shipped hymnal and its library; answers
    /// [`LyricsAnswer::Hymnal`].
    AddHymnal,
    /// The hymnal's dialog was skipped: the sidebar keeps the offer.
    SkipHymnal,
    /// The hymnal was turned down: stop offering it.
    DismissHymnal,
    /// `window.open(url)` for a web hit whose lyrics cannot be imported.
    OpenUrl(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LyricsAnswer {
    Done,
    Songs(Vec<LyricsSong>),
    Online(Vec<LyricsOnlineResult>),
    Preview(LyricsOnlinePreview),
    Song(LyricsSong),
    Favorite(bool),
    Setlists(SetlistState),
    Libraries(LibraryState),
    Usage(Vec<SongUsageEntry>),
    Saved(Option<String>),
    ImportPreview(LyricsImportPreview),
    ImportPreviews(Vec<Result<LyricsImportPreview, String>>),
    ImportBatch(Vec<Result<LyricsSong, String>>),
    Sections(Vec<LyricsSongSection>),
    Files(Vec<SongFile>),
    Hymnal {
        songs: Vec<LyricsSong>,
        libraries: LibraryState,
        library_id: String,
    },
}

/// A song file read for the import queue (`File` in Electron).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongFile {
    pub name: String,
    /// Stable per file (name, size, modified), so a re-drop replaces it.
    pub key: String,
    /// The raw file bytes; an error when the file could not be read.
    pub content: Result<Vec<u8>, String>,
}

pub type Reply = Box<dyn FnOnce(Result<LyricsAnswer, String>) + Send>;
pub type FeedSink = Arc<dyn Fn(LyricsFeed) + Send + Sync>;
/// Dropping it stops the feed.
pub type Listening = Box<dyn Send>;

pub trait LyricsBackend: Send + Sync + 'static {
    fn snapshot(&self) -> LyricsSnapshot;
    /// Starts pushing to `sink` until the guard drops.
    fn listen(&self, sink: FeedSink) -> Listening;
    fn call(&self, call: LyricsCall, reply: Reply);
    /// Takes the slide off the screens, keeping what plays behind it; answers
    /// once it is done.
    fn clear_slide(&self, reply: Reply) {
        reply(Err("This slide could not be taken off the screens.".into()));
    }
    /// Byte ranges of misspelt words in `text` (the system spell checker);
    /// none where the platform has no checker.
    fn misspelled(&self, _text: &str) -> Vec<std::ops::Range<usize>> {
        Vec::new()
    }
}
