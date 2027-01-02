//! UI integration tests for the Lyrics library (prompt 080), driven by a
//! scripted core: the list, search with full-text hits, the web fallback and
//! its preview, favourites, delete, libraries, setlists with drops and
//! picks, the song usage report, the ⌘F finder and the list at 5,000 songs.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions, px,
    size,
};
use kairo_domain::collections::{
    Library, LibraryState, SetlistCommand, SetlistState, SongSetlist, with_song, without_song,
};
use kairo_domain::lyrics::{LyricsOnlinePreview, LyricsOnlineResult, LyricsSong};
use kairo_domain::usage::SongUsageEntry;
use serde_json::json;
use ui_lyrics::backend::{
    FeedSink, KairoExport, Listening, LyricsAnswer, LyricsBackend, LyricsCall, LyricsFeed,
    LyricsSnapshot, Reply,
};
use ui_lyrics::model::PickGesture;
use ui_lyrics::quick_open::{self, QuickOpen};
use ui_lyrics::rows::{Filter, ListFooter, Sort};
use ui_lyrics::view::{ids, song_ids};
use ui_lyrics::{Lyrics, LyricsEvent, LyricsWorkspace};

// ─── The scripted core ──────────────────────────────────────────────────────

type Script = Box<dyn Fn(&LyricsCall) -> Option<Result<LyricsAnswer, String>> + Send>;

#[derive(Default)]
struct State {
    snapshot: LyricsSnapshot,
    setlists: SetlistState,
    next_list: usize,
    calls: Vec<LyricsCall>,
    sink: Option<FeedSink>,
    script: Option<Script>,
    cleared: usize,
}

struct Core(Mutex<State>);

impl Core {
    fn new(snapshot: LyricsSnapshot) -> Arc<Self> {
        Arc::new(Self(Mutex::new(State {
            setlists: snapshot.setlists.clone(),
            snapshot,
            ..Default::default()
        })))
    }
    fn script(
        &self,
        f: impl Fn(&LyricsCall) -> Option<Result<LyricsAnswer, String>> + Send + 'static,
    ) {
        self.0.lock().unwrap().script = Some(Box::new(f));
    }
    fn push(&self, feed: LyricsFeed) {
        let sink = self.0.lock().unwrap().sink.clone().expect("listening");
        sink(feed);
    }
    fn calls(&self) -> Vec<LyricsCall> {
        self.0.lock().unwrap().calls.clone()
    }
    fn count(&self, f: impl Fn(&LyricsCall) -> bool) -> usize {
        self.calls().iter().filter(|c| f(c)).count()
    }
}

/// A small setlist reducer, as `SetlistService::apply` behaves.
fn reduce(state: &mut State, command: &SetlistCommand) -> SetlistState {
    let lists = &mut state.setlists.lists;
    let target = |lists: &[SongSetlist], id: &Option<String>, active: &Option<String>| {
        let id = id.clone().or(active.clone());
        id.and_then(|id| lists.iter().position(|l| l.id == id))
    };
    match command {
        SetlistCommand::Create { name } => {
            state.next_list += 1;
            let id = format!("l{}", state.next_list);
            lists.insert(0, list(&id, name, &[]));
            state.setlists.active_id = Some(id);
        }
        SetlistCommand::Rename { list_id, name } => {
            if let Some(l) = lists.iter_mut().find(|l| &l.id == list_id) {
                l.name = name.trim().into();
            }
        }
        SetlistCommand::Delete { list_id } => {
            lists.retain(|l| &l.id != list_id);
            if state.setlists.active_id.as_ref() == Some(list_id) {
                state.setlists.active_id = lists.first().map(|l| l.id.clone());
            }
        }
        SetlistCommand::Add {
            song_id,
            index,
            list_id,
        } => {
            if let Some(i) = target(lists, list_id, &state.setlists.active_id) {
                lists[i].song_ids = with_song(&lists[i].song_ids, song_id, *index);
            }
        }
        SetlistCommand::RemoveSong { song_id, list_id } => {
            if let Some(i) = target(lists, list_id, &state.setlists.active_id) {
                lists[i].song_ids = without_song(&lists[i].song_ids, song_id);
            }
        }
        _ => {}
    }
    state.setlists.clone()
}

impl LyricsBackend for Core {
    fn snapshot(&self) -> LyricsSnapshot {
        self.0.lock().unwrap().snapshot.clone()
    }
    fn listen(&self, sink: FeedSink) -> Listening {
        self.0.lock().unwrap().sink = Some(sink);
        Box::new(())
    }
    fn clear_slide(&self, reply: Reply) {
        self.0.lock().unwrap().cleared += 1;
        reply(Ok(LyricsAnswer::Done));
    }
    fn call(&self, call: LyricsCall, reply: Reply) {
        let mut state = self.0.lock().unwrap();
        state.calls.push(call.clone());
        let scripted = state.script.as_ref().and_then(|s| s(&call));
        let answer = scripted.unwrap_or_else(|| {
            Ok(match &call {
                LyricsCall::Search(_) => LyricsAnswer::Songs(Vec::new()),
                LyricsCall::SearchOnline(_) => LyricsAnswer::Online(Vec::new()),
                LyricsCall::ToggleFavorite(_) => LyricsAnswer::Favorite(true),
                LyricsCall::Setlist(command) => LyricsAnswer::Setlists(reduce(&mut state, command)),
                LyricsCall::Libraries(_) => {
                    LyricsAnswer::Libraries(state.snapshot.libraries.clone())
                }
                LyricsCall::UsageList { .. } => LyricsAnswer::Usage(Vec::new()),
                LyricsCall::Update(song) => LyricsAnswer::Song(song.clone()),
                _ => LyricsAnswer::Done,
            })
        });
        drop(state);
        reply(answer);
    }
}

// ─── Fixtures ───────────────────────────────────────────────────────────────

fn song(id: &str, title: &str, artist: &str, at: f64) -> LyricsSong {
    serde_json::from_value(json!({
        "id": id, "title": title, "artist": artist,
        "sections": [
            {"type": "verse", "label": "Verse 1", "lines": [format!("{title} first line"), "Second line"]},
            {"type": "chorus", "label": "Chorus", "lines": ["Hallelujah"]}
        ],
        "createdAt": at, "updatedAt": at,
    }))
    .unwrap()
}

fn list(id: &str, name: &str, songs: &[&str]) -> SongSetlist {
    SongSetlist {
        id: id.into(),
        name: name.into(),
        song_ids: songs.iter().map(|s| s.to_string()).collect(),
        created_at: 1.0,
        updated_at: 1.0,
        extra: Default::default(),
    }
}

fn hit(
    id: &str,
    title: &str,
    existing: Option<&str>,
    available: Option<bool>,
) -> LyricsOnlineResult {
    LyricsOnlineResult {
        lyrics_available: available,
        id: id.into(),
        provider: kairo_domain::lyrics::LyricsProvider::Lrclib,
        title: title.into(),
        artist: "Web Artist".into(),
        url: format!("https://example.test/{id}"),
        album: None,
        release_year: Some("2020".into()),
        snippet: Some("a line from the web".into()),
        existing_song_id: existing.map(str::to_owned),
    }
}

fn preview(title: &str) -> LyricsOnlinePreview {
    serde_json::from_value(json!({
        "review": {"status": "reviewed", "removedLines": 1.0},
        "title": title, "artist": "Web Artist", "provider": "lrclib", "url": "https://example.test/x",
        "sections": [{"type": "verse", "label": "Verse 1", "lines": ["From the web"]}]
    }))
    .unwrap()
}

fn base() -> LyricsSnapshot {
    LyricsSnapshot {
        songs: vec![
            song("c", "Cornerstone", "Hillsong", 3.0),
            song("a", "Amazing Grace", "John Newton", 1.0),
            song("b", "Blessed Be Your Name", "Matt Redman", 2.0),
        ],
        ..Default::default()
    }
}

fn library(id: &str, name: &str) -> Library {
    Library {
        id: id.into(),
        name: name.into(),
        created_at: 1.0,
        updated_at: 1.0,
        extra: Default::default(),
    }
}

// ─── Harness ────────────────────────────────────────────────────────────────

struct Opened {
    handle: AnyWindowHandle,
    page: Entity<LyricsWorkspace>,
    model: Entity<Lyrics>,
    events: Arc<Mutex<Vec<LyricsEvent>>>,
}

fn open(cx: &mut TestAppContext, core: Arc<Core>) -> Opened {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kairo_ui_kit::init(kairo_ui_kit::Appearance::Dark, cx);
    });
    let slot: Arc<Mutex<Option<Entity<LyricsWorkspace>>>> = Default::default();
    let out = slot.clone();
    let handle = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(1200.), px(760.)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let page = cx.new(|cx| LyricsWorkspace::new(core, window, cx));
                    *out.lock().unwrap() = Some(page.clone());
                    page
                },
            )
        })
        .expect("open")
        .0;
    let page = slot.lock().unwrap().take().unwrap();
    let model = cx.read(|cx| page.read(cx).model().clone());
    let events: Arc<Mutex<Vec<LyricsEvent>>> = Default::default();
    let seen = events.clone();
    cx.update(|cx| {
        cx.subscribe(&model, move |_, e: &LyricsEvent, _| {
            seen.lock().unwrap().push(e.clone())
        })
        .detach()
    });
    let opened = Opened {
        handle,
        page,
        model,
        events,
    };
    draw(cx, &opened);
    opened
}

fn draw(cx: &mut TestAppContext, opened: &Opened) {
    cx.run_until_parked();
    cx.update_window(opened.handle, |_, window, cx| {
        window.render_frame(cx);
        kairo_ui_kit::a11y_audit::check(window);
    })
    .unwrap();
    cx.run_until_parked();
}

fn exists(cx: &mut TestAppContext, opened: &Opened, id: &str) -> bool {
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    cx.update_window(opened.handle, move |_, window, _| {
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, opened: &Opened, id: &str) {
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    cx.update_window(opened.handle, move |_, window, cx| window.click(id, cx))
        .unwrap();
    draw(cx, opened);
}

/// Opens a menu and takes its `nth` item, from 1.
fn choose(cx: &mut TestAppContext, opened: &Opened, id: &str, nth: usize) {
    click(cx, opened, id);
    for _ in 0..nth {
        press(cx, opened, "down");
    }
    press(cx, opened, "enter");
}

/// Hovers a row so its hover-only buttons show, then clicks one.
fn hover_click(cx: &mut TestAppContext, opened: &Opened, row: &str, id: &str) {
    let row: &'static str = Box::leak(row.to_owned().into_boxed_str());
    cx.update_window(opened.handle, move |_, window, cx| window.hover(row, cx))
        .unwrap();
    draw(cx, opened);
    click(cx, opened, id);
}

fn press(cx: &mut TestAppContext, opened: &Opened, key: &'static str) {
    cx.update_window(opened.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    draw(cx, opened);
}

fn read<R>(cx: &mut TestAppContext, opened: &Opened, f: impl FnOnce(&Lyrics) -> R) -> R {
    cx.read(|cx| f(opened.model.read(cx)))
}

fn act(
    cx: &mut TestAppContext,
    opened: &Opened,
    f: impl FnOnce(&mut Lyrics, &mut gpui_kit::Context<Lyrics>),
) {
    cx.update(|cx| opened.model.update(cx, f));
    draw(cx, opened);
}

fn titles(cx: &mut TestAppContext, opened: &Opened) -> Vec<String> {
    read(cx, opened, |m| {
        m.shown()
            .iter()
            .map(|&i| m.songs()[i].title.clone())
            .collect()
    })
}

fn query(cx: &mut TestAppContext, opened: &Opened, q: &str) {
    let q = q.to_owned();
    act(cx, opened, |m, cx| m.set_query(q, cx));
}

/// Lets the 180 ms full-text debounce run.
fn after_debounce(cx: &mut TestAppContext, opened: &Opened) {
    cx.executor().advance_clock(Duration::from_millis(200));
    draw(cx, opened);
}

fn focus_list(cx: &mut TestAppContext, opened: &Opened) {
    let page = opened.page.clone();
    cx.update_window(opened.handle, move |_, window, cx| {
        let handle = page.read(cx).list_focus().clone();
        handle.focus(window, cx);
    })
    .unwrap();
}

fn open_finder(cx: &mut TestAppContext, opened: &Opened) -> Entity<QuickOpen> {
    let page = opened.page.clone();
    cx.update_window(opened.handle, move |_, window, cx| {
        page.update(cx, |p, cx| p.open_quick_open(window, cx))
    })
    .unwrap();
    draw(cx, opened);
    cx.read(|cx| opened.page.read(cx).quick_open().cloned().expect("open"))
}

// ─── The list ───────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn the_list_shows_the_library_a_to_z_with_the_empty_pane(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    assert_eq!(
        titles(cx, &opened),
        ["Amazing Grace", "Blessed Be Your Name", "Cornerstone"]
    );
    assert!(exists(cx, &opened, ids::EMPTY));
    assert!(exists(cx, &opened, ids::NEW_SONG));
    assert!(exists(cx, &opened, &ids::song(2)));
    assert!(!exists(cx, &opened, ids::NO_SONGS));
    assert!(
        !exists(cx, &opened, ids::PLAYLISTS),
        "no setlists: section hidden"
    );
}

#[gpui_kit::test]
fn an_empty_library_says_no_songs_yet(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(LyricsSnapshot::default()));
    assert!(exists(cx, &opened, ids::NO_SONGS));
    assert_eq!(read(cx, &opened, |m| m.footer()), ListFooter::NoSongs);
}

#[gpui_kit::test]
fn clicking_and_arrow_keys_select_songs(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    click(cx, &opened, &ids::song(1));
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("b".into())
    );
    assert!(exists(cx, &opened, ids::SONG));
    focus_list(cx, &opened);
    press(cx, &opened, "down");
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("c".into())
    );
    press(cx, &opened, "down");
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("c".into())
    );
    press(cx, &opened, "up");
    press(cx, &opened, "up");
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("a".into())
    );
}

#[gpui_kit::test]
fn sort_orders_follow_the_menu(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    act(cx, &opened, |m, cx| m.set_sort(Sort::Added, cx));
    assert_eq!(
        titles(cx, &opened),
        ["Cornerstone", "Blessed Be Your Name", "Amazing Grace"]
    );
    act(cx, &opened, |m, cx| m.set_sort(Sort::Artist, cx));
    assert_eq!(
        titles(cx, &opened),
        ["Cornerstone", "Amazing Grace", "Blessed Be Your Name"]
    );
}

#[gpui_kit::test]
fn the_star_toggles_a_favourite_and_favorites_narrows(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    hover_click(cx, &opened, &ids::song(0), &ids::favorite(0));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::ToggleFavorite(id) if id == "a")),
        1
    );
    assert_eq!(read(cx, &opened, |m| m.favorite_count()), 1);
    click(cx, &opened, ids::FAVORITES);
    assert_eq!(read(cx, &opened, |m| m.filter()), Filter::Favorites);
    assert_eq!(titles(cx, &opened), ["Amazing Grace"]);
}

#[gpui_kit::test]
fn a_rejected_favourite_shows_the_error(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| {
        matches!(c, LyricsCall::ToggleFavorite(_)).then(|| Err("Error: disk full".into()))
    });
    let opened = open(cx, core);
    hover_click(cx, &opened, &ids::song(0), &ids::favorite(0));
    assert_eq!(
        read(cx, &opened, |m| m.error().map(str::to_owned)),
        Some("disk full".into())
    );
    assert!(exists(cx, &opened, ids::ERROR));
}

#[gpui_kit::test]
fn a_new_song_arrives_from_the_core_and_newer_copies_win(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let mut newer = song("a", "Amazing Grace (My Chains)", "Tomlin", 9.0);
    newer.updated_at = 9.0;
    let mut older = song("b", "Old copy", "", 0.0);
    older.updated_at = 0.0;
    core.push(LyricsFeed::Songs(vec![
        newer,
        older,
        song("d", "Doxology", "", 4.0),
    ]));
    draw(cx, &opened);
    assert_eq!(
        titles(cx, &opened),
        [
            "Amazing Grace (My Chains)",
            "Blessed Be Your Name",
            "Cornerstone",
            "Doxology"
        ]
    );
    // "All songs" counts it too, though no library changed.
    let all = opened
        .page
        .read_with(cx, |p, cx| p.library().read(cx).default_count());
    assert_eq!(all, 4);
}

// ─── Search ─────────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn the_filter_matches_locally_then_adds_full_text_hits(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::Search(q) if q == "hallelujah" => Some(Ok(LyricsAnswer::Songs(vec![song(
            "c",
            "Cornerstone",
            "",
            3.0,
        )]))),
        _ => None,
    });
    let opened = open(cx, core.clone());
    query(cx, &opened, "redman");
    assert_eq!(titles(cx, &opened), ["Blessed Be Your Name"]);
    query(cx, &opened, "hallelujah");
    assert!(titles(cx, &opened).is_empty());
    assert!(exists(cx, &opened, ids::SEARCHING));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::Search(_))),
        0,
        "debounced"
    );
    after_debounce(cx, &opened);
    assert_eq!(titles(cx, &opened), ["Cornerstone"]);
    assert_eq!(
        read(cx, &opened, |m| m.footer()),
        ListFooter::SearchOnlineForMore
    );
    // One character: no full-text search at all.
    // "redman" was replaced before its debounce ran; one character never searches.
    query(cx, &opened, "x");
    after_debounce(cx, &opened);
    assert_eq!(core.count(|c| matches!(c, LyricsCall::Search(_))), 1);
}

#[gpui_kit::test]
fn search_results_fill_the_list_from_the_top(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(many(100)));
    let drawn = |cx: &mut TestAppContext| {
        (0..100)
            .filter(|&i| exists(cx, &opened, &ids::song(i)))
            .count()
    };
    let all = drawn(cx);
    act(cx, &opened, |m, cx| m.select_song("s00098".into(), cx));
    focus_list(cx, &opened);
    press(cx, &opened, "down");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, &ids::song(0)), "scrolled to the end");
    query(cx, &opened, "song");
    draw(cx, &opened);
    assert!(
        exists(cx, &opened, &ids::song(0)),
        "a search starts at the top"
    );
    // Only the "Search online for more" line takes room from the songs.
    assert!(drawn(cx) + 2 >= all, "{} of {all} rows", drawn(cx));
    assert!(exists(cx, &opened, ids::SEARCH_ONLINE));
}

#[gpui_kit::test]
fn a_stale_full_text_answer_is_ignored(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::Search(_) => Some(Ok(LyricsAnswer::Songs(vec![song(
            "c",
            "Cornerstone",
            "",
            3.0,
        )]))),
        _ => None,
    });
    let opened = open(cx, core.clone());
    query(cx, &opened, "zz");
    cx.executor().advance_clock(Duration::from_millis(100));
    query(cx, &opened, "zzz");
    after_debounce(cx, &opened);
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::Search(_))),
        1,
        "first was cancelled"
    );
    assert_eq!(titles(cx, &opened), ["Cornerstone"]);
}

#[gpui_kit::test]
fn a_failed_full_text_search_keeps_local_matches(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| matches!(c, LyricsCall::Search(_)).then(|| Err("index busy".into())));
    let opened = open(cx, core);
    query(cx, &opened, "grace");
    after_debounce(cx, &opened);
    assert_eq!(titles(cx, &opened), ["Amazing Grace"]);
    assert!(!read(cx, &opened, |m| m.fts_searching()));
}

#[gpui_kit::test]
fn no_matches_offers_the_web_only_from_three_characters(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    query(cx, &opened, "zq");
    after_debounce(cx, &opened);
    assert!(exists(cx, &opened, ids::NO_MATCH));
    assert!(!exists(cx, &opened, ids::SEARCH_ONLINE));
    query(cx, &opened, "zqx");
    after_debounce(cx, &opened);
    assert!(exists(cx, &opened, ids::SEARCH_ONLINE));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::SearchOnline(_))),
        0,
        "never automatic"
    );
    click(cx, &opened, ids::SEARCH_ONLINE);
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::SearchOnline(q) if q == "zqx")),
        1
    );
    assert!(exists(cx, &opened, ids::WEB_EMPTY));
}

#[gpui_kit::test]
fn a_failed_web_search_shows_its_error_and_a_new_query_resets(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| {
        matches!(c, LyricsCall::SearchOnline(_)).then(|| {
            Err("Error invoking remote method 'lyrics:searchOnline': Error: timeout".into())
        })
    });
    let opened = open(cx, core);
    query(cx, &opened, "zion");
    act(cx, &opened, |m, cx| m.search_online(cx));
    assert!(exists(cx, &opened, ids::WEB_ERROR));
    query(cx, &opened, "zions");
    assert!(!read(cx, &opened, |m| m.online().requested));
    assert!(!exists(cx, &opened, ids::WEB));
}

fn web_core() -> Arc<Core> {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::SearchOnline(_) => Some(Ok(LyricsAnswer::Online(vec![
            hit("w1", "Way Maker", None, None),
            hit("w2", "Amazing Grace", Some("a"), None),
            hit("w3", "Blocked Song", None, Some(false)),
        ]))),
        LyricsCall::PreviewOnline(s) if s.title == "Way Maker" => {
            Some(Ok(LyricsAnswer::Preview(preview("Way Maker"))))
        }
        LyricsCall::ImportOnline(s) => {
            Some(Ok(LyricsAnswer::Song(song("w", &s.title, "Sinach", 10.0))))
        }
        _ => None,
    });
    core
}

#[gpui_kit::test]
fn a_web_hit_previews_once_and_imports_into_the_library(cx: &mut TestAppContext) {
    let core = web_core();
    let opened = open(cx, core.clone());
    query(cx, &opened, "way maker");
    act(cx, &opened, |m, cx| m.search_online(cx));
    click(cx, &opened, &ids::web(0));
    assert!(exists(cx, &opened, ids::PREVIEW));
    assert!(read(cx, &opened, |m| m
        .web_preview()
        .unwrap()
        .data
        .is_some()));
    // Back to it: from the cache.
    click(cx, &opened, &ids::web(1));
    click(cx, &opened, &ids::web(0));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::PreviewOnline(s) if s.title == "Way Maker")),
        1
    );
    click(cx, &opened, ids::PREVIEW_IMPORT);
    assert_eq!(core.count(|c| matches!(c, LyricsCall::ImportOnline(_))), 1);
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("w".into())
    );
    assert_eq!(read(cx, &opened, |m| m.query().to_owned()), "");
    assert!(exists(cx, &opened, ids::SONG));
    assert!(!exists(cx, &opened, ids::PREVIEW));
}

#[gpui_kit::test]
fn a_failed_preview_says_why_and_import_stays_off(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::SearchOnline(_) => Some(Ok(LyricsAnswer::Online(vec![hit(
            "w1", "Gone", None, None,
        )]))),
        LyricsCall::PreviewOnline(_) => Some(Err("Request failed with status code 404".into())),
        _ => None,
    });
    let opened = open(cx, core);
    query(cx, &opened, "gone");
    act(cx, &opened, |m, cx| m.search_online(cx));
    click(cx, &opened, &ids::web(0));
    assert_eq!(
        read(cx, &opened, |m| m.web_preview().unwrap().error.clone()),
        Some("Lyrics weren't found for this result.".into())
    );
}

#[gpui_kit::test]
fn an_unavailable_hit_is_not_fetched_and_opens_its_source(cx: &mut TestAppContext) {
    let core = web_core();
    let opened = open(cx, core.clone());
    query(cx, &opened, "blocked");
    act(cx, &opened, |m, cx| m.search_online(cx));
    click(cx, &opened, &ids::web(2));
    assert_eq!(core.count(|c| matches!(c, LyricsCall::PreviewOnline(_))), 0);
    click(cx, &opened, ids::PREVIEW_IMPORT);
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::OpenUrl(u) if u.ends_with("/w3"))),
        1
    );
    assert_eq!(core.count(|c| matches!(c, LyricsCall::ImportOnline(_))), 0);
}

#[gpui_kit::test]
fn in_library_opens_the_local_copy(cx: &mut TestAppContext) {
    let core = web_core();
    let opened = open(cx, core.clone());
    query(cx, &opened, "amazing");
    act(cx, &opened, |m, cx| m.search_online(cx));
    click(cx, &opened, &ids::web_action(1));
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("a".into())
    );
    assert_eq!(core.count(|c| matches!(c, LyricsCall::ImportOnline(_))), 0);
}

#[gpui_kit::test]
fn a_failed_import_is_reported_in_the_web_section(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::SearchOnline(_) => {
            Some(Ok(LyricsAnswer::Online(vec![hit("w1", "Way", None, None)])))
        }
        LyricsCall::ImportOnline(_) => Some(Err("socket hang up".into())),
        _ => None,
    });
    let opened = open(cx, core);
    query(cx, &opened, "way");
    act(cx, &opened, |m, cx| m.search_online(cx));
    click(cx, &opened, &ids::web_action(0));
    assert_eq!(
        read(cx, &opened, |m| m.online().error.clone()),
        Some("Couldn't reach the lyrics source.".into())
    );
    assert!(read(cx, &opened, |m| m.importing_online().is_none()));
}

// ─── Delete ─────────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn deleting_the_selected_song_clears_the_pane(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    click(cx, &opened, &ids::song(0));
    act(cx, &opened, |m, cx| m.ask_delete("a".into(), cx));
    assert_eq!(
        read(cx, &opened, |m| m.delete_target().map(|s| s.title.clone())),
        Some("Amazing Grace".into())
    );
    act(cx, &opened, |m, cx| m.confirm_delete(cx));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::Delete(id) if id == "a")),
        1
    );
    assert_eq!(titles(cx, &opened).len(), 2);
    assert!(read(cx, &opened, |m| m.selected_id().is_none()));
    assert!(exists(cx, &opened, ids::EMPTY));
}

#[gpui_kit::test]
fn a_cancelled_or_failed_delete_keeps_the_song(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| matches!(c, LyricsCall::Delete(_)).then(|| Err("locked".into())));
    let opened = open(cx, core);
    act(cx, &opened, |m, cx| m.ask_delete("a".into(), cx));
    act(cx, &opened, |m, cx| m.cancel_delete(cx));
    assert!(read(cx, &opened, |m| m.delete_target().is_none()));
    act(cx, &opened, |m, cx| m.ask_delete("a".into(), cx));
    act(cx, &opened, |m, cx| m.confirm_delete(cx));
    assert_eq!(titles(cx, &opened).len(), 3);
    assert_eq!(
        read(cx, &opened, |m| m.error().map(str::to_owned)),
        Some("locked".into())
    );
}

// ─── Libraries ──────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn a_library_narrows_the_list_and_favorites_hold_every_library(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.songs[1].is_favorite = Some(true);
    let outside = snapshot.songs.iter_mut().find(|s| s.id == "c").unwrap();
    outside.is_favorite = Some(true);
    snapshot.libraries = LibraryState {
        libraries: vec![library("x", "Christmas")],
        assignments: [("a".to_string(), "x".to_string()), ("b".into(), "x".into())].into(),
        extra: Default::default(),
    };
    let sunday = list("s1", "Sunday", &["c", "a", "gone"]);
    snapshot.setlists.lists = vec![sunday.clone()];
    let opened = open(cx, Core::new(snapshot));
    act(cx, &opened, |m, cx| m.select_library("x".into(), cx));
    assert_eq!(
        titles(cx, &opened),
        ["Amazing Grace", "Blessed Be Your Name"]
    );
    act(cx, &opened, |m, cx| m.select_filter(Filter::Favorites, cx));
    assert_eq!(titles(cx, &opened), ["Amazing Grace", "Cornerstone"]);
    assert_eq!(read(cx, &opened, |m| m.favorite_count()), 2);
    // A playlist too, whichever library was open; a deleted song is not counted.
    act(cx, &opened, |m, cx| m.select_library("x".into(), cx));
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    assert_eq!(titles(cx, &opened), ["Cornerstone", "Amazing Grace"]);
    assert_eq!(read(cx, &opened, |m| m.setlist_count(&sunday)), 2);
    act(cx, &opened, |m, cx| m.set_query("corner".into(), cx));
    assert_eq!(
        read(cx, &opened, |m| (m.shown().len(), m.unsearched_count())),
        (1, 2)
    );
    assert_eq!(
        read(cx, &opened, |m| m.library_counts().get("x").copied()),
        Some(2)
    );
}

// ─── Setlists ───────────────────────────────────────────────────────────────

fn setlist_snapshot() -> LyricsSnapshot {
    let mut s = base();
    s.setlists = SetlistState {
        lists: vec![list("s1", "Sunday", &["c", "a"]), list("s2", "Youth", &[])],
        active_id: Some("s1".into()),
        extra: Default::default(),
    };
    s
}

#[gpui_kit::test]
fn a_setlist_shows_its_order_and_lands_on_its_first_song(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(setlist_snapshot()));
    assert!(exists(cx, &opened, ids::PLAYLISTS));
    click(cx, &opened, &ids::playlist("s1"));
    assert_eq!(titles(cx, &opened), ["Cornerstone", "Amazing Grace"]);
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("c".into())
    );
    // Searching within keeps the order.
    query(cx, &opened, "o");
    assert_eq!(titles(cx, &opened), ["Cornerstone", "Amazing Grace"]);
    query(cx, &opened, "grace");
    assert_eq!(titles(cx, &opened), ["Amazing Grace"]);
}

#[gpui_kit::test]
fn opening_a_playlist_drops_a_library_filter_so_every_song_shows(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(setlist_snapshot()));
    query(cx, &opened, "grace");
    assert_eq!(titles(cx, &opened), ["Amazing Grace"]);
    click(cx, &opened, &ids::playlist("s1"));
    assert_eq!(titles(cx, &opened), ["Cornerstone", "Amazing Grace"]);
    assert_eq!(read(cx, &opened, |m| m.query().to_owned()), "");
}

#[gpui_kit::test]
fn new_playlist_creates_shows_and_renames_it(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.create_setlist(cx));
    assert_eq!(
        read(cx, &opened, |m| m.viewing_setlist_id().map(str::to_owned)),
        Some("l1".into())
    );
    assert_eq!(
        read(cx, &opened, |m| m.renaming_setlist().map(str::to_owned)),
        Some("l1".into())
    );
    assert!(exists(cx, &opened, ids::PLAYLIST_RENAME));
    // Empty or unchanged names send nothing.
    act(cx, &opened, |m, cx| m.commit_rename_setlist("   ", cx));
    act(cx, &opened, |m, cx| m.begin_rename_setlist("l1".into(), cx));
    act(cx, &opened, |m, cx| {
        m.commit_rename_setlist("Sunday service", cx)
    });
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::Setlist(SetlistCommand::Rename { .. }))),
        0
    );
    act(cx, &opened, |m, cx| m.begin_rename_setlist("l1".into(), cx));
    act(cx, &opened, |m, cx| m.commit_rename_setlist("Easter", cx));
    assert_eq!(
        read(cx, &opened, |m| m.setlists().lists[0].name.clone()),
        "Easter"
    );
}

#[gpui_kit::test]
fn escape_cancels_a_rename(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(setlist_snapshot()));
    act(cx, &opened, |m, cx| m.begin_rename_setlist("s1".into(), cx));
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.renaming_setlist().is_none()));
}

#[gpui_kit::test]
fn dropping_a_song_on_a_setlist_adds_it_once(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| {
        m.drop_on_setlist("s2".into(), "b".into(), cx)
    });
    assert_eq!(
        read(cx, &opened, |m| m.setlists().lists[1].song_ids.clone()),
        ["b"]
    );
    assert_eq!(
        read(cx, &opened, |m| m.landed_setlist().map(str::to_owned)),
        Some("s2".into())
    );
    cx.executor().advance_clock(Duration::from_millis(1300));
    draw(cx, &opened);
    assert!(read(cx, &opened, |m| m.landed_setlist().is_none()));
    act(cx, &opened, |m, cx| {
        m.drop_on_setlist("s2".into(), "b".into(), cx)
    });
    let events = opened.events.lock().unwrap().clone();
    assert!(events.contains(&LyricsEvent::Notify(
        "Added “Blessed Be Your Name” to Youth".into()
    )));
    assert!(events.contains(&LyricsEvent::Notify(
        "“Blessed Be Your Name” is already on Youth".into()
    )));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::Setlist(SetlistCommand::Add { .. }))),
        1
    );
}

#[gpui_kit::test]
fn a_drop_on_the_section_starts_a_playlist_when_there_is_none(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.drop_on_setlists("a".into(), cx));
    let lists = read(cx, &opened, |m| m.setlists().lists.clone());
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].name, "Sunday service");
    assert_eq!(lists[0].song_ids, ["a"]);
}

#[gpui_kit::test]
fn dropping_inside_the_setlist_on_screen_inserts_at_the_gap(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    act(cx, &opened, |m, cx| m.drop_into_setlist("b".into(), 1, cx));
    assert_eq!(
        titles(cx, &opened),
        ["Cornerstone", "Blessed Be Your Name", "Amazing Grace"]
    );
    // Moving "c" to the end discounts its own slot.
    act(cx, &opened, |m, cx| m.drop_into_setlist("c".into(), 3, cx));
    assert_eq!(
        titles(cx, &opened),
        ["Blessed Be Your Name", "Amazing Grace", "Cornerstone"]
    );
    // A drop where it already is sends nothing.
    let before = core.calls().len();
    act(cx, &opened, |m, cx| m.drop_into_setlist("c".into(), 2, cx));
    assert_eq!(core.calls().len(), before);
}

#[gpui_kit::test]
fn picks_select_all_and_remove_from_the_setlist(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(setlist_snapshot()));
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    act(cx, &opened, |m, cx| {
        m.pick_song("c".into(), PickGesture::Toggle, cx)
    });
    act(cx, &opened, |m, cx| {
        m.pick_song("a".into(), PickGesture::Range, cx)
    });
    assert_eq!(read(cx, &opened, |m| m.picks().len()), 2);
    assert!(exists(cx, &opened, ids::PICKED_REMOVE));
    press(cx, &opened, "escape");
    focus_list(cx, &opened);
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.picks().is_empty()));
    press(cx, &opened, "cmd-a");
    assert_eq!(read(cx, &opened, |m| m.picked_ids()), ["c", "a"]);
    act(cx, &opened, |m, cx| m.remove_picked(cx));
    assert!(titles(cx, &opened).is_empty());
    assert!(read(cx, &opened, |m| m.picks().is_empty()));
}

#[gpui_kit::test]
fn the_row_cross_removes_one_song(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    hover_click(cx, &opened, &ids::song(0), &ids::remove(0));
    assert_eq!(titles(cx, &opened), ["Amazing Grace"]);
}

#[gpui_kit::test]
fn a_setlist_deleted_elsewhere_falls_back_to_the_library(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    core.push(LyricsFeed::Setlists(SetlistState {
        lists: vec![list("s2", "Youth", &[])],
        active_id: Some("s2".into()),
        extra: Default::default(),
    }));
    draw(cx, &opened);
    assert!(read(cx, &opened, |m| m.viewing_setlist_id().is_none()));
    assert_eq!(titles(cx, &opened).len(), 3);
}

#[gpui_kit::test]
fn a_failed_setlist_command_shows_in_the_rail(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    core.script(|c| {
        matches!(c, LyricsCall::Setlist(SetlistCommand::Delete { .. }))
            .then(|| Err("read-only".into()))
    });
    let opened = open(cx, core);
    act(cx, &opened, |m, cx| m.delete_setlist("s1".into(), cx));
    assert!(exists(cx, &opened, ids::RAIL_ERROR));
    assert_eq!(read(cx, &opened, |m| m.setlists().lists.len()), 2);
}

#[gpui_kit::test]
fn exports_carry_what_is_on_screen(cx: &mut TestAppContext) {
    let core = Core::new(setlist_snapshot());
    let opened = open(cx, core.clone());
    // Nothing selected: the picker opens with nothing ticked.
    act(cx, &opened, |m, cx| m.export_songs(cx));
    act(cx, &opened, |m, cx| m.select_setlist("s1".into(), cx));
    act(cx, &opened, |m, cx| m.export_songs(cx));
    act(cx, &opened, |m, cx| m.export_setlist("s1".into(), cx));
    act(cx, &opened, |m, cx| m.export_library(cx));
    let exports: Vec<KairoExport> = core
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            LyricsCall::ExportKairo(e) => Some(e),
            _ => None,
        })
        .collect();
    assert_eq!(
        exports,
        [
            KairoExport::Pick(Vec::new()),
            KairoExport::Pick(vec!["c".into(), "a".into()]),
            KairoExport::Setlist("s1".into()),
            KairoExport::Library
        ]
    );
}

#[gpui_kit::test]
fn new_song_opens_an_empty_editor(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    click(cx, &opened, ids::NEW_SONG);
    assert!(read(cx, &opened, |m| m.editing().is_some_and(|e| e.new)));
    assert!(cx.read(|cx| opened.page.read(cx).editor().is_some()));
}

// ─── Song usage ─────────────────────────────────────────────────────────────

fn usage(id: &str, title: &str, ccli: &str, at: f64) -> SongUsageEntry {
    SongUsageEntry {
        song_id: id.into(),
        title: title.into(),
        artist: "A".into(),
        ccli_number: ccli.into(),
        copyright: String::new(),
        at,
        extra: Default::default(),
    }
}

#[gpui_kit::test]
fn the_usage_report_lists_90_days_and_exports(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|c| match c {
        LyricsCall::UsageList { .. } => Some(Ok(LyricsAnswer::Usage(vec![
            usage("a", "Amazing Grace", "22025", 10.0),
            usage("a", "Amazing Grace", "22025", 20.0),
            usage("b", "Blessed", "", 15.0),
        ]))),
        LyricsCall::UsageExport { .. } => {
            Some(Ok(LyricsAnswer::Saved(Some("/tmp/usage.csv".into()))))
        }
        _ => None,
    });
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.open_usage(cx));
    assert!(exists(cx, &opened, ids::USAGE));
    let (from, to) = core
        .calls()
        .into_iter()
        .find_map(|c| match c {
            LyricsCall::UsageList { from, to } => Some((from, to)),
            _ => None,
        })
        .unwrap();
    let days = ((to - from) / 86_400_000.0).round();
    assert!((90.0..=92.0).contains(&days), "{days}");
    let (rows, missing) = read(cx, &opened, |m| {
        let u = m.usage().unwrap();
        (
            u.rows
                .iter()
                .map(|r| (r.title.clone(), r.uses))
                .collect::<Vec<_>>(),
            u.missing_ccli(),
        )
    });
    assert_eq!(
        rows,
        [("Amazing Grace".into(), 2.0), ("Blessed".into(), 1.0)]
    );
    assert_eq!(missing, 1);
    click(cx, &opened, ids::USAGE_EXPORT);
    assert_eq!(
        read(cx, &opened, |m| m.usage().unwrap().saved.clone()),
        Some("/tmp/usage.csv".into())
    );
    // A reversed or unreadable range is ignored.
    let lists = core.count(|c| matches!(c, LyricsCall::UsageList { .. }));
    act(cx, &opened, |m, cx| {
        m.set_usage_range("2026-11-10", "2026-11-01", cx)
    });
    act(cx, &opened, |m, cx| {
        m.set_usage_range("soon", "2026-11-01", cx)
    });
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::UsageList { .. })),
        lists
    );
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.usage().is_none()));
}

#[gpui_kit::test]
fn an_empty_usage_period_cannot_export(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.open_usage(cx));
    assert!(exists(cx, &opened, ids::USAGE_EMPTY));
    act(cx, &opened, |m, cx| m.export_usage(cx));
    assert_eq!(
        core.count(|c| matches!(c, LyricsCall::UsageExport { .. })),
        0
    );
    click(cx, &opened, ids::USAGE_CLOSE);
    assert!(!exists(cx, &opened, ids::USAGE));
}

// ─── Quick open ─────────────────────────────────────────────────────────────

fn finder<R>(cx: &mut TestAppContext, q: &Entity<QuickOpen>, f: impl FnOnce(&QuickOpen) -> R) -> R {
    cx.read(|cx| f(q.read(cx)))
}

fn finder_do(
    cx: &mut TestAppContext,
    opened: &Opened,
    q: &Entity<QuickOpen>,
    f: impl FnOnce(&mut QuickOpen, &mut gpui_kit::Context<QuickOpen>),
) {
    cx.update(|cx| q.update(cx, f));
    draw(cx, opened);
}

#[gpui_kit::test]
fn quick_open_lists_everything_then_ranks_and_opens_with_enter(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    let q = open_finder(cx, &opened);
    assert!(exists(cx, &opened, quick_open::ids::DIALOG));
    assert_eq!(finder(cx, &q, |q| q.hits().len()), 3);
    finder_do(cx, &opened, &q, |q, cx| {
        q.set_query("hallelujah".into(), cx)
    });
    assert_eq!(finder(cx, &q, |q| q.hits().len()), 3, "lyric matches");
    finder_do(cx, &opened, &q, |q, cx| q.set_query("bless".into(), cx));
    assert_eq!(finder(cx, &q, |q| q.hits().len()), 1);
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("enter", false, cx);
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(200));
    draw(cx, &opened);
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("b".into())
    );
    assert!(
        opened
            .events
            .lock()
            .unwrap()
            .contains(&LyricsEvent::Opened("b".into()))
    );
    assert!(
        cx.read(|cx| opened.page.read(cx).quick_open().is_none()),
        "closed"
    );
}

#[gpui_kit::test]
fn quick_open_arrows_click_preview_and_escape(cx: &mut TestAppContext) {
    let opened = open(cx, Core::new(base()));
    let q = open_finder(cx, &opened);
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("down", false, cx);
        q.key("down", false, cx);
        q.key("down", false, cx);
    });
    assert_eq!(finder(cx, &q, |q| q.active()), 2);
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("up", false, cx);
    });
    assert_eq!(finder(cx, &q, |q| q.active()), 1);
    assert!(
        !exists(cx, &opened, quick_open::ids::PREVIEW),
        "shut until a row is chosen"
    );
    click(cx, &opened, &quick_open::ids::row(0));
    assert!(exists(cx, &opened, quick_open::ids::PREVIEW));
    finder_do(cx, &opened, &q, |q, cx| q.set_query("c".into(), cx));
    assert!(
        !finder(cx, &q, |q| q.preview_open()),
        "a new query closes the preview"
    );
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("escape", false, cx);
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(200));
    draw(cx, &opened);
    assert!(cx.read(|cx| opened.page.read(cx).quick_open().is_none()));
}

#[gpui_kit::test]
fn quick_open_searches_the_web_only_when_asked(cx: &mut TestAppContext) {
    let core = web_core();
    let opened = open(cx, core.clone());
    let q = open_finder(cx, &opened);
    finder_do(cx, &opened, &q, |q, cx| q.set_query("zz".into(), cx));
    assert!(exists(cx, &opened, quick_open::ids::EMPTY));
    assert!(
        !exists(cx, &opened, quick_open::ids::SEARCH_WEB),
        "under three characters"
    );
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("enter", false, cx);
    });
    assert_eq!(core.count(|c| matches!(c, LyricsCall::SearchOnline(_))), 0);
    finder_do(cx, &opened, &q, |q, cx| q.set_query("zzz".into(), cx));
    assert!(exists(cx, &opened, quick_open::ids::SEARCH_WEB));
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("enter", false, cx);
    });
    assert_eq!(core.count(|c| matches!(c, LyricsCall::SearchOnline(_))), 1);
    assert_eq!(finder(cx, &q, |q| q.online().len()), 3);
    // The first web hit: Enter imports and opens it.
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("enter", true, cx);
    });
    assert_eq!(core.count(|c| matches!(c, LyricsCall::ImportOnline(_))), 1);
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("w".into())
    );
    assert!(
        read(cx, &opened, |m| m.song("w").is_some()),
        "added to the library"
    );
}

#[gpui_kit::test]
fn quick_open_reports_an_empty_or_failed_web_search(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let q = open_finder(cx, &opened);
    finder_do(cx, &opened, &q, |q, cx| {
        q.set_query("nothing here".into(), cx)
    });
    finder_do(cx, &opened, &q, |q, cx| q.search_web(cx));
    assert_eq!(
        finder(cx, &q, |q| q.online_error().map(str::to_owned)),
        Some(ui_lyrics::rows::NO_LYRICS_FOUND.into())
    );
    core.script(|c| matches!(c, LyricsCall::SearchOnline(_)).then(|| Err("HTTP 429".into())));
    finder_do(cx, &opened, &q, |q, cx| {
        q.set_query("nothing there".into(), cx)
    });
    finder_do(cx, &opened, &q, |q, cx| q.search_web(cx));
    assert_eq!(
        finder(cx, &q, |q| q.online_error().map(str::to_owned)),
        Some("That lyrics page blocked the request.".into())
    );
}

#[gpui_kit::test]
fn command_enter_queues_on_a_new_setlist_when_there_is_none(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let q = open_finder(cx, &opened);
    finder_do(cx, &opened, &q, |q, cx| {
        q.key("enter", true, cx);
    });
    let lists = read(cx, &opened, |m| m.setlists().lists.clone());
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].name, "Sunday service");
    assert_eq!(lists[0].song_ids, ["a"]);
    assert_eq!(
        finder(cx, &q, |q| q.added().map(str::to_owned)),
        Some("a".into())
    );
    assert!(
        cx.read(|cx| opened.page.read(cx).quick_open().is_some()),
        "stays open"
    );
}

// ─── Scale ──────────────────────────────────────────────────────────────────

fn many(n: usize) -> LyricsSnapshot {
    LyricsSnapshot {
        songs: (0..n)
            .map(|i| {
                song(
                    &format!("s{i:05}"),
                    &format!("Song {i:05}"),
                    "Artist",
                    i as f64,
                )
            })
            .collect(),
        ..Default::default()
    }
}

#[gpui_kit::test]
fn a_long_playlist_draws_only_the_songs_on_show(cx: &mut TestAppContext) {
    let mut snapshot = many(40);
    let all: Vec<String> = snapshot.songs.iter().map(|s| s.id.clone()).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    snapshot.setlists.lists = vec![list("p", "Sunday", &all)];
    let opened = open(cx, Core::new(snapshot));
    act(cx, &opened, |m, cx| m.select_setlist("p".into(), cx));
    draw(cx, &opened);
    assert!(exists(cx, &opened, &song_ids::other_slide("s00001", 0)));
    assert!(!exists(cx, &opened, &song_ids::other_slide("s00039", 0)));
    // The room is kept: the last song's band sits below all the others, as it
    // does when every slide is built.
    assert!(exists(cx, &opened, &song_ids::divider("s00039")));
}

#[gpui_kit::test]
fn five_thousand_songs_draw_only_the_visible_rows(cx: &mut TestAppContext) {
    let started = Instant::now();
    let opened = open(cx, Core::new(many(5000)));
    let first = started.elapsed();
    assert_eq!(titles(cx, &opened).len(), 5000);
    assert!(exists(cx, &opened, &ids::song(0)));
    assert!(!exists(cx, &opened, &ids::song(200)), "virtualised");
    assert!(!exists(cx, &opened, &ids::song(4999)));
    // The keyboard reaches the end, and the list follows.
    act(cx, &opened, |m, cx| m.select_song("s04998".into(), cx));
    focus_list(cx, &opened);
    press(cx, &opened, "down");
    draw(cx, &opened);
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("s04999".into())
    );
    assert!(exists(cx, &opened, &ids::song(4999)));
    // A query over 5,000 songs.
    let t = Instant::now();
    query(cx, &opened, "song 0499");
    let filter = t.elapsed();
    assert_eq!(titles(cx, &opened).len(), 10);
    let q = open_finder(cx, &opened);
    let t = Instant::now();
    finder_do(cx, &opened, &q, |q, cx| q.set_query("song 0499".into(), cx));
    let ranked = t.elapsed();
    assert_eq!(finder(cx, &q, |q| q.hits().len()), 10);
    assert!(
        !exists(cx, &opened, &quick_open::ids::row(200)),
        "finder virtualised"
    );
    eprintln!(
        "5000 songs (debug, test platform): open + first frames {first:?}, filter {filter:?}, quick-open rank {ranked:?}"
    );
}

/// `cargo test --release -p ui-lyrics --test lyrics library_open_bench -- --ignored --nocapture`:
/// page open to the first drawn, selectable row at 1,000 and 5,000 songs,
/// five runs each, on the GPUI test platform.
#[gpui_kit::test]
#[ignore]
fn library_open_bench(cx: &mut TestAppContext) {
    for n in [1000, 5000] {
        let mut runs: Vec<Duration> = (0..5)
            .map(|_| {
                let snapshot = many(n);
                let started = Instant::now();
                let opened = open(cx, Core::new(snapshot));
                assert!(exists(cx, &opened, &ids::song(0)));
                let elapsed = started.elapsed();
                cx.update_window(opened.handle, |_, window, _| window.remove_window())
                    .unwrap();
                cx.run_until_parked();
                elapsed
            })
            .collect();
        runs.sort();
        eprintln!(
            "{n} songs: median {:?}, min {:?}, max {:?}",
            runs[2], runs[0], runs[4]
        );
    }
}

// ─── The slide grid (081) ───────────────────────────────────────────────────

fn sectioned(id: &str, title: &str) -> LyricsSong {
    serde_json::from_value(json!({
        "id": id, "title": title, "artist": "",
        "sections": [
            {"type": "verse", "label": "Verse 1", "lines": ["one", "two", "", "three", "four"]},
            {"type": "chorus", "label": "Chorus", "lines": ["sing"], "hotkey": "C"},
            {"type": "bridge", "label": "Bridge", "lines": ["bridge line"]}
        ],
        "createdAt": 1.0, "updatedAt": 1.0,
    }))
    .unwrap()
}

fn grid_core() -> Arc<Core> {
    let mut snapshot = LyricsSnapshot {
        songs: vec![sectioned("x", "Xylo"), sectioned("y", "Yonder")],
        gloss_color: "#AABED7".into(),
        ..Default::default()
    };
    snapshot.setlists = SetlistState {
        lists: vec![list("p", "Service", &["x", "y"])],
        active_id: Some("p".into()),
        extra: Default::default(),
    };
    Core::new(snapshot)
}

fn pushes(core: &Core) -> Vec<(String, usize)> {
    core.calls()
        .into_iter()
        .filter_map(|c| match c {
            LyricsCall::PushSlide { song_id, index, .. } => Some((song_id, index)),
            _ => None,
        })
        .collect()
}

fn updates(core: &Core) -> Vec<LyricsSong> {
    core.calls()
        .into_iter()
        .filter_map(|c| match c {
            LyricsCall::Update(s) => Some(s),
            _ => None,
        })
        .collect()
}

fn focus_song(cx: &mut TestAppContext, opened: &Opened) {
    let page = opened.page.clone();
    cx.update_window(opened.handle, move |_, window, cx| {
        let handle = page.read(cx).song_focus().clone();
        handle.focus(window, cx);
    })
    .unwrap();
}

fn open_song(cx: &mut TestAppContext, core: Arc<Core>, id: &str) -> Opened {
    let opened = open(cx, core);
    let id = id.to_owned();
    act(cx, &opened, |m, cx| m.select_song(id, cx));
    opened
}

#[gpui_kit::test]
fn next_pressed_while_a_slide_is_being_sent_is_kept(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    // All in one turn: the first slide is still on its way.
    act(cx, &opened, |m, cx| {
        for _ in 0..3 {
            m.arrow(true, cx);
        }
    });
    cx.run_until_parked();
    let sent: Vec<usize> = pushes(&core).into_iter().map(|(_, i)| i).collect();
    assert_eq!(sent, [0, 1, 2]);
}

#[gpui_kit::test]
fn the_grid_runs_one_card_per_slide_across_sections(cx: &mut TestAppContext) {
    let opened = open_song(cx, grid_core(), "x");
    assert!(exists(cx, &opened, song_ids::GRID));
    for i in 0..4 {
        assert!(exists(cx, &opened, &song_ids::slide(i)), "card {i}");
    }
    assert!(!exists(cx, &opened, &song_ids::slide(4)));
    assert!(exists(cx, &opened, song_ids::HINT));
}

#[gpui_kit::test]
fn a_click_pushes_the_slide_and_marks_it_live(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    click(cx, &opened, &song_ids::slide(2));
    assert_eq!(pushes(&core), [("x".to_string(), 2)]);
    assert_eq!(read(cx, &opened, |m| m.live_slide_of("x")), Some(2));
    // Something else goes up: no card claims to be live, until it is again.
    core.push(LyricsFeed::OnScreen(false));
    cx.run_until_parked();
    assert_eq!(read(cx, &opened, |m| m.live_slide_of("x")), None);
    core.push(LyricsFeed::OnScreen(true));
    cx.run_until_parked();
    assert!(read(cx, &opened, |m| m.pushing().is_none()));
}

#[gpui_kit::test]
fn the_transition_menu_saves_the_choice_and_follows_the_setting(cx: &mut TestAppContext) {
    use kairo_domain::program::{ProgramTransition, TransitionKind};
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    assert!(exists(cx, &opened, song_ids::TRANSITION));
    click(cx, &opened, song_ids::TRANSITION);
    choose(cx, &opened, song_ids::TRANSITION_ALL, 2);
    let fade = ProgramTransition {
        kind: TransitionKind::Fade,
        ..Default::default()
    };
    assert_eq!(
        core.count(|c| *c == LyricsCall::UseOneTransition(TransitionKind::Fade)),
        1,
        "{:?}",
        core.calls()
    );
    // The picker shows what is saved, not what was asked for.
    assert_eq!(
        read(cx, &opened, |m| m.transition().kind),
        TransitionKind::Cut
    );
    core.push(LyricsFeed::Transition(fade));
    draw(cx, &opened);
    assert_eq!(
        read(cx, &opened, |m| m.transition().kind),
        TransitionKind::Fade
    );

    core.script(|c| matches!(c, LyricsCall::SetTransition(_)).then(|| Err("disk full".to_owned())));
    act(cx, &opened, |m, cx| {
        m.set_transition(Default::default(), cx)
    });
    draw(cx, &opened);
    assert!(exists(cx, &opened, song_ids::SEND_ERROR));
    assert_eq!(
        read(cx, &opened, |m| m.transition().kind),
        TransitionKind::Fade
    );
}

#[gpui_kit::test]
fn a_screen_can_have_a_transition_of_its_own(cx: &mut TestAppContext) {
    use kairo_domain::program::TransitionKind;
    use ui_lyrics::backend::ScreenTransition;
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    let screens = |side| {
        [("main", None), ("side", side)]
            .map(|(id, kind)| ScreenTransition {
                id: id.into(),
                name: id.into(),
                on: true,
                kind,
            })
            .to_vec()
    };
    let calls = |call: LyricsCall| core.count(|c| *c == call);
    let side = song_ids::screen_transition("side");
    // One screen: nothing to tell apart.
    core.push(LyricsFeed::Screens(screens(None)[..1].to_vec()));
    draw(cx, &opened);
    click(cx, &opened, song_ids::TRANSITION);
    assert!(exists(cx, &opened, song_ids::TRANSITION_ALL));
    assert!(exists(cx, &opened, song_ids::TRANSITION_SCREENS));
    core.push(LyricsFeed::Screens(screens(None)));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, song_ids::TRANSITION_SCREENS));
    assert!(!exists(cx, &opened, song_ids::TRANSITION_LENGTH), "all cut");
    choose(cx, &opened, &side, 2);
    let own = vec![("side".to_owned(), TransitionKind::Fade)];
    assert_eq!(calls(LyricsCall::SetScreenTransitions(own)), 1);

    // The panel stays open, and a fade has a length: half way along here.
    core.push(LyricsFeed::Screens(screens(Some(TransitionKind::Fade))));
    draw(cx, &opened);
    click(cx, &opened, song_ids::TRANSITION_LENGTH);
    let lengths: Vec<f64> = core
        .calls()
        .iter()
        .filter_map(|c| match c {
            LyricsCall::SetTransition(t) => Some(t.duration_ms),
            _ => None,
        })
        .collect();
    assert!(
        matches!(lengths[..], [ms] if (900.0..1200.).contains(&ms)),
        "{lengths:?}"
    );
}

#[gpui_kit::test]
fn a_failed_push_shows_the_error_and_keeps_the_old_live_slide(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    click(cx, &opened, &song_ids::slide(0));
    core.script(|c| {
        matches!(c, LyricsCall::PushSlide { .. }).then(|| Err("Error: No screens are on".into()))
    });
    click(cx, &opened, &song_ids::slide(1));
    assert!(exists(cx, &opened, song_ids::SEND_ERROR));
    assert_eq!(
        read(cx, &opened, |m| m.error().map(str::to_owned)),
        Some("No screens are on".into())
    );
    assert_eq!(read(cx, &opened, |m| m.live_slide_of("x")), Some(0));
    assert_eq!(read(cx, &opened, |m| m.not_sent_slide_of("x")), Some(1));
}

#[gpui_kit::test]
fn next_marks_the_slide_the_right_arrow_sends(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    focus_song(cx, &opened);
    loop {
        let sent = pushes(&core).len();
        let next = read(cx, &opened, |m| m.next_step());
        press(cx, &opened, "right");
        let now = pushes(&core);
        match next {
            Some(step) => assert_eq!(now.last(), Some(&(step.song, step.slide))),
            None => {
                assert!(sent > 1, "the first slide is next while nothing is live");
                assert_eq!(now.len(), sent, "nothing is marked after the last slide");
                break;
            }
        }
    }
}

#[gpui_kit::test]
fn arrows_step_from_the_live_slide_and_hotkeys_jump_to_a_section(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    focus_song(cx, &opened);
    press(cx, &opened, "right");
    press(cx, &opened, "right");
    press(cx, &opened, "left");
    assert_eq!(
        pushes(&core),
        [("x".into(), 0), ("x".into(), 1), ("x".into(), 0)]
    );
    press(cx, &opened, "left");
    assert_eq!(pushes(&core).len(), 3, "nothing before the first slide");
    press(cx, &opened, "c");
    assert_eq!(
        pushes(&core).last(),
        Some(&("x".to_string(), 2)),
        "Chorus starts at slide 3"
    );
    press(cx, &opened, "z");
    assert_eq!(pushes(&core).len(), 4, "an unassigned key does nothing");
}

#[gpui_kit::test]
fn a_playlist_lays_out_every_song_and_arrows_carry_on_into_the_next(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.select_setlist("p".into(), cx));
    assert_eq!(read(cx, &opened, |m| m.playlist_songs().len()), 2);
    assert!(exists(cx, &opened, &song_ids::divider("x")));
    assert!(exists(cx, &opened, &song_ids::divider("y")));
    assert!(exists(cx, &opened, &song_ids::other_slide("y", 0)));
    act(cx, &opened, |m, cx| m.push_slide("x".into(), 3, cx));
    focus_song(cx, &opened);
    press(cx, &opened, "right");
    assert_eq!(pushes(&core).last(), Some(&("y".to_string(), 0)));
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("y".into())
    );
    press(cx, &opened, "left");
    assert_eq!(pushes(&core).last(), Some(&("x".to_string(), 3)));
    // A card of the other song pushes it and makes it the open one.
    click(cx, &opened, &song_ids::other_slide("y", 1));
    assert_eq!(pushes(&core).last(), Some(&("y".to_string(), 1)));
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("y".into())
    );
    // The band of another song selects it.
    click(cx, &opened, &song_ids::divider("x"));
    assert_eq!(
        read(cx, &opened, |m| m.selected_id().map(str::to_owned)),
        Some("x".into())
    );
}

#[gpui_kit::test]
fn picks_select_without_going_live_and_escape_clears(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| {
        m.click_slide(0, Some(PickGesture::Toggle), cx)
    });
    act(cx, &opened, |m, cx| {
        m.click_slide(2, Some(PickGesture::Range), cx)
    });
    assert_eq!(
        read(cx, &opened, |m| m
            .slide_picks()
            .selected()
            .iter()
            .copied()
            .collect::<Vec<_>>()),
        [0, 1, 2]
    );
    assert!(pushes(&core).is_empty());
    assert_eq!(read(cx, &opened, |m| m.menu_slides(1)), [0, 1, 2]);
    assert_eq!(read(cx, &opened, |m| m.menu_slides(3)), [3]);
    focus_song(cx, &opened);
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.slide_picks().is_empty()));
    // Select mode: a plain click picks.
    act(cx, &opened, |m, cx| m.start_selecting(cx));
    assert!(exists(cx, &opened, song_ids::DONE));
    click(cx, &opened, &song_ids::slide(3));
    assert!(read(cx, &opened, |m| m.slide_picks().contains(&3)));
    assert!(pushes(&core).is_empty());
    click(cx, &opened, song_ids::DONE);
    assert!(!read(cx, &opened, |m| m.selecting()));
    // Another song starts with nothing picked.
    act(cx, &opened, |m, cx| {
        m.click_slide(0, Some(PickGesture::Toggle), cx)
    });
    act(cx, &opened, |m, cx| m.select_song("y".into(), cx));
    assert!(read(cx, &opened, |m| m.slide_picks().is_empty()));
}

#[gpui_kit::test]
fn grouping_and_deleting_slides_save_the_song(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| {
        m.click_slide(3, Some(PickGesture::Toggle), cx)
    });
    let target = ui_lyrics::grid::label_choices()[5].clone();
    act(cx, &opened, |m, cx| m.label_slides(vec![3], target, cx));
    let saved = updates(&core);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].sections.last().unwrap().label, "Chorus");
    assert!(read(cx, &opened, |m| m.slide_picks().is_empty()));
    act(cx, &opened, |m, cx| m.push_slide("x".into(), 0, cx));
    act(cx, &opened, |m, cx| m.delete_slides(vec![0], cx));
    let saved = updates(&core);
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].sections[0].lines, ["three", "four"]);
    assert!(
        read(cx, &opened, |m| m.live().is_none()),
        "live cleared after delete"
    );
}

#[gpui_kit::test]
fn hot_keys_are_set_moved_assigned_and_cleared(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| m.set_hotkey(2, Some("C".into()), cx));
    let s = &updates(&core)[0];
    assert_eq!(s.sections[2].hotkey.as_deref(), Some("C"));
    assert_eq!(s.sections[1].hotkey, None, "the key moved here");
    act(cx, &opened, |m, cx| m.set_hotkeys(false, cx));
    assert!(
        updates(&core)[1]
            .sections
            .iter()
            .all(|s| s.hotkey.is_none())
    );
    act(cx, &opened, |m, cx| m.set_hotkeys(true, cx));
    assert!(
        updates(&core)[2]
            .sections
            .iter()
            .any(|s| s.hotkey.is_some())
    );
}

#[gpui_kit::test]
fn quick_edit_saves_and_repushes_a_live_slide(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| m.push_slide("x".into(), 1, cx));
    act(cx, &opened, |m, cx| m.start_quick_edit(1, cx));
    assert!(exists(cx, &opened, song_ids::QUICK_EDIT));
    assert_eq!(
        read(cx, &opened, |m| m
            .quick_edit()
            .map(|(i, t)| (i, t.to_owned()))),
        Some((1, "three\nfour".into()))
    );
    // Esc in the text box cancels.
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.quick_edit().is_none()));
    assert!(updates(&core).is_empty());
    act(cx, &opened, |m, cx| m.start_quick_edit(1, cx));
    act(cx, &opened, |m, cx| {
        m.save_quick_edit("three\nfour more".into(), cx)
    });
    assert_eq!(
        updates(&core)[0].sections[0].lines,
        ["one", "two", "", "three", "four more"]
    );
    assert_eq!(
        pushes(&core),
        [("x".into(), 1), ("x".into(), 1)],
        "shown again with the new words"
    );
    // Unchanged text saves nothing.
    act(cx, &opened, |m, cx| m.start_quick_edit(0, cx));
    act(cx, &opened, |m, cx| {
        m.save_quick_edit("one\ntwo".into(), cx)
    });
    assert_eq!(updates(&core).len(), 1);
}

#[gpui_kit::test]
fn painting_colours_a_line_instead_of_going_live(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| {
        m.set_paint(Some(Some("#AABED7".into())), cx)
    });
    click(cx, &opened, &song_ids::line(0, 1));
    assert!(pushes(&core).is_empty());
    let colors = updates(&core)[0].sections[0].line_colors.clone().unwrap();
    assert_eq!(colors[1].as_deref(), Some("#AABED7"));
    assert_eq!(colors[0], None);
    // Clearing the only colour drops the list.
    act(cx, &opened, |m, cx| m.set_paint(Some(None), cx));
    click(cx, &opened, &song_ids::line(0, 1));
    assert_eq!(updates(&core)[1].sections[0].line_colors, None);
    focus_song(cx, &opened);
    press(cx, &opened, "escape");
    assert!(read(cx, &opened, |m| m.paint().is_none()));
}

#[gpui_kit::test]
fn moving_a_slide_saves_the_order_and_a_failed_save_says_so(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| {
        m.move_slide(3, 0, kairo_domain::lyrics::reorder::Side::Before, cx)
    });
    assert_eq!(updates(&core).len(), 1);
    act(cx, &opened, |m, cx| {
        m.move_slide(2, 2, kairo_domain::lyrics::reorder::Side::After, cx)
    });
    assert_eq!(updates(&core).len(), 1, "a slide onto itself saves nothing");
    core.script(|c| matches!(c, LyricsCall::Update(_)).then(|| Err(String::new())));
    act(cx, &opened, |m, cx| {
        m.move_slide(1, 0, kairo_domain::lyrics::reorder::Side::Before, cx)
    });
    assert_eq!(
        read(cx, &opened, |m| m.error().map(str::to_owned)),
        Some("Could not save slide order".into())
    );
    assert!(!read(cx, &opened, |m| m.busy()));
}

#[gpui_kit::test]
fn zoom_is_clamped(cx: &mut TestAppContext) {
    let opened = open_song(cx, grid_core(), "x");
    act(cx, &opened, |m, cx| m.set_zoom(500., cx));
    assert_eq!(read(cx, &opened, |m| m.zoom()), 200.);
    act(cx, &opened, |m, cx| m.set_zoom(10., cx));
    assert_eq!(read(cx, &opened, |m| m.zoom()), 60.);
}

/// Key press to the push request leaving the UI. `press` also draws two
/// frames, so this is an upper bound. The budget is checked on release
/// builds; debug timings run the unoptimised GPUI layout.
#[gpui_kit::test]
fn a_key_press_asks_for_the_push_within_a_frame(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    focus_song(cx, &opened);
    let mut times = Vec::new();
    for _ in 0..20 {
        let before = pushes(&core).len();
        let t = Instant::now();
        cx.update_window(opened.handle, |_, window, cx| window.press("c", cx))
            .unwrap();
        times.push(t.elapsed());
        assert_eq!(pushes(&core).len(), before + 1);
        draw(cx, &opened);
    }
    times.sort();
    eprintln!(
        "key to push request: median {:?}, max {:?}",
        times[10], times[19]
    );
    if !cfg!(debug_assertions) {
        assert!(times[10] < Duration::from_micros(16_667));
    }
}

#[gpui_kit::test]
fn quick_edit_keeps_typed_text(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    act(cx, &opened, |m, cx| m.start_quick_edit(1, cx));
    // Clicking inside the box keeps it open.
    click(cx, &opened, song_ids::QUICK_EDIT);
    assert!(read(cx, &opened, |m| m.quick_edit().is_some()));
    cx.update_window(opened.handle, |_, w, cx| w.input(" more", cx))
        .unwrap();
    draw(cx, &opened);
    press(cx, &opened, "cmd-enter");
    assert!(read(cx, &opened, |m| m.quick_edit().is_none()));
    let last = updates(&core).last().cloned().expect("a save");
    assert!(
        last.sections[0].lines.iter().any(|l| l.contains("more")),
        "{:?}",
        last.sections[0].lines
    );
}

#[gpui_kit::test]
fn the_hymnal_offer_adds_the_book_and_opens_its_library(cx: &mut TestAppContext) {
    let offered = || LyricsSnapshot {
        offer_hymnal: true,
        ..base()
    };
    let core = Core::new(offered());
    core.script(|call| {
        matches!(call, LyricsCall::AddHymnal).then(|| {
            Ok(LyricsAnswer::Hymnal {
                songs: vec![song("sankey-0001", "All people that on earth", "", 4.0)],
                libraries: LibraryState {
                    libraries: vec![library("h", "Sacred Songs and Solos")],
                    assignments: [("sankey-0001".to_string(), "h".to_string())].into(),
                    extra: Default::default(),
                },
                library_id: "h".into(),
            })
        })
    });
    let o = open(cx, core.clone());
    click(cx, &o, ids::HYMNAL_ADD);
    assert!(!exists(cx, &o, ids::HYMNAL));
    o.model.read_with(cx, |m, _| {
        assert_eq!(m.active_library(), "h");
        assert_eq!(m.shown().len(), 1);
        assert_eq!(m.songs().len(), 4, "the songs already there stay");
    });

    // A failure keeps the offer and says why.
    let core = Core::new(offered());
    core.script(|call| {
        matches!(call, LyricsCall::AddHymnal)
            .then(|| Err("Delete a library before creating another.".into()))
    });
    let o = open(cx, core.clone());
    click(cx, &o, ids::HYMNAL_ADD);
    assert!(exists(cx, &o, ids::HYMNAL) && exists(cx, &o, ids::RAIL_ERROR));

    // Dismissing the row hides it and is remembered.
    click(cx, &o, ids::HYMNAL_DISMISS);
    assert!(!exists(cx, &o, ids::HYMNAL));
    assert_eq!(core.count(|c| matches!(c, LyricsCall::DismissHymnal)), 1);
}

#[gpui_kit::test]
fn the_hymnal_greets_once_and_skipping_leaves_the_sidebar_offer(cx: &mut TestAppContext) {
    let greeting = || LyricsSnapshot {
        offer_hymnal: true,
        greet_hymnal: true,
        ..base()
    };
    let core = Core::new(greeting());
    let o = open(cx, core.clone());
    assert!(
        !exists(cx, &o, ids::HYMNAL_INTRO),
        "not before the app says"
    );
    act(cx, &o, |m, cx| m.greet_with_hymnal(cx));
    act(cx, &o, |m, cx| m.cover_hymnal(true, cx));
    assert!(!exists(cx, &o, ids::HYMNAL_INTRO), "under the app's layers");
    act(cx, &o, |m, cx| m.cover_hymnal(false, cx));
    assert!(exists(cx, &o, ids::HYMNAL_INTRO));
    press(cx, &o, "escape");
    assert!(!exists(cx, &o, ids::HYMNAL_INTRO) && exists(cx, &o, ids::HYMNAL));
    assert_eq!(core.count(|c| matches!(c, LyricsCall::SkipHymnal)), 1);
    act(cx, &o, |m, cx| m.greet_with_hymnal(cx));
    assert!(!exists(cx, &o, ids::HYMNAL_INTRO), "it greets once");

    // A failure stays in the dialog, so it can be tried again.
    let core = Core::new(greeting());
    core.script(|call| matches!(call, LyricsCall::AddHymnal).then(|| Err("Disk full.".into())));
    let o = open(cx, core);
    act(cx, &o, |m, cx| m.greet_with_hymnal(cx));
    click(cx, &o, ids::HYMNAL_INTRO_ADD);
    assert!(exists(cx, &o, ids::HYMNAL_INTRO));
    click(cx, &o, ids::HYMNAL_INTRO_SKIP);
    assert!(!exists(cx, &o, ids::HYMNAL_INTRO));

    // Hymns already in the library: nothing to offer.
    let mut held = greeting();
    held.songs.push(song(
        "h",
        "Amazing grace",
        "Sacred Songs and Solos 894",
        1.0,
    ));
    let o = open(cx, Core::new(held));
    act(cx, &o, |m, cx| m.greet_with_hymnal(cx));
    assert!(!exists(cx, &o, ids::HYMNAL_INTRO) && !exists(cx, &o, ids::HYMNAL));
}

#[gpui_kit::test]
fn the_open_song_and_playlist_come_back_on_the_next_start(cx: &mut TestAppContext) {
    let first = open(cx, Core::new(setlist_snapshot()));
    act(cx, &first, |m, cx| {
        m.select_setlist("s1".into(), cx);
        m.select_song("b".into(), cx);
    });
    let last = read(cx, &first, |m| m.last_view());
    assert_eq!(last.song.as_deref(), Some("b"));

    // The library is read after the page opens.
    let mut empty = setlist_snapshot();
    let songs = std::mem::take(&mut empty.songs);
    let core = Core::new(empty);
    let next = open(cx, core.clone());
    let saved = last.clone();
    act(cx, &next, move |m, cx| m.restore_view(saved, cx));
    assert_eq!(
        read(cx, &next, |m| m.last_view()),
        last,
        "not forgotten while it loads"
    );
    core.push(LyricsFeed::Songs(songs));
    cx.run_until_parked();
    assert_eq!(
        read(cx, &next, |m| m.selected_id().map(str::to_owned)).as_deref(),
        Some("b")
    );
    assert_eq!(
        read(cx, &next, |m| m.viewing_setlist_id().map(str::to_owned)).as_deref(),
        Some("s1")
    );
}

#[gpui_kit::test]
fn searching_an_open_song_marks_its_matches_and_hides_nothing(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    let shown = |cx: &mut TestAppContext| -> Vec<usize> {
        (0..4)
            .filter(|i| exists(cx, &opened, &song_ids::slide(*i)))
            .collect()
    };
    let found = |cx: &mut TestAppContext| -> (Vec<usize>, Option<usize>) {
        let card = |i: usize| song_ids::slide(i);
        let all = (0..4)
            .filter(|i| {
                exists(cx, &opened, &song_ids::found(&card(*i), false))
                    || exists(cx, &opened, &song_ids::found(&card(*i), true))
            })
            .collect();
        let current = (0..4).find(|i| exists(cx, &opened, &song_ids::found(&card(*i), true)));
        (all, current)
    };
    let search = |cx: &mut TestAppContext, typed: &str| {
        let typed = typed.to_owned();
        act(cx, &opened, |m, cx| m.set_slide_query(typed, cx));
    };
    search(cx, "Four, thr");
    assert_eq!(shown(cx), [0, 1, 2, 3], "no slide is hidden");
    assert_eq!(found(cx), (vec![1], Some(1)));
    search(cx, "verse");
    assert_eq!(
        found(cx),
        (vec![0, 1], Some(0)),
        "a section's name finds its slides"
    );
    assert!(exists(cx, &opened, song_ids::FOUND_COUNT));

    // Return shows the next match, and wraps round.
    click(cx, &opened, song_ids::SEARCH);
    press(cx, &opened, "enter");
    assert_eq!(found(cx).1, Some(1));
    press(cx, &opened, "enter");
    assert_eq!(found(cx).1, Some(0));
    press(cx, &opened, "shift-enter");
    assert_eq!(found(cx).1, Some(1));

    search(cx, "hallelujah");
    assert_eq!(found(cx), (vec![], None));
    assert_eq!(shown(cx), [0, 1, 2, 3]);
    assert!(exists(cx, &opened, song_ids::NO_MATCH));
    assert!(!exists(cx, &opened, song_ids::FOUND_COUNT));

    // Letters go to the search, not to the section hotkeys.
    search(cx, "");
    click(cx, &opened, song_ids::SEARCH);
    press(cx, &opened, "c");
    assert!(pushes(&core).is_empty(), "typing sends nothing live");
    search(cx, "bridge");
    click(cx, &opened, &song_ids::slide(3));
    assert_eq!(pushes(&core), [("x".to_string(), 3)]);
    press(cx, &opened, "left");
    assert_eq!(pushes(&core).last(), Some(&("x".to_string(), 2)));

    click(cx, &opened, song_ids::SEARCH);
    search(cx, "sing");
    press(cx, &opened, "escape");
    assert_eq!(found(cx), (vec![], None));

    // In a playlist every song stays, and matches in other songs are marked.
    act(cx, &opened, |m, cx| m.select_setlist("p".into(), cx));
    search(cx, "nothing like this");
    assert!(exists(cx, &opened, &song_ids::divider("y")));
    search(cx, "sing");
    let other = song_ids::other_slide("y", 2);
    assert!(exists(cx, &opened, &other));
    assert!(exists(cx, &opened, &song_ids::other_slide("y", 0)));
    assert!(
        exists(cx, &opened, &song_ids::found(&other, false))
            || exists(cx, &opened, &song_ids::found(&other, true))
    );
}

#[gpui_kit::test]
fn backspace_goes_back_to_the_slide_before(cx: &mut TestAppContext) {
    use ui_lyrics::model::Back;
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    let back = |cx: &mut TestAppContext| read(cx, &opened, |m| m.back());
    let sent = |slide: usize| ("x".to_string(), slide);
    assert_eq!(back(cx), None, "nothing is live yet");

    // The first slide replaced no lyric: going back takes it off.
    click(cx, &opened, &song_ids::slide(0));
    assert_eq!(back(cx), Some(Back::Clear));
    press(cx, &opened, "backspace");
    assert_eq!(core.0.lock().unwrap().cleared, 1);
    assert_eq!(pushes(&core), [sent(0)]);

    // Back and back again swaps the last two; sending the live slide again
    // does not lose the one before it.
    click(cx, &opened, &song_ids::slide(3));
    click(cx, &opened, &song_ids::slide(3));
    press(cx, &opened, "backspace");
    assert_eq!(pushes(&core).last(), Some(&sent(0)));
    click(cx, &opened, song_ids::BACK);
    assert_eq!(pushes(&core).last(), Some(&sent(3)));

    // Typing in the search, or picked slides, leave the screens alone.
    let before = pushes(&core).len();
    click(cx, &opened, song_ids::SEARCH);
    press(cx, &opened, "backspace");
    focus_song(cx, &opened);
    act(cx, &opened, |m, cx| {
        m.pick_slide(1, PickGesture::Toggle, cx)
    });
    press(cx, &opened, "backspace");
    act(cx, &opened, |m, cx| m.clear_slide_picks(cx));

    // Something else went up since: it stays.
    core.push(LyricsFeed::OnScreen(false));
    draw(cx, &opened);
    assert_eq!(back(cx), None);
    press(cx, &opened, "backspace");
    assert_eq!(pushes(&core).len(), before);
    assert_eq!(core.0.lock().unwrap().cleared, 1);

    // A slide sent over it replaced no lyric.
    click(cx, &opened, &song_ids::slide(1));
    core.push(LyricsFeed::OnScreen(true));
    draw(cx, &opened);
    assert_eq!(back(cx), Some(Back::Clear));
}

/// What the hotkey switch says, or `None` without one.
fn hotkey_switch(cx: &mut TestAppContext, opened: &Opened) -> Option<String> {
    cx.update_window(opened.handle, |_, window, _| {
        let switch = window.try_find(song_ids::HOTKEYS)?;
        switch.label().map(str::to_owned)
    })
    .unwrap()
}

#[gpui_kit::test]
fn hotkeys_show_as_on_only_while_a_letter_would_fire(cx: &mut TestAppContext) {
    const WAITING: Option<&str> = Some("Hotkeys on, waiting for a click on the slides");
    let opened = open_song(cx, grid_core(), "x");
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), WAITING, "no focus");
    focus_song(cx, &opened);
    draw(cx, &opened);
    draw(cx, &opened);
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), Some("Hotkeys on"));
    click(cx, &opened, song_ids::SEARCH);
    draw(cx, &opened);
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), WAITING, "typing");
    press(cx, &opened, "escape");
    draw(cx, &opened);
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), Some("Hotkeys on"));
    act(cx, &opened, |m, cx| m.set_hotkeys(false, cx));
    assert_eq!(hotkey_switch(cx, &opened), None, "no hotkeys");
}

#[gpui_kit::test]
fn turned_off_hotkeys_send_nothing_until_turned_on_again(cx: &mut TestAppContext) {
    let core = grid_core();
    let opened = open_song(cx, core.clone(), "x");
    focus_song(cx, &opened);
    draw(cx, &opened);
    click(cx, &opened, song_ids::HOTKEYS);
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), Some("Hotkeys off"));
    press(cx, &opened, "c");
    assert!(pushes(&core).is_empty(), "the letter does nothing");
    press(cx, &opened, "right");
    assert_eq!(pushes(&core), [("x".into(), 0)], "arrows still step");

    // The choice comes back on the next start.
    let last = read(cx, &opened, |m| m.last_view());
    act(cx, &opened, |m, cx| m.toggle_hotkeys(cx));
    act(cx, &opened, |m, cx| m.restore_view(last, cx));
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), Some("Hotkeys off"));

    // Turned on from the search, the letters go to the song at once.
    click(cx, &opened, song_ids::SEARCH);
    click(cx, &opened, song_ids::HOTKEYS);
    draw(cx, &opened);
    assert_eq!(hotkey_switch(cx, &opened).as_deref(), Some("Hotkeys on"));
    press(cx, &opened, "c");
    assert_eq!(pushes(&core).last(), Some(&("x".to_string(), 2)));
}

#[gpui_kit::test]
fn the_import_card_shrinks_once_there_are_songs(cx: &mut TestAppContext) {
    let core = Core::new(LyricsSnapshot::default());
    let opened = open(cx, core.clone());
    assert!(exists(cx, &opened, ids::UPLOAD_FORMATS));
    core.push(LyricsFeed::Songs(vec![song("a", "Amazing Grace", "", 1.0)]));
    draw(cx, &opened);
    assert!(exists(cx, &opened, ids::UPLOAD_LYRICS));
    assert!(!exists(cx, &opened, ids::UPLOAD_FORMATS));
}

/// Hymn-shaped: the chorus is saved once, and no section has a key.
fn hymn_core() -> Arc<Core> {
    let hymn = serde_json::from_value(json!({
        "id": "h", "title": "Hymn", "artist": "",
        "sections": [
            {"type": "verse", "label": "Verse 1", "lines": ["one"]},
            {"type": "chorus", "label": "Chorus", "lines": ["sing", "", "again"]},
            {"type": "verse", "label": "Verse 2", "lines": ["two"]},
            {"type": "verse", "label": "Verse 3", "lines": ["three"]},
            {"type": "bridge", "label": "Bridge", "lines": ["over"]}
        ],
        "createdAt": 1.0, "updatedAt": 1.0,
    }))
    .unwrap();
    Core::new(LyricsSnapshot {
        songs: vec![hymn, sectioned("y", "Yonder")],
        setlists: SetlistState {
            lists: vec![list("p", "Service", &["h", "y"])],
            active_id: Some("p".into()),
            extra: Default::default(),
        },
        ..Default::default()
    })
}

fn slides(core: &Core) -> Vec<usize> {
    pushes(core).into_iter().map(|(_, i)| i).collect()
}

/// What the last push told the stage screens is coming.
fn told(core: &Core) -> Option<(String, usize)> {
    core.calls()
        .into_iter()
        .rev()
        .find_map(|c| match c {
            LyricsCall::PushSlide { next, .. } => Some(next),
            _ => None,
        })
        .flatten()
}

#[gpui_kit::test]
fn one_key_repeats_the_chorus_and_next_resumes_the_song(cx: &mut TestAppContext) {
    let core = hymn_core();
    let opened = open_song(cx, core.clone(), "h");
    focus_song(cx, &opened);
    assert!(!exists(cx, &opened, song_ids::UP_NEXT), "nothing is live");
    press(cx, &opened, "c");
    assert!(pushes(&core).is_empty(), "no keys until the bar shows them");

    // Verse 1, the chorus, the chorus again from its second slide.
    for key in ["right", "right", "right", "r"] {
        press(cx, &opened, key);
    }
    assert_eq!(slides(&core), [0, 1, 2, 1]);
    assert!(exists(cx, &opened, song_ids::UP_NEXT));
    press(cx, &opened, "right");
    assert_eq!(told(&core), Some(("h".into(), 3)), "verse 2 on the stage");
    // Verse 2, the chorus by its key, then Next: verse 3, not verse 2.
    for key in ["right", "c", "right"] {
        press(cx, &opened, key);
    }
    assert_eq!(told(&core), Some(("h".into(), 4)));
    press(cx, &opened, "right");
    assert_eq!(slides(&core)[4..], [2, 3, 1, 2, 4]);
    // Previous goes back to the chorus it came from.
    press(cx, &opened, "left");
    assert_eq!(slides(&core).last(), Some(&2));
    press(cx, &opened, "right");
    assert_eq!(slides(&core).last(), Some(&4), "going back loses nothing");

    // Something else on the screens: no choices, and no keys of theirs.
    core.push(LyricsFeed::OnScreen(false));
    cx.run_until_parked();
    assert!(!exists(cx, &opened, song_ids::UP_NEXT));
    let before = slides(&core).len();
    press(cx, &opened, "b");
    press(cx, &opened, "r");
    assert_eq!(slides(&core).len(), before);
}

#[gpui_kit::test]
fn the_bar_goes_live_by_click_and_names_the_next_song(cx: &mut TestAppContext) {
    let core = hymn_core();
    let opened = open(cx, core.clone());
    act(cx, &opened, |m, cx| m.select_setlist("p".into(), cx));
    act(cx, &opened, |m, cx| m.push_slide("h".into(), 0, cx));
    assert!(!exists(cx, &opened, song_ids::AGAIN), "one slide stays up");
    click(cx, &opened, song_ids::NEXT);
    assert_eq!(slides(&core), [0, 1]);
    assert!(exists(cx, &opened, song_ids::AGAIN));
    // The bridge is the likeliest jump from the chorus.
    click(cx, &opened, &song_ids::choice(0));
    assert_eq!(slides(&core), [0, 1, 5]);
    let next = read(cx, &opened, |m| m.up_next().unwrap().next.unwrap());
    assert_eq!(
        (next.label.as_str(), next.words.as_str()),
        ("Yonder", "one")
    );
    assert_eq!(told(&core), Some(("y".into(), 0)));
    // Another song opened: its keys are not the live song's.
    act(cx, &opened, |m, cx| m.select_song("y".into(), cx));
    let others = read(cx, &opened, |m| m.up_next().unwrap().others);
    assert!(others.iter().all(|c| c.key.is_none()));
    click(cx, &opened, song_ids::NEXT);
    assert_eq!(pushes(&core).last(), Some(&("y".to_string(), 0)));
}

#[gpui_kit::test]
fn hotkeys_off_silences_the_up_next_letters(cx: &mut TestAppContext) {
    let core = hymn_core();
    let opened = open_song(cx, core.clone(), "h");
    focus_song(cx, &opened);
    press(cx, &opened, "right");
    press(cx, &opened, "right");
    click(cx, &opened, song_ids::HOTKEYS);
    let up = read(cx, &opened, |m| m.up_next().unwrap());
    assert!(up.again.unwrap().key.is_none());
    assert!(up.others.iter().all(|c| c.key.is_none()));
    press(cx, &opened, "r");
    press(cx, &opened, "b");
    assert_eq!(slides(&core), [0, 1], "no letter sends a slide");
    press(cx, &opened, "right");
    assert_eq!(slides(&core), [0, 1, 2], "Next still works");
}
