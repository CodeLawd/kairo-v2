//! UI integration tests for the booth (prompt 077), driven by a scripted
//! core: suggestion cards and the paint trace, the clicker, auto-present,
//! retranslation, recovery, the activation prompt, the queue, the
//! service records and the program panels.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions, px,
    size,
};
use kairo_domain::program::PresentationSettings;
use kairo_domain::scripture::live_progress::PassageFollowState;
use kairo_domain::scripture::{
    PendingAutoPresent, ScriptureResult, ScriptureRowTranslation, ScriptureSuggestion,
    ScriptureVerse,
};
use kairo_domain::services::{ServiceCommand, ServiceSnapshot};
use kairo_domain::status::ResilienceStatus;
use kairo_domain::transcript::TranscriptResult;
use serde_json::json;
use ui_operator::booth::backend::{
    BoothAnswer, BoothCall, BoothFeed, BoothSnapshot, FeedSink, Licence, Listening, Reply,
};
use ui_operator::booth::text::manual_suggestion;
use ui_operator::booth::{
    Booth, BoothBackend, BoothEvent, BoothViews, Sending, ToolTab, detected, queue,
};

// ─── The scripted core ──────────────────────────────────────────────────────

type Script = Box<dyn Fn(&BoothCall) -> Option<Result<BoothAnswer, String>> + Send>;

#[derive(Default)]
struct State {
    snapshot: BoothSnapshot,
    calls: Vec<BoothCall>,
    marks: Vec<String>,
    sink: Option<FeedSink>,
    presentation_saved: usize,
    /// Answers by call; `None` keeps the request waiting.
    script: Option<Script>,
    waiting: Vec<(BoothCall, Reply)>,
}

struct Core(Mutex<State>);

impl Core {
    fn new(snapshot: BoothSnapshot) -> Arc<Self> {
        Arc::new(Self(Mutex::new(State {
            snapshot,
            ..Default::default()
        })))
    }
    fn script(
        &self,
        f: impl Fn(&BoothCall) -> Option<Result<BoothAnswer, String>> + Send + 'static,
    ) {
        self.0.lock().unwrap().script = Some(Box::new(f));
    }
    fn push(&self, feed: BoothFeed) {
        let sink = self.0.lock().unwrap().sink.clone().expect("listening");
        sink(feed);
    }
    fn calls(&self) -> Vec<BoothCall> {
        self.0.lock().unwrap().calls.clone()
    }
    fn marks(&self) -> Vec<String> {
        self.0.lock().unwrap().marks.clone()
    }
}

impl BoothBackend for Core {
    fn snapshot(&self) -> BoothSnapshot {
        self.0.lock().unwrap().snapshot.clone()
    }
    fn listen(&self, sink: FeedSink) -> Listening {
        self.0.lock().unwrap().sink = Some(sink);
        Box::new(())
    }
    fn call(&self, call: BoothCall, reply: Reply) {
        let mut state = self.0.lock().unwrap();
        state.calls.push(call.clone());
        let answer = match &state.script {
            Some(script) => script(&call),
            None => Some(Ok(BoothAnswer::Done)),
        };
        match answer {
            Some(answer) => {
                drop(state);
                reply(answer);
            }
            None => state.waiting.push((call, reply)),
        }
    }
    fn mark_rendered(&self, correlation_id: &str) {
        self.0.lock().unwrap().marks.push(correlation_id.into());
    }
    fn save_presentation(&self, _: PresentationSettings) {
        self.0.lock().unwrap().presentation_saved += 1;
    }
}

// ─── Fixtures ───────────────────────────────────────────────────────────────

fn verse(book: &str, chapter: f64, n: f64, text: &str) -> ScriptureVerse {
    serde_json::from_value(json!({"book": book, "chapter": chapter, "verse": n, "text": text}))
        .expect("verse")
}

fn detection(id: &str, reference: &str, text: &str) -> ScriptureSuggestion {
    let (book, rest) = reference.rsplit_once(' ').unwrap();
    let (c, v) = rest.split_once(':').unwrap();
    let mut s = manual_suggestion(
        id.into(),
        reference.into(),
        vec![verse(book, c.parse().unwrap(), v.parse().unwrap(), text)],
        "KJV".into(),
    );
    s.source = kairo_domain::scripture::SuggestionSource::Auto;
    s.correlation_id = Some(format!("trace-{id}"));
    s
}

fn service(id: &str, status: &str) -> ServiceSnapshot {
    serde_json::from_value(json!({
        "activeId": id,
        "services": [{
            "id": id, "title": "", "speaker": "", "createdAt": 1_700_000_000_000.0_f64,
            "endedAt": null, "status": status, "transcript": [], "scriptures": [],
            "notes": [], "nuggets": [], "analysisError": null,
            "upload": {"status": "idle", "sermonId": null, "attempts": 0, "lastAttemptAt": null, "error": null, "retryable": true}
        }]
    }))
    .expect("service")
}

fn no_service() -> ServiceSnapshot {
    serde_json::from_value(json!({"activeId": null, "services": []})).expect("snapshot")
}

fn transcript(id: &str, text: &str) -> TranscriptResult {
    serde_json::from_value(json!({
        "id": id, "text": text, "words": [], "isFinal": true, "timestamp": 1.0, "duration": 1.0
    }))
    .expect("transcript")
}

fn resilience(recovery: bool, stt: &str) -> ResilienceStatus {
    serde_json::from_value(json!({
        "overallHealth": "ALL_GOOD", "internetConnected": true, "claudeFallbackActive": false,

        "detectorFallbackReason": null, "recoverySessionAvailable": recovery,
        "health": [{"service": "stt", "status": stt, "lastUpdated": 0.0}]
    }))
    .expect("resilience")
}

// ─── Harness ────────────────────────────────────────────────────────────────

struct Opened {
    handle: AnyWindowHandle,
    views: BoothViews,
    events: Arc<Mutex<Vec<BoothEvent>>>,
}

impl Opened {
    fn booth(&self) -> &Entity<Booth> {
        &self.views.booth
    }
}

fn open(cx: &mut TestAppContext, core: Arc<Core>) -> Opened {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kairo_ui_kit::init(kairo_ui_kit::Appearance::Dark, cx);
    });
    let slot: Arc<Mutex<Option<BoothViews>>> = Default::default();
    let out = slot.clone();
    let handle = cx
        .update(|cx| {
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
                    let views = BoothViews::new(core, window, cx);
                    let root = views.detected.clone();
                    let transcript = views.transcript.clone();
                    let toolbox = views.toolbox.clone();
                    *out.lock().unwrap() = Some(views);
                    cx.new(|_| Root {
                        root,
                        transcript,
                        toolbox,
                    })
                },
            )
        })
        .expect("open")
        .0;
    let views = slot.lock().unwrap().take().unwrap();
    let events: Arc<Mutex<Vec<BoothEvent>>> = Default::default();
    let seen = events.clone();
    cx.update(|cx| {
        cx.subscribe(&views.booth, move |_, e: &BoothEvent, _| {
            seen.lock().unwrap().push(e.clone())
        })
        .detach()
    });
    let opened = Opened {
        handle,
        views,
        events,
    };
    draw(cx, &opened);
    opened
}

/// The three booth views side by side, as the workspace lays them out.
struct Root {
    root: Entity<detected::DetectedPanel>,
    transcript: Entity<ui_operator::booth::transcript::TranscriptPanel>,
    toolbox: Entity<ui_operator::booth::toolbox::Toolbox>,
}
impl gpui_kit::Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement, Styled};
        gpui_kit::component::h_flex()
            .size_full()
            .child(
                gpui_kit::div()
                    .w(px(320.))
                    .h_full()
                    .child(self.transcript.clone()),
            )
            .child(gpui_kit::div().flex_1().h_full().child(self.root.clone()))
            .child(
                gpui_kit::div()
                    .w(px(360.))
                    .h_full()
                    .child(self.toolbox.clone()),
            )
    }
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

fn press(cx: &mut TestAppContext, opened: &Opened, key: &'static str) {
    cx.update_window(opened.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    cx.run_until_parked();
}

fn base() -> BoothSnapshot {
    BoothSnapshot {
        services: Some(service("svc-1", "live")),
        default_translation: "KJV".into(),
        shortcuts: Default::default(),
        ..Default::default()
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[gpui_kit::test]
fn a_suggestion_is_painted_then_its_trace_closes(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    assert!(exists(cx, &opened, detected::ids::EMPTY));

    core.push(BoothFeed::Suggestion(detection(
        "s1",
        "John 3:16",
        "For God so loved",
    )));
    draw(cx, &opened);
    assert!(exists(cx, &opened, &detected::ids::row("s1")));
    // The mark is not stamped on arrival: it waits for the frame after the
    // paint, as the source's two rAFs did. (The test platform runs no
    // platform frames, so the stamp itself is checked in the app.)
    assert!(core.marks().is_empty());
    assert_eq!(cx.read(|cx| opened.booth().read(cx).marks_in_flight()), 1);
    assert!(!exists(cx, &opened, detected::ids::EMPTY));
}

#[gpui_kit::test]
fn a_retracted_suggestion_leaves_the_list(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "s1",
        "John 3:16",
        "For God so loved",
    )));
    draw(cx, &opened);
    let mut gone = detection("s1", "John 3:16", "For God so loved");
    gone.retracted = Some(true);
    core.push(BoothFeed::Suggestion(gone));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, &detected::ids::row("s1")));
    // A retraction is not painted, so it adds no trace.
    draw(cx, &opened);
    assert_eq!(cx.read(|cx| opened.booth().read(cx).marks_in_flight()), 1);
}

#[gpui_kit::test]
fn rapid_clicker_presses_walk_the_list_and_stop_at_its_ends(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    cx.update_window(opened.handle, |_, window, _| window.activate_window())
        .unwrap();
    for (id, r) in [
        ("a", "Psalm 23:1"),
        ("b", "John 3:16"),
        ("c", "Romans 8:28"),
    ] {
        core.push(BoothFeed::Suggestion(detection(id, r, "text")));
    }
    draw(cx, &opened);
    let visible = cx.read(|cx| opened.booth().read(cx).visible_ids());
    assert_eq!(visible.len(), 3);
    for _ in 0..10 {
        press(cx, &opened, "pagedown");
    }
    let selected = cx.read(|cx| opened.booth().read(cx).selected().map(str::to_owned));
    assert_eq!(selected.as_deref(), visible.last().map(String::as_str));
    for _ in 0..10 {
        press(cx, &opened, "pageup");
    }
    let selected = cx.read(|cx| opened.booth().read(cx).selected().map(str::to_owned));
    assert_eq!(selected.as_deref(), visible.first().map(String::as_str));
    // Selection alone presents nothing.
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::Approve(_)))
    );
}

#[gpui_kit::test]
fn after_a_card_press_the_clicker_presents_each_step(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    cx.update_window(opened.handle, |_, window, _| window.activate_window())
        .unwrap();
    for (id, r) in [("a", "Psalm 23:1"), ("b", "John 3:16")] {
        core.push(BoothFeed::Suggestion(detection(id, r, "text")));
    }
    draw(cx, &opened);
    let visible = cx.read(|cx| opened.booth().read(cx).visible_ids());
    click(cx, &opened, &detected::ids::verse_text(&visible[0]));
    cx.update(|cx| {
        opened
            .booth()
            .update(cx, |b, _| b.set_cards_in_control(true))
    });
    cx.read(|cx| {
        let b = opened.booth().read(cx);
        let (id, command) = b.next_up().expect("the arrow sends the second verse");
        assert_eq!(id, visible[1], "so the second verse says Next");
        assert_eq!(b.key_for(command).as_deref(), Some("→"));
    });
    press(cx, &opened, "pagedown");
    let approved: Vec<String> = core
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            BoothCall::Approve(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(approved, vec![visible[0].clone(), visible[1].clone()]);
}

#[gpui_kit::test]
fn clicking_a_detected_card_presents_it_without_triggering_on_action_buttons(
    cx: &mut TestAppContext,
) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "s1",
        "John 3:16",
        "For God so loved the world",
    )));
    draw(cx, &opened);

    let group_id = cx.read(|cx| opened.booth().read(cx).groups()[0].id.clone());

    // Action buttons inside the card do not present the verse.
    click(cx, &opened, &detected::ids::queue(&group_id));
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::Approve(_))),
        "queueing a card must not present it"
    );

    // Clicking the card itself presents the verse directly.
    click(cx, &opened, &detected::ids::row(&group_id));
    let approved: Vec<String> = core
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            BoothCall::Approve(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(approved, vec!["s1".to_string()]);
}

#[gpui_kit::test]
fn shortcuts_stand_down_while_the_operator_types(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection("a", "John 3:16", "text")));
    draw(cx, &opened);
    let used = cx.update(|cx| {
        opened.booth().update(cx, |b, cx| {
            b.handle_key("pagedown", Default::default(), true, cx)
        })
    });
    assert!(!used);
    let used = cx.update(|cx| {
        opened.booth().update(cx, |b, cx| {
            let held = ui_operator::booth::KeyModifiers {
                repeat: true,
                ..Default::default()
            };
            b.handle_key("pagedown", held, false, cx)
        })
    });
    assert!(!used, "a held key does not repeat");
}

#[gpui_kit::test]
fn a_function_key_shortcut_runs_its_command(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.shortcuts.clear = Some(vec!["F2".into()]);
    let core = Core::new(snapshot);
    let opened = open(cx, core.clone());
    let used = cx.update(|cx| {
        opened.booth().update(cx, |b, cx| {
            b.handle_key("f2", Default::default(), false, cx)
        })
    });
    assert!(used);
    assert!(core.calls().contains(&BoothCall::ClearText));
}

#[gpui_kit::test]
fn an_auto_present_countdown_lands_on_screen(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "a",
        "John 3:16",
        "For God",
    )));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as f64;
    core.push(BoothFeed::PendingAuto(PendingAutoPresent {
        suggestion_id: "a".into(),
        reference: "John 3:16".into(),
        expires_at: now + 3000.0,
    }));
    draw(cx, &opened);
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).pending_auto().len()),
        1
    );
    cx.executor().advance_clock(Duration::from_secs(4));
    draw(cx, &opened);
    let booth = cx.read(|cx| {
        let b = opened.booth().read(cx);
        (b.pending_auto().len(), b.projection().cloned())
    });
    assert_eq!(booth.0, 0);
    assert_eq!(booth.1, None, "only the program says a verse is live");
}

/// An answer for `Approve` the test gives later.
fn holding_approve(core: &Core) {
    core.script(|call| match call {
        BoothCall::Approve(_) | BoothCall::PresentDirectly(_) => None,
        _ => Some(Ok(BoothAnswer::Done)),
    });
}

fn answer(core: &Core, result: Result<BoothAnswer, String>) {
    let (_, reply) = core.0.lock().unwrap().waiting.remove(0);
    reply(result);
}

#[gpui_kit::test]
fn a_verse_is_live_only_once_it_was_sent(cx: &mut TestAppContext) {
    let core = Core::new(base());
    holding_approve(&core);
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection("a", "John 3:16", "For")));
    draw(cx, &opened);
    let booth = opened.booth().clone();
    let state = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let b = booth.read(cx);
            (b.projection().is_some(), b.sending("a").cloned())
        })
    };
    cx.update(|cx| booth.update(cx, |b, cx| b.approve("a", cx)));
    draw(cx, &opened);
    assert_eq!(state(cx), (false, Some(Sending::Waiting("a".into()))));
    // The core lost the card: the verse itself is sent instead.
    answer(&core, Err("gone".into()));
    draw(cx, &opened);
    assert!(matches!(
        core.calls().last(),
        Some(BoothCall::PresentDirectly(_))
    ));
    answer(&core, Err("no".into()));
    draw(cx, &opened);
    assert_eq!(state(cx), (false, Some(Sending::Failed("a".into()))));
    cx.update(|cx| booth.update(cx, |b, cx| b.approve("a", cx)));
    answer(&core, Ok(BoothAnswer::Done));
    draw(cx, &opened);
    assert_eq!(state(cx), (true, None));
}

#[gpui_kit::test]
fn a_failed_clear_keeps_the_verse_marked_live(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| {
        Some(match call {
            BoothCall::ClearText => Err("no".into()),
            _ => Ok(BoothAnswer::Done),
        })
    });
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection("a", "John 3:16", "For")));
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.approve("a", cx)));
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.clear_text(cx)));
    draw(cx, &opened);
    assert!(cx.read(|cx| opened.booth().read(cx).projection().is_some()));
    assert!(matches!(
        opened.events.lock().unwrap().last(),
        Some(BoothEvent::Toast(_))
    ));
}

#[gpui_kit::test]
fn the_keys_belong_to_the_operator_page(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    cx.update_window(opened.handle, |_, window, _| window.activate_window())
        .unwrap();
    for (id, r) in [("a", "Psalm 23:1"), ("b", "John 3:16")] {
        core.push(BoothFeed::Suggestion(detection(id, r, "text")));
    }
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, _| b.set_keys_on(false)));
    for key in ["space", "delete", "escape"] {
        press(cx, &opened, key);
    }
    assert!(!core.calls().iter().any(|c| matches!(
        c,
        BoothCall::Approve(_) | BoothCall::ClearText | BoothCall::Dismiss(_)
    )));
    // Back on the page, Esc dismisses the picked verse, not the newest one.
    cx.update(|cx| opened.booth().update(cx, |b, _| b.set_keys_on(true)));
    press(cx, &opened, "pagedown");
    press(cx, &opened, "pagedown");
    let (picked, next) = cx.read(|cx| {
        let b = opened.booth().read(cx);
        (b.selected().map(str::to_owned), b.next_up().map(|n| n.0))
    });
    assert_eq!(picked, next, "the verse Space sends is the picked one");
    press(cx, &opened, "escape");
    assert_eq!(core.calls().last(), picked.map(BoothCall::Dismiss).as_ref());
}

#[gpui_kit::test]
fn dismissing_clears_a_pending_countdown(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "a",
        "John 3:16",
        "For God",
    )));
    core.push(BoothFeed::PendingAuto(
        serde_json::from_value(
            json!({"suggestionId": "a", "reference": "John 3:16", "expiresAt": 9e15}),
        )
        .unwrap(),
    ));
    draw(cx, &opened);
    click(cx, &opened, &detected::ids::dismiss("a"));
    let b = cx.read(|cx| {
        let b = opened.booth().read(cx);
        (b.suggestions().len(), b.pending_auto().len())
    });
    assert_eq!(b, (0, 0));
    assert!(core.calls().contains(&BoothCall::Dismiss("a".into())));
}

#[gpui_kit::test]
fn retranslation_is_all_or_nothing(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "a",
        "John 3:16",
        "For God",
    )));
    draw(cx, &opened);
    core.script(|call| match call {
        BoothCall::Retranslate { .. } => Some(Err(
            "Error invoking remote method 'scripture:retranslate': Error: NIV is not installed"
                .into(),
        )),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    core.push(BoothFeed::RetranslateRow(
        serde_json::from_value(json!({"passageId": "a", "translation": "NIV"})).unwrap(),
    ));
    draw(cx, &opened);
    let toast = opened
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e, BoothEvent::Toast(t) if t == "NIV is not installed"));
    assert!(toast, "the main-process prefix is stripped");
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).suggestions()[0].translation.clone()),
        "KJV"
    );

    core.script(|call| match call {
        BoothCall::Retranslate {
            suggestion,
            translation,
        } => {
            let mut s = suggestion.clone();
            s.translation = translation.clone();
            Some(Ok(BoothAnswer::Suggestion(s)))
        }
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let row: ScriptureRowTranslation =
        serde_json::from_value(json!({"passageId": "a", "translation": "ESV"})).unwrap();
    core.push(BoothFeed::RetranslateRow(row));
    draw(cx, &opened);
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).suggestions()[0].translation.clone()),
        "ESV"
    );
}

#[gpui_kit::test]
fn the_recovery_prompt_restores_or_discards(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    // The banner slides in; clicks land on its resting place.
    cx.update(|cx| kairo_ui_kit::set_reduced_motion(true, cx));
    assert!(!exists(cx, &opened, detected::ids::RESTORE));
    core.push(BoothFeed::Resilience(resilience(true, "ok")));
    draw(cx, &opened);
    click(cx, &opened, detected::ids::RESTORE);
    click(cx, &opened, detected::ids::DISCARD);
    let calls = core.calls();
    assert!(calls.contains(&BoothCall::RestoreSession));
    assert!(calls.contains(&BoothCall::DiscardSession));
}

fn listening(core: &Core) {
    core.push(BoothFeed::Status(
        serde_json::from_value(json!({
            "running": true, "autoMode": false, "health": [], "totalPresentations": 0
        }))
        .expect("status"),
    ));
}

#[gpui_kit::test]
fn idle_engine_respects_the_saved_automation_setting(cx: &mut TestAppContext) {
    for enabled in [true, false] {
        let mut snapshot = base();
        snapshot.automation.auto_mode = enabled;
        let idle = serde_json::from_value(json!({
            "running": false, "autoMode": !enabled, "health": [], "totalPresentations": 0
        }))
        .unwrap();
        snapshot.status = Some(idle);
        let core = Core::new(snapshot.clone());
        let opened = open(cx, core.clone());
        core.push(BoothFeed::Status(snapshot.status.unwrap()));
        draw(cx, &opened);
        assert_eq!(cx.read(|cx| opened.booth().read(cx).auto_mode()), enabled);
        listening(&core);
        draw(cx, &opened);
        assert!(!cx.read(|cx| opened.booth().read(cx).auto_mode()));
    }
}

#[gpui_kit::test]
fn a_degraded_stt_shows_reconnecting(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    listening(&core);
    core.push(BoothFeed::Resilience(resilience(false, "degraded")));
    draw(cx, &opened);
    assert!(exists(
        cx,
        &opened,
        ui_operator::booth::transcript::ids::RECONNECTING
    ));
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).listen_state()),
        ui_operator::booth::ListenState::Reconnecting
    );
}

#[gpui_kit::test]
fn a_weak_connection_warns_while_listening_only(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let mut weak = resilience(false, "degraded");
    weak.health[0].last_error = Some(kairo_domain::status::WEAK_CONNECTION.into());
    core.push(BoothFeed::Resilience(weak));
    draw(cx, &opened);
    let id = ui_operator::booth::transcript::ids::RECONNECTING;
    assert!(!exists(cx, &opened, id), "not while stopped");
    listening(&core);
    draw(cx, &opened);
    assert!(exists(cx, &opened, id));
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).listen_state()),
        ui_operator::booth::ListenState::WeakConnection
    );
}

#[gpui_kit::test]
fn an_interrupted_microphone_warns_and_listening_shows_when_well(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    listening(&core);
    core.push(BoothFeed::Resilience(resilience(false, "ok")));
    draw(cx, &opened);
    let banner = ui_operator::booth::transcript::ids::RECONNECTING;
    let state = ui_operator::booth::transcript::ids::LISTEN_STATE;
    assert!(!exists(cx, &opened, banner), "no banner when all is well");
    assert!(
        exists(cx, &opened, state),
        "the header says it is listening"
    );
    let mut mic = resilience(false, "ok");
    mic.health.push(
        serde_json::from_value(
            json!({"service": "audio", "status": "degraded", "lastUpdated": 0.0}),
        )
        .expect("audio"),
    );
    core.push(BoothFeed::Resilience(mic));
    draw(cx, &opened);
    assert!(exists(cx, &opened, banner));
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).listen_state()),
        ui_operator::booth::ListenState::MicInterrupted
    );
}

#[gpui_kit::test]
fn listening_without_transcription_asks_for_activation_then_starts(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.services = Some(no_service());
    let core = Core::new(snapshot);
    core.script(|call| match call {
        BoothCall::Service(ServiceCommand::Start) => {
            Some(Ok(BoothAnswer::Services(service("svc-9", "live"))))
        }
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    click(cx, &opened, ui_operator::booth::transcript::ids::START);
    assert!(opened.events.lock().unwrap().iter().any(|e| matches!(e,
        BoothEvent::OpenActivation { description, .. } if description.starts_with("Activate this computer"))));
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::StartListening { .. }))
    );

    core.push(BoothFeed::Licence(Licence {
        activated: true,
        deepgram: true,
    }));
    draw(cx, &opened);
    assert!(
        opened
            .events
            .lock()
            .unwrap()
            .contains(&BoothEvent::CloseActivation)
    );
    let calls = core.calls();
    let start = calls
        .iter()
        .position(|c| *c == BoothCall::Service(ServiceCommand::Start));
    let listen = calls
        .iter()
        .position(|c| matches!(c, BoothCall::StartListening { auto_mode: true }));
    assert!(
        start.is_some() && listen > start,
        "a service opens before listening: {calls:?}"
    );
    assert!(cx.read(|cx| opened.booth().read(cx).transcribing()));
}

#[gpui_kit::test]
fn an_activated_computer_without_transcription_fetches_the_licence_again(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.services = Some(no_service());
    let core = Core::new(snapshot);
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Licence(Licence {
        activated: true,
        deepgram: false,
    }));
    draw(cx, &opened);
    assert!(!core.calls().contains(&BoothCall::RefreshLicence));
    click(cx, &opened, ui_operator::booth::transcript::ids::START);
    assert!(core.calls().contains(&BoothCall::RefreshLicence));
}

#[gpui_kit::test]
fn transcript_lines_show_only_while_a_service_is_open(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.services = Some(no_service());
    let core = Core::new(snapshot);
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Transcript(transcript("t1", "ignored")));
    draw(cx, &opened);
    assert!(cx.read(|cx| opened.booth().read(cx).segments().is_empty()));
    core.push(BoothFeed::Services(service("svc-1", "live")));
    core.push(BoothFeed::Interim("for god so".into()));
    draw(cx, &opened);
    assert!(exists(cx, &opened, "transcript-interim"));
    core.push(BoothFeed::Transcript(transcript(
        "t2",
        "For God so loved the world",
    )));
    draw(cx, &opened);
    let b = cx.read(|cx| {
        (
            opened.booth().read(cx).segments().len(),
            opened.booth().read(cx).interim().to_owned(),
        )
    });
    assert_eq!(b, (1, String::new()));
}

#[gpui_kit::test]
fn search_results_stage_once_and_present_verse_by_verse(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let range = ScriptureResult {
        reference: "John 1:1-2".into(),
        translation: "KJV".into(),
        verses: vec![
            verse("John", 1.0, 1.0, "In the beginning"),
            verse("John", 1.0, 2.0, "The same was"),
        ],
    };
    cx.update(|cx| {
        opened.booth().update(cx, |b, cx| {
            b.enqueue_results(vec![range.clone()], cx);
            b.enqueue_results(vec![range.clone()], cx);
        })
    });
    draw(cx, &opened);
    let queue = cx.read(|cx| opened.booth().read(cx).queue().to_vec());
    assert_eq!(queue.len(), 1, "the same passage twice is a misclick");
    assert_eq!(queue[0].verses.len(), 2, "a range stays one row");
    click(cx, &opened, &queue::ids::chip(&queue[0].id, 1));
    let calls = core.calls();
    let registered = calls.iter().find_map(|c| match c {
        BoothCall::Register(s) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(registered.map(|s| s.verses.len()), Some(1));
    assert!(calls.iter().any(|c| matches!(c, BoothCall::Approve(_))));
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).projection().map(|p| p.0.clone())),
        Some("John 1:2".to_owned()),
        "the second verse goes up alone"
    );
}

/// Enter before the live suggestions arrive: the hits come back inside the
/// booth's own update, and staging them there crashed Kairo.
#[gpui_kit::test]
fn a_submitted_queue_search_stages_its_hits(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let hit = ScriptureResult {
        reference: "Psalm 103:8".into(),
        translation: "NKJV".into(),
        verses: vec![verse("Psalm", 103.0, 8.0, "The Lord is merciful")],
    };
    core.script(move |call| match call {
        BoothCall::Search { .. } => Some(Ok(BoothAnswer::Results(vec![hit.clone()]))),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core);
    let search = cx.read(|cx| {
        opened
            .views
            .toolbox
            .read(cx)
            .queue()
            .read(cx)
            .search()
            .clone()
    });
    cx.update_window(opened.handle, |_, window, cx| {
        search.update(cx, |s, cx| s.run("compassionate".into(), window, cx))
    })
    .unwrap();
    draw(cx, &opened);
    let queue = cx.read(|cx| opened.booth().read(cx).queue().to_vec());
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].reference, "Psalm 103:8");
}

#[gpui_kit::test]
fn a_failed_queue_search_says_so(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| match call {
        BoothCall::Search { .. } => Some(Ok(BoothAnswer::Results(Vec::new()))),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    let search = cx.read(|cx| {
        opened
            .views
            .toolbox
            .read(cx)
            .queue()
            .read(cx)
            .search()
            .clone()
    });
    cx.update_window(opened.handle, |_, window, cx| {
        search.update(cx, |s, cx| s.run("nothing like this".into(), window, cx))
    })
    .unwrap();
    draw(cx, &opened);
    assert_eq!(
        cx.read(|cx| search.read(cx).error().map(str::to_owned)),
        Some("No match — try \u{201c}John 3:16\u{201d} or a short phrase.".to_owned())
    );
}

#[gpui_kit::test]
fn ending_a_service_saves_it_with_its_name(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| match call {
        BoothCall::Service(ServiceCommand::End { .. }) => {
            Some(Ok(BoothAnswer::Services(no_service())))
        }
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    // The session bar shows once something is under way.
    assert!(exists(cx, &opened, ui_operator::booth::service::ids::END));
    click(cx, &opened, ui_operator::booth::service::ids::END);
    assert!(exists(cx, &opened, ui_operator::booth::service::ids::SAVE));
    click(cx, &opened, ui_operator::booth::service::ids::SAVE);
    assert!(core.calls().iter().any(|c| matches!(c,
        BoothCall::Service(ServiceCommand::End { title, plan_id: None, .. }) if title.is_empty())));
    assert!(!exists(cx, &opened, ui_operator::booth::service::ids::SAVE));
}

#[gpui_kit::test]
fn a_failed_end_keeps_the_dialog_with_the_error(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| match call {
        BoothCall::Service(ServiceCommand::End { .. }) => Some(Err("Disk full".into())),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    click(cx, &opened, ui_operator::booth::service::ids::END);
    click(cx, &opened, ui_operator::booth::service::ids::SAVE);
    assert!(exists(cx, &opened, ui_operator::booth::service::ids::ERROR));
    assert!(exists(cx, &opened, ui_operator::booth::service::ids::SAVE));
}

#[gpui_kit::test]
fn timers_start_and_stage_messages_send(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.presentation = Some(PresentationSettings::default());
    let core = Core::new(snapshot);
    let opened = open(cx, core.clone());
    cx.update(|cx| {
        opened
            .booth()
            .update(cx, |b, cx| b.set_tab(ToolTab::Timers, cx))
    });
    draw(cx, &opened);
    let id = cx.read(|cx| opened.booth().read(cx).presentation().timers[0].id.clone());
    click(
        cx,
        &opened,
        &ui_operator::booth::toolbox::ids::timer_play(&id),
    );
    assert!(core.calls().contains(&BoothCall::TimerStart(id.clone())));
    click(cx, &opened, ui_operator::booth::toolbox::ids::NEW_TIMER);
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).presentation().timers.len()),
        2
    );
    assert!(core.0.lock().unwrap().presentation_saved >= 1);
}

#[gpui_kit::test]
fn a_failed_program_request_is_reported(cx: &mut TestAppContext) {
    let mut snapshot = base();
    snapshot.presentation = Some(PresentationSettings::default());
    let core = Core::new(snapshot);
    core.script(|call| match call {
        BoothCall::TimerStart(_) => Some(Err("No screens on".into())),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    cx.update(|cx| {
        opened
            .booth()
            .update(cx, |b, cx| b.set_tab(ToolTab::Timers, cx))
    });
    draw(cx, &opened);
    let id = cx.read(|cx| opened.booth().read(cx).presentation().timers[0].id.clone());
    click(
        cx,
        &opened,
        &ui_operator::booth::toolbox::ids::timer_play(&id),
    );
    assert!(
        opened
            .events
            .lock()
            .unwrap()
            .contains(&BoothEvent::Alert("No screens on".into()))
    );
}

#[gpui_kit::test]
fn the_toolbox_tabs_switch_panels(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    for tab in ToolTab::ALL {
        click(
            cx,
            &opened,
            &ui_operator::booth::toolbox::ids::tab(tab.id()),
        );
        assert_eq!(cx.read(|cx| opened.booth().read(cx).tab()), tab);
    }
    click(cx, &opened, &ui_operator::booth::toolbox::ids::tab("show"));
    assert!(exists(
        cx,
        &opened,
        ui_operator::booth::toolbox::ids::PROPS_EMPTY
    ));
    click(cx, &opened, &ui_operator::booth::toolbox::ids::tab("live"));
    assert!(exists(
        cx,
        &opened,
        ui_operator::booth::toolbox::ids::CAMERA_ACCESS
    ));
}

#[gpui_kit::test]
fn suggestion_arrival_paints_within_one_frame(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    for i in 0..20 {
        core.push(BoothFeed::Suggestion(detection(
            &format!("s{i}"),
            &format!("Psalm {}:1", i + 1),
            "text",
        )));
        // One frame after the event reaches the UI, the card is there.
        draw(cx, &opened);
        assert!(exists(cx, &opened, &detected::ids::row(&format!("s{i}"))));
    }
}

// ─── Automation ─────────────────────────────────────────────────────────────

const VERSE_ONE: &str = "Drink water from your own cistern and running water from your own well";
const VERSE_TWO: &str = "Should your fountains be dispersed abroad streams of water in the streets";

/// A two-verse passage, Proverbs 5:15–16, as detection sends it.
fn passage() -> [ScriptureSuggestion; 2] {
    let card = |id: &str, n: f64, text: &str| {
        let mut s = detection(id, &format!("Proverbs 5:{n}"), text);
        s.passage_id = Some("prov-5".into());
        s.passage_index = Some(n - 15.0);
        s.passage_length = Some(2.0);
        s
    };
    [card("p15", 15.0, VERSE_ONE), card("p16", 16.0, VERSE_TWO)]
}

fn progress(index: f64, read_to: Option<f64>) -> BoothFeed {
    BoothFeed::Follow(Some(PassageFollowState {
        passage_id: "prov-5".into(),
        current_index: index,
        matched_token_indexes: Vec::new(),
        read_to,
        heard_count: read_to,
    }))
}

#[gpui_kit::test]
fn the_reading_prompt_is_scoped_to_the_current_passage(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let [first, _] = passage();
    core.push(BoothFeed::Suggestion(first));
    let mut offer = kairo_domain::scripture::live_progress::ReadingOffer {
        passage_id: "prov-5".into(),
        reference: "Proverbs 5:15".into(),
        upcoming: vec![
            verse("Proverbs", 5., 16., VERSE_TWO),
            verse("Proverbs", 5., 17., "Next words"),
        ],
        approved: false,
    };
    core.push(BoothFeed::Reading(Some(offer.clone())));
    draw(cx, &opened);
    assert_eq!(cx.read(|cx| opened.booth().read(cx).suggestions().len()), 1);
    click(cx, &opened, detected::ids::FOLLOW_READING);
    assert!(core.calls().contains(&BoothCall::ChooseReading {
        passage: "prov-5".into(),
        follow: true
    }));
    offer.approved = true;
    core.push(BoothFeed::Reading(Some(offer)));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, detected::ids::FOLLOW_READING));
    click(cx, &opened, detected::ids::STAY);
    assert!(core.calls().contains(&BoothCall::ChooseReading {
        passage: "prov-5".into(),
        follow: false
    }));
    click(cx, &opened, detected::ids::CLEAR_READING);
    assert!(core.calls().contains(&BoothCall::ClearText));
    core.push(BoothFeed::Reading(None));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "reading-offer"));
}

#[gpui_kit::test]
fn loading_then_following_a_single_verse_updates_the_same_row(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::LookingUp(Some("Proverbs 5:15  ·  NKJV".into())));
    draw(cx, &opened);
    assert!(exists(cx, &opened, detected::ids::LOOKUP));
    assert!(!exists(cx, &opened, detected::ids::EMPTY));
    let [mut first, mut next] = passage();
    first.passage_length = Some(1.0);
    next.source = kairo_domain::scripture::SuggestionSource::Manual;
    next.passage_reference = Some("Proverbs 5:15-16".into());
    core.push(BoothFeed::LookingUp(None));
    core.push(BoothFeed::Suggestion(first));
    core.push(progress(0.0, None));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, detected::ids::LOOKUP));
    core.push(progress(1.0, None));
    core.push(BoothFeed::Suggestion(next));
    draw(cx, &opened);
    assert!(exists(cx, &opened, &detected::ids::verse_text("p16")));
    assert!(exists(cx, &opened, &detected::ids::chip("p15")));
    assert_eq!(cx.read(|cx| opened.booth().read(cx).groups().len()), 1);
}

#[gpui_kit::test]
fn follow_progress_comes_from_the_core(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    for card in passage() {
        core.push(BoothFeed::Suggestion(card));
    }
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.approve("p15", cx)));
    core.push(BoothFeed::Transcript(transcript("t1", VERSE_ONE)));
    core.push(BoothFeed::Transcript(transcript("t2", VERSE_TWO)));
    draw(cx, &opened);
    assert!(
        !core.calls().contains(&BoothCall::Approve("p16".into())),
        "the booth never moves the screen on by itself"
    );
    core.push(progress(0.0, Some(5.0)));
    draw(cx, &opened);
    let follow = cx
        .read(|cx| opened.booth().read(cx).follow().cloned())
        .unwrap();
    assert_eq!((follow.current_index, follow.read_to), (0.0, Some(5.0)));
    core.push(progress(1.0, None));
    draw(cx, &opened);
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).selected().map(str::to_owned)),
        Some("p16".into()),
        "the card the core moved to is picked"
    );
    core.push(BoothFeed::Follow(None));
    draw(cx, &opened);
    assert!(cx.read(|cx| opened.booth().read(cx).follow().is_none()));
}

#[gpui_kit::test]
fn the_operators_pick_wins_over_follow_along(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    for card in passage() {
        core.push(BoothFeed::Suggestion(card));
    }
    let other = detection("j316", "John 3:16", "For God so loved the world");
    core.push(BoothFeed::Suggestion(other));
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.select("j316", cx)));
    core.push(progress(1.0, None));
    draw(cx, &opened);
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).selected().map(str::to_owned)),
        Some("j316".into()),
        "a card picked in another passage stays picked"
    );
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.approve("p15", cx)));
    draw(cx, &opened);
    assert!(core.calls().contains(&BoothCall::Approve("p15".into())));
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.dismiss("p16", cx)));
    draw(cx, &opened);
    assert!(core.calls().contains(&BoothCall::Dismiss("p16".into())));
}

#[gpui_kit::test]
fn end_pauses_listening_while_the_operator_decides(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    listening(&core);
    draw(cx, &opened);
    assert!(cx.read(|cx| opened.booth().read(cx).transcribing()));
    click(cx, &opened, ui_operator::booth::service::ids::END);
    assert!(
        core.calls().contains(&BoothCall::StopListening),
        "opening End stops listening"
    );
    assert!(!cx.read(|cx| opened.booth().read(cx).transcribing()));
}

#[gpui_kit::test]
fn retry_now_restarts_listening_from_the_notice(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Licence(Licence {
        activated: true,
        deepgram: true,
    }));
    listening(&core);
    let mut mic = resilience(false, "ok");
    mic.health.push(
        serde_json::from_value(
            json!({"service": "audio", "status": "degraded", "lastUpdated": 0.0}),
        )
        .expect("audio"),
    );
    core.push(BoothFeed::Resilience(mic));
    draw(cx, &opened);
    click(cx, &opened, ui_operator::booth::transcript::ids::RETRY);
    let calls = core.calls();
    assert!(calls.contains(&BoothCall::StopListening), "{calls:?}");
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, BoothCall::StartListening { .. })),
        "{calls:?}"
    );
}

#[gpui_kit::test]
fn the_speed_of_the_next_verse_is_an_automation_option(cx: &mut TestAppContext) {
    use kairo_domain::settings::ScriptureAutomation;
    let core = Core::new(BoothSnapshot {
        automation: ScriptureAutomation::default(),
        ..base()
    });
    let opened = open(cx, core.clone());
    click(cx, &opened, detected::ids::AUTOMATION_OPTIONS);
    cx.update_window(opened.handle, |_, window, cx| {
        let fast = gpui_kit::ElementId::NamedChild(
            Arc::new(detected::ids::AUTO_SPEED.into()),
            "fast".into(),
        );
        window.click(fast, cx)
    })
    .unwrap();
    draw(cx, &opened);
    let saved = ScriptureAutomation {
        follow_words_left: 4.0,
        ..Default::default()
    };
    assert!(core.calls().contains(&BoothCall::SetAutomation(saved)));
}

#[gpui_kit::test]
fn spoken_instructions_and_ai_context_are_automation_options(cx: &mut TestAppContext) {
    use kairo_domain::settings::{ContextSpeech, ScriptureAutomation};
    let core = Core::new(BoothSnapshot {
        automation: ScriptureAutomation::default(),
        ..base()
    });
    let opened = open(cx, core.clone());
    click(cx, &opened, detected::ids::AUTOMATION_OPTIONS);
    cx.update_window(opened.handle, |_, window, cx| {
        let suggest = gpui_kit::ElementId::NamedChild(
            Arc::new(detected::ids::AUTO_INSTRUCTIONS.into()),
            "suggest".into(),
        );
        window.click(suggest, cx)
    })
    .unwrap();
    draw(cx, &opened);
    click(cx, &opened, detected::ids::AUTO_CONTEXT);
    let saved: Vec<_> = core
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            BoothCall::SetAutomation(a) => Some((a.context_speech, a.context_requests)),
            _ => None,
        })
        .collect();
    assert_eq!(
        saved,
        [
            (ContextSpeech::Suggest, false),
            (ContextSpeech::Suggest, true)
        ]
    );
}

#[gpui_kit::test]
fn ambiguous_quotes_share_one_review_and_leave_the_main_list_alone(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    assert!(!exists(cx, &opened, "scripture-review"));
    for (id, reference) in [("a", "Luke 8:28"), ("b", "Mark 5:7")] {
        let mut s = detection(id, reference, "Son of the most high God");
        s.ambiguous = Some(true);
        s.quote_evidence = Some("line1".into());
        s.suggestion_only = Some(true);
        core.push(BoothFeed::Suggestion(s));
    }
    draw(cx, &opened);
    // Wide enough to split: every match is listed, so no stepping button.
    assert!(exists(cx, &opened, "review-choice-0"));
    assert!(exists(cx, &opened, "review-choice-1"));
    assert!(!exists(cx, &opened, "review-next"));
    assert!(!exists(cx, &opened, "review-keys"));
    assert!(!exists(cx, &opened, &detected::ids::row("a")));
    click(cx, &opened, "review-choice-1");
    // Picking a match selects the review, so its shortcuts are now named.
    assert!(exists(cx, &opened, "review-keys"));
    click(cx, &opened, "review-queue");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
    assert_eq!(
        opened
            .booth()
            .read_with(cx, |b, _| b.queue()[0].reference.clone()),
        "Mark 5:7"
    );
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::Approve(_) | BoothCall::PresentDirectly(_)))
    );
}

#[gpui_kit::test]
fn transcript_search_never_presents_until_approved(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| match call {
        BoothCall::ReviewSearch { .. } => Some(Ok(BoothAnswer::Results(vec![ScriptureResult {
            reference: "Romans 8:28".into(),
            verses: vec![verse("Romans", 8., 28., "All things")],
            translation: "KJV".into(),
        }]))),
        BoothCall::PresentDirectly(_) => Some(Ok(BoothAnswer::Done)),
        _ => None,
    });
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Transcript(transcript(
        "speech",
        "all things work together",
    )));
    draw(cx, &opened);
    click(cx, &opened, "segment-speech");
    draw(cx, &opened);
    assert!(exists(cx, &opened, "review-present"));
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::PresentDirectly(_)))
    );
    click(cx, &opened, "review-present");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
    assert!(
        core.calls()
            .iter()
            .any(|c| matches!(c,BoothCall::PresentDirectly(s) if s.reference=="Romans 8:28"))
    );
}

#[gpui_kit::test]
fn an_unmatched_instruction_is_reviewable_then_dismissed(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Transcript(transcript(
        "unmatched",
        "Give me verse seventeen.",
    )));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
    cx.executor().advance_clock(Duration::from_secs(2));
    draw(cx, &opened);
    assert!(exists(cx, &opened, "review-find"));
    click(cx, &opened, "review-dismiss");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
}

#[gpui_kit::test]
fn editing_a_guess_requires_a_new_preview_before_presentation(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let mut s = detection("guess", "Titus 2:11", "The grace of God");
    s.ambiguous = Some(true);
    core.push(BoothFeed::Suggestion(s));
    draw(cx, &opened);
    click(cx, &opened, "review-edit");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "review-present"));
    assert!(exists(cx, &opened, "review-find"));
    click(cx, &opened, "review-find");
    draw(cx, &opened);
    assert!(core.calls().iter().any(
        |c| matches!(c,BoothCall::ReviewSearch{query,editing:true,..} if query=="Titus 2:11")
    ));
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::PresentDirectly(_)))
    );
}

#[gpui_kit::test]
fn review_prefers_the_live_chapter_and_a_confirmed_verse_clears_it(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "current", "Mark 5:6", "He ran",
    )));
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.approve("current", cx)));
    for (id, reference) in [("other", "Luke 8:28"), ("here", "Mark 5:7")] {
        let mut s = detection(id, reference, "Son of the most high God");
        s.ambiguous = Some(true);
        s.quote_evidence = Some("utterance".into());
        s.suggestion_only = Some(true);
        core.push(BoothFeed::Suggestion(s));
    }
    draw(cx, &opened);
    click(cx, &opened, "review-queue");
    draw(cx, &opened);
    assert_eq!(
        opened
            .booth()
            .read_with(cx, |b, _| b.queue()[0].reference.clone()),
        "Mark 5:7"
    );
    let mut s = detection("maybe", "Romans 8:28", "All things");
    s.ambiguous = Some(true);
    core.push(BoothFeed::Suggestion(s));
    draw(cx, &opened);
    assert!(exists(cx, &opened, "scripture-review"));
    core.push(BoothFeed::Suggestion(detection(
        "certain",
        "Romans 8:28",
        "All things",
    )));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
}

#[gpui_kit::test]
fn review_shortcuts_stay_scoped_to_the_focused_panel(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let opened = open(cx, core.clone());
    let mut item = detection("choice", "Luke 1:57", "Time came");
    item.ambiguous = Some(true);
    core.push(BoothFeed::Suggestion(item));
    draw(cx, &opened);
    press(cx, &opened, "enter");
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::PresentDirectly(_)))
    );
    click(cx, &opened, "review-heard");
    draw(cx, &opened);
    press(cx, &opened, "escape");
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
}

#[gpui_kit::test]
fn review_search_result_from_an_old_service_cannot_replace_the_next_one(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|_| None);
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Transcript(transcript(
        "delayed",
        "all things work together",
    )));
    draw(cx, &opened);
    click(cx, &opened, "segment-delayed");
    draw(cx, &opened);
    core.push(BoothFeed::Services(service("new", "live")));
    draw(cx, &opened);
    let (_, reply) = core.0.lock().unwrap().waiting.pop().unwrap();
    reply(Ok(BoothAnswer::Results(vec![])));
    draw(cx, &opened);
    assert!(!exists(cx, &opened, "scripture-review"));
}

#[gpui_kit::test]
fn two_confirmations_influence_only_same_service_review_searches(cx: &mut TestAppContext) {
    let core = Core::new(base());
    core.script(|call| match call {
        BoothCall::ReviewSearch { .. } => Some(Ok(BoothAnswer::Results(vec![ScriptureResult {
            reference: "Titus 2:11".into(),
            verses: vec![verse("Titus", 2., 11., "The grace of God")],
            translation: "KJV".into(),
        }]))),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    for i in 0..4 {
        if i == 3 {
            core.push(BoothFeed::Services(service("different", "live")));
            draw(cx, &opened);
        }
        core.push(BoothFeed::Transcript(transcript(
            &format!("speech-{i}"),
            "Titers to eleven",
        )));
        draw(cx, &opened);
        click(cx, &opened, &format!("segment-speech-{i}"));
        draw(cx, &opened);
        let query = core
            .calls()
            .into_iter()
            .rev()
            .find_map(|c| match c {
                BoothCall::ReviewSearch { query, .. } => Some(query),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            query,
            if i == 2 {
                "Titus 2:11"
            } else {
                "Titers to eleven"
            }
        );
        if i < 2 {
            click(cx, &opened, "review-edit");
            draw(cx, &opened);
            click(cx, &opened, "review-find");
            draw(cx, &opened);
            click(cx, &opened, "review-queue");
        } else {
            click(cx, &opened, "review-dismiss");
        }
        draw(cx, &opened);
    }
    assert!(
        !core
            .calls()
            .iter()
            .any(|c| matches!(c, BoothCall::PresentDirectly(_)))
    );
}

/// Preloading the next verse adds it to the row; the pick and the preview
/// stay on the verse the operator was looking at.
#[gpui_kit::test]
fn preloading_a_verse_leaves_the_pick_alone(cx: &mut TestAppContext) {
    let core = Core::new(base());
    let next = ScriptureResult {
        reference: "John 3:17".into(),
        translation: "KJV".into(),
        verses: vec![verse("John", 3.0, 17.0, "For God sent not his Son")],
    };
    core.script(move |call| match call {
        BoothCall::Search { .. } => Some(Ok(BoothAnswer::Results(vec![next.clone()]))),
        _ => Some(Ok(BoothAnswer::Done)),
    });
    let opened = open(cx, core.clone());
    core.push(BoothFeed::Suggestion(detection(
        "j316",
        "John 3:16",
        "For God so loved the world",
    )));
    draw(cx, &opened);
    cx.update(|cx| opened.booth().update(cx, |b, cx| b.select("j316", cx)));
    let group = cx.read(|cx| opened.booth().read(cx).groups()[0].id.clone());
    cx.update(|cx| {
        opened.booth().update(cx, |b, cx| {
            b.load_adjacent(&group, kairo_domain::scripture::query::Direction::Next, cx)
        })
    });
    draw(cx, &opened);
    assert!(
        core.calls()
            .iter()
            .any(|c| matches!(c, BoothCall::Register(s) if s.reference == "John 3:17")),
        "the next verse was preloaded"
    );
    assert_eq!(
        cx.read(|cx| opened.booth().read(cx).selected().map(str::to_owned)),
        Some("j316".into())
    );
}
