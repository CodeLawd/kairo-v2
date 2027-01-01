//! `Targets::step` over the real Lyrics, Scripture and Slides models, each
//! on a small scripted backend, and the real program state. The program is
//! set by hand to what the screens would show, as the orchestrator does.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use gpui_kit::{AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions, px, size};
use kairo_domain::collections::{SetlistState, SongSetlist};
use kairo_domain::documents::{DocumentPrepareOptions, ProjectionDocument};
use kairo_domain::lyrics::LyricsSong;
use kairo_domain::overlay::OverlayOutput;
use kairo_domain::program::{PresentationSettings, ProgramSlideInfo};
use kairo_domain::scripture::{ScriptureResult, ScriptureVerse, SermonPlan, SermonScriptureItem};
use kairo_orchestrator::clients::{ProgramClient, ScriptureSlideMeta};
use kairo_output::ports::OutputSettings;
use kairo_output::program::ProgramService;
use kairo_remote::{Outcome, OutcomeKind};
use serde_json::{Value, json};
use ui_documents::DocumentsPage;
use ui_documents::backend::{
    DocumentsAnswer, DocumentsBackend, DocumentsCall, DocumentsSnapshot, ImportKind, ImportReply,
    ProgressSink,
};
use ui_lyrics::Lyrics;
use ui_lyrics::backend::{LyricsAnswer, LyricsBackend, LyricsCall, LyricsSnapshot};
use ui_scripture::Scripture;
use ui_scripture::backend::{ScriptureAnswer, ScriptureBackend, ScriptureCall, ScriptureSnapshot};

use super::{Source, Targets};

// ─── Scripted backends: each records its calls and says yes ────────────────

struct Settings;

impl OutputSettings for Settings {
    fn outputs(&self) -> Vec<OverlayOutput> {
        Vec::new()
    }
    fn presentation(&self) -> PresentationSettings {
        PresentationSettings::default()
    }
    fn persist_display_rebinding(&self, _: &str, _: u32, _: u32, _: bool) -> bool {
        false
    }
}

#[derive(Default)]
struct LyricsCore {
    snapshot: LyricsSnapshot,
    pushes: Mutex<Vec<(String, usize)>>,
}

impl LyricsBackend for LyricsCore {
    fn snapshot(&self) -> LyricsSnapshot {
        self.snapshot.clone()
    }
    fn listen(&self, _: ui_lyrics::backend::FeedSink) -> ui_lyrics::backend::Listening {
        Box::new(())
    }
    fn call(&self, call: LyricsCall, reply: ui_lyrics::backend::Reply) {
        let answer = match call {
            LyricsCall::PushSlide { song_id, index, .. } => {
                self.pushes.lock().unwrap().push((song_id, index));
                LyricsAnswer::Done
            }
            LyricsCall::Setlist(_) => LyricsAnswer::Setlists(self.snapshot.setlists.clone()),
            LyricsCall::Search(_) => LyricsAnswer::Songs(Vec::new()),
            _ => LyricsAnswer::Done,
        };
        reply(Ok(answer));
    }
}

#[derive(Default)]
struct ScriptureCore {
    snapshot: ScriptureSnapshot,
    presented: Mutex<Vec<String>>,
}

impl ScriptureBackend for ScriptureCore {
    fn snapshot(&self) -> ScriptureSnapshot {
        self.snapshot.clone()
    }
    fn listen(&self, _: ui_scripture::backend::FeedSink) -> ui_scripture::backend::Listening {
        Box::new(())
    }
    fn call(&self, call: ScriptureCall, reply: ui_scripture::backend::Reply) {
        let answer = match call {
            ScriptureCall::Present(s) => {
                self.presented.lock().unwrap().push(s.reference);
                ScriptureAnswer::Done
            }
            ScriptureCall::SavePlan(p) => ScriptureAnswer::Plan(p),
            ScriptureCall::Search { .. } => ScriptureAnswer::Results(Vec::new()),
            _ => ScriptureAnswer::Done,
        };
        reply(Ok(answer));
    }
    fn save_recent_lookups(&self, _: Value) {}
}

#[derive(Default)]
struct DocumentsCore {
    documents: Vec<ProjectionDocument>,
    pushes: Mutex<Vec<usize>>,
}

impl DocumentsBackend for DocumentsCore {
    fn snapshot(&self) -> DocumentsSnapshot {
        DocumentsSnapshot::default()
    }
    fn listen(&self, _: ui_documents::backend::FeedSink) -> ui_documents::backend::Listening {
        Box::new(())
    }
    fn call(&self, call: DocumentsCall, reply: ui_documents::backend::Reply) {
        let answer = match call {
            DocumentsCall::List => DocumentsAnswer::Documents(self.documents.clone()),
            DocumentsCall::Push { page, .. } => {
                self.pushes.lock().unwrap().push(page);
                DocumentsAnswer::Pushed { applied: true }
            }
            DocumentsCall::Libraries(_) => DocumentsAnswer::Libraries(Default::default()),
            DocumentsCall::Playback { .. } => DocumentsAnswer::Playback(None),
            _ => DocumentsAnswer::Done,
        };
        reply(Ok(answer));
    }
    fn import(
        &self,
        _: Option<ImportKind>,
        _: DocumentPrepareOptions,
        _: Arc<AtomicBool>,
        _: ProgressSink,
        _: ImportReply,
    ) {
    }
    fn read_ui(&self, _: &str) -> Option<Value> {
        None
    }
    fn write_ui(&self, _: &str, _: Value) {}
}

// ─── Fixtures ───────────────────────────────────────────────────────────────

/// Four slides: the verse splits in two, then chorus and bridge.
fn song(id: &str) -> LyricsSong {
    serde_json::from_value(json!({
        "id": id, "title": id, "artist": "",
        "sections": [
            {"type": "verse", "label": "Verse 1", "lines": ["one", "two", "", "three", "four"]},
            {"type": "chorus", "label": "Chorus", "lines": ["sing"]},
            {"type": "bridge", "label": "Bridge", "lines": ["bridge line"]}
        ],
        "createdAt": 1.0, "updatedAt": 1.0,
    }))
    .unwrap()
}

fn verse(n: f64) -> ScriptureVerse {
    serde_json::from_value(
        json!({"book": "John", "chapter": 3.0, "verse": n, "text": format!("John 3:{n} text")}),
    )
    .unwrap()
}

/// A playlist of one item, John 3:16-18: three cards.
fn scripture_snapshot() -> ScriptureSnapshot {
    let result = ScriptureResult {
        reference: "John 3:16-18".into(),
        translation: "KJV".into(),
        verses: vec![verse(16.), verse(17.), verse(18.)],
    };
    let mut snapshot = ScriptureSnapshot {
        translations: vec![serde_json::from_value(json!({"id": "KJV", "name": "KJV Bible", "access": "local", "available": true, "requiresApiKey": false})).unwrap()],
        ..Default::default()
    };
    snapshot.options.default_translation = "KJV".into();
    snapshot.plans = vec![SermonPlan {
        source_text: None,
        id: "p1".into(),
        title: "Plan".into(),
        source_file_name: "Manual".into(),
        items: vec![SermonScriptureItem {
            id: "i1".into(),
            reference: result.reference.clone(),
            translation: result.translation.clone(),
            verses: result.verses.clone(),
            available: true,
            error: None,
            extra: Default::default(),
        }],
        created_at: 1.0,
        updated_at: 1.0,
        extra: Default::default(),
    }];
    snapshot
}

fn deck(pages: usize) -> ProjectionDocument {
    let pages: Vec<String> = (0..pages).map(|i| format!("/docs/d/{i}.png")).collect();
    serde_json::from_value(json!({"id": "d", "name": "Talk", "format": "pdf", "pages": pages}))
        .unwrap()
}

struct Rig {
    targets: Targets,
    program: Arc<ProgramService>,
    lyrics: Entity<Lyrics>,
    lyrics_core: Arc<LyricsCore>,
    scripture: Entity<Scripture>,
    scripture_core: Arc<ScriptureCore>,
    documents: Entity<DocumentsPage>,
    documents_core: Arc<DocumentsCore>,
}

fn rig(cx: &mut TestAppContext) -> Rig {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kairo_ui_kit::init(kairo_ui_kit::Appearance::Dark, cx);
    });
    let lyrics_core = Arc::new(LyricsCore {
        snapshot: LyricsSnapshot {
            songs: vec![song("x"), song("y")],
            setlists: SetlistState {
                lists: vec![SongSetlist {
                    id: "p".into(),
                    name: "Service".into(),
                    song_ids: vec!["x".into(), "y".into()],
                    created_at: 1.0,
                    updated_at: 1.0,
                    extra: Default::default(),
                }],
                active_id: Some("p".into()),
                extra: Default::default(),
            },
            ..Default::default()
        },
        ..Default::default()
    });
    let scripture_core = Arc::new(ScriptureCore {
        snapshot: scripture_snapshot(),
        ..Default::default()
    });
    let documents_core = Arc::new(DocumentsCore {
        documents: vec![deck(3)],
        ..Default::default()
    });
    let lyrics = cx.new(|cx| Lyrics::new(lyrics_core.clone(), cx));
    let scripture = cx.new(|cx| Scripture::new(scripture_core.clone(), cx));
    let slot: Arc<Mutex<Option<Entity<DocumentsPage>>>> = Default::default();
    let out = slot.clone();
    let backend = documents_core.clone();
    cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1280.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let page = cx.new(|cx| DocumentsPage::new(backend, window, cx));
                *out.lock().unwrap() = Some(page.clone());
                page
            },
        )
    })
    .expect("open");
    cx.run_until_parked();
    let documents = slot.lock().unwrap().take().unwrap();
    let program = Arc::new(ProgramService::new(
        Arc::new(Settings),
        kairo_core::Publisher::default(),
        Box::new(|_| {}),
    ));
    let targets = Targets {
        program: program.clone(),
        lyrics: lyrics.downgrade(),
        scripture: scripture.downgrade(),
        documents: documents.downgrade(),
    };
    Rig {
        targets,
        program,
        lyrics,
        lyrics_core,
        scripture,
        scripture_core,
        documents,
        documents_core,
    }
}

impl Rig {
    fn step(&self, cx: &mut TestAppContext, delta: i8) -> OutcomeKind {
        let targets = self.targets.clone();
        let outcome: Outcome = cx.update(|cx| targets.step(delta, cx));
        cx.run_until_parked();
        outcome.outcome
    }

    fn source(&self, cx: &mut TestAppContext) -> Source {
        let targets = self.targets.clone();
        cx.update(|cx| targets.source(cx))
    }

    /// The deck goes live on `page`, as a click in Slides does.
    fn deck_live(&self, cx: &mut TestAppContext, page: usize) {
        self.documents.update(cx, |p, cx| {
            p.open_document("d", cx);
            p.push(page, cx);
        });
        cx.run_until_parked();
        self.program.set_slide_info(
            Some(ProgramSlideInfo {
                reference: format!("Page {}", page + 1),
                text: String::new(),
            }),
            None,
        );
    }

    /// A lyric goes live, as the orchestrator presents it.
    fn lyric_live(&self, cx: &mut TestAppContext, song: &str, slide: usize) {
        let song = song.to_owned();
        self.lyrics.update(cx, |m, cx| {
            m.select_setlist("p".into(), cx);
            m.push_slide(song, slide, cx);
        });
        cx.run_until_parked();
        self.program.set_slide("x".into(), "one\ntwo".into(), None);
    }

    /// The playlist opens and its first verse goes live.
    fn scripture_live(&self, cx: &mut TestAppContext) {
        self.scripture.update(cx, |m, cx| m.open_plan("p1", cx));
        cx.run_until_parked();
        self.scripture.update(cx, |m, cx| m.send(0, cx));
        cx.run_until_parked();
        self.program.set_scripture_slide(
            "John 3:16".into(),
            "John 3:16 text".into(),
            ScriptureSlideMeta {
                book: "John".into(),
                chapter: 3.,
                verse_start: 16.,
                verse_end: 16.,
                translation: "KJV".into(),
                passage_id: "i1".into(),
                passage_index: 0.,
            },
        );
    }

    fn lyric_pushes(&self) -> Vec<(String, usize)> {
        self.lyrics_core.pushes.lock().unwrap().clone()
    }
    fn deck_pushes(&self) -> Vec<usize> {
        self.documents_core.pushes.lock().unwrap().clone()
    }
    fn presented(&self) -> Vec<String> {
        self.scripture_core.presented.lock().unwrap().clone()
    }
}

// ─── The cases in plans/006, Phase 2 ────────────────────────────────────────

#[gpui_kit::test]
fn nothing_live_says_so(cx: &mut TestAppContext) {
    let rig = rig(cx);
    assert_eq!(rig.source(cx), Source::Nothing);
    assert_eq!(rig.step(cx, 1), OutcomeKind::NothingLive);
    assert_eq!(rig.step(cx, -1), OutcomeKind::NothingLive);
}

#[gpui_kit::test]
fn a_live_deck_steps_and_stops_at_both_ends(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.deck_live(cx, 0);
    assert_eq!(rig.source(cx), Source::Document);
    assert_eq!(rig.step(cx, -1), OutcomeKind::AtEnd);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.deck_pushes(), [0, 1, 2]);
    // The last of three pages: nothing changes.
    assert_eq!(rig.step(cx, 1), OutcomeKind::AtEnd);
    assert_eq!(rig.deck_pushes(), [0, 1, 2]);
    assert_eq!(rig.step(cx, -1), OutcomeKind::Applied);
    assert_eq!(rig.deck_pushes(), [0, 1, 2, 1]);
}

#[gpui_kit::test]
fn lyrics_on_air_over_a_live_deck_step_the_lyrics(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.deck_live(cx, 0);
    rig.lyric_live(cx, "x", 0);
    assert_eq!(rig.source(cx), Source::Lyrics);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.lyric_pushes(), [("x".into(), 0), ("x".into(), 1)]);
    assert_eq!(rig.deck_pushes(), [0], "the deck stays where it is");
    // Text cleared: the deck is what steps again.
    rig.program.clear_current();
    assert_eq!(rig.source(cx), Source::Document);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.deck_pushes(), [0, 1]);
    assert_eq!(rig.lyric_pushes().len(), 2);
}

#[gpui_kit::test]
fn the_last_slide_of_a_song_carries_on_into_the_next(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.lyric_live(cx, "x", 3);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.lyric_pushes().last(), Some(&("y".to_string(), 0)));
    // The last slide of the last song: nothing changes.
    rig.lyric_live(cx, "y", 3);
    let before = rig.lyric_pushes().len();
    assert_eq!(rig.step(cx, 1), OutcomeKind::AtEnd);
    assert_eq!(rig.lyric_pushes().len(), before);
}

#[gpui_kit::test]
fn scripture_on_air_over_a_live_deck_steps_the_scripture(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.deck_live(cx, 0);
    rig.scripture_live(cx);
    assert_eq!(rig.source(cx), Source::Scripture);
    assert_eq!(rig.step(cx, -1), OutcomeKind::AtEnd);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.step(cx, 1), OutcomeKind::Applied);
    assert_eq!(rig.presented(), ["John 3:16", "John 3:17", "John 3:18"]);
    // The last verse: nothing changes.
    assert_eq!(rig.step(cx, 1), OutcomeKind::AtEnd);
    assert_eq!(rig.presented().len(), 3);
    assert_eq!(rig.deck_pushes(), [0], "the deck stays where it is");
}

#[gpui_kit::test]
fn a_closed_window_fails_the_step(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.lyric_live(cx, "x", 0);
    let Rig {
        targets,
        program,
        lyrics,
        ..
    } = rig;
    drop(lyrics);
    cx.run_until_parked();
    let outcome = cx.update(|cx| targets.step(1, cx));
    assert_eq!(outcome.outcome, OutcomeKind::Failed);
    drop(program);
}
