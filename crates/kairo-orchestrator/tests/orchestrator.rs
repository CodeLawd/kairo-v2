//! The orchestrator end to end on a virtual clock: transcripts into a fake
//! STT, the real local detector, and a fake engine recording every call.

use kairo_domain::documents::DocumentSlide;
use kairo_domain::lyrics::slides::LyricColumn;
use kairo_domain::media::{MediaItem, MediaPlayback};
use kairo_domain::overlay::{OverlayBackground, OverlayOutput, OverlayOutputKind, OverlayTheme};
use kairo_domain::overlay_defaults::{make_overlay_output, normalize_overlay_settings};
use kairo_domain::program::ProgramSlideInfo;
use kairo_domain::scripture::{ScriptureResult, ScriptureSuggestion};
use kairo_domain::settings::OverlaySettings;
use kairo_domain::status::{OrchestratorConfig, SttProvider};
use kairo_domain::transcript::TranscriptResult;
use kairo_orchestrator::clients::*;
use kairo_orchestrator::detector::{
    Detector, DetectorEvent, LiveDetector, PausedReading, ReadingPassage, ScriptureReference,
};
use kairo_orchestrator::live_plan::{LivePlanService, PlanSource};
use kairo_orchestrator::orchestrator::{MANAGED, NO_ACTIVE_SERVICE, Orchestrator, Services};
use kairo_orchestrator::voice::{BoxFuture, LiveScriptureContext};
use kairo_scripture::model_detector::DetectionType;
use kairo_scripture::model_detector::{ManagedDetectorTransport, ModelConfig, ModelError};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

// ─── Fakes ──────────────────────────────────────────────────────────────────

#[derive(Default)]
struct Log(Mutex<Vec<String>>);

impl Log {
    fn push(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

type Calls = Arc<Mutex<Vec<Vec<String>>>>;

fn record(calls: &Calls, call: &[&str]) {
    calls
        .lock()
        .unwrap()
        .push(call.iter().map(|s| s.to_string()).collect());
}

struct Engine {
    calls: Calls,
    log: Arc<Log>,
    outputs: Vec<OverlayOutput>,
    shown_at: Arc<Mutex<Vec<tokio::time::Instant>>>,
    shown: Mutex<Option<ShownText>>,
    /// The screens refuse every slide.
    refuse: std::sync::atomic::AtomicBool,
}

impl EngineClient for Engine {
    fn unavailable_reason(&self, _o: &OverlayOutput) -> Option<String> {
        None
    }
    fn show_slide(
        &self,
        id: String,
        reference: String,
        text: String,
        theme: OverlayTheme,
        colored: Option<Vec<ColoredLine>>,
        column: Option<LyricColumn>,
    ) -> BoxFuture<'_, bool> {
        record(&self.calls, &["ShowSlide", &id, &reference, &text]);
        self.log
            .push(format!("ShowSlide {id} {reference} | {text}"));
        self.shown_at
            .lock()
            .unwrap()
            .push(tokio::time::Instant::now());
        *self.shown.lock().unwrap() = Some(ShownText {
            reference,
            text,
            colored,
            column,
            theme,
        });
        let took = !self.refuse.load(std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move { took })
    }
    fn slide_frame(&self, _output_id: String) -> BoxFuture<'static, bool> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            true
        })
    }
    fn shown_text(&self, _id: &str) -> Option<ShownText> {
        self.shown.lock().unwrap().clone()
    }
    fn set_background(&self, id: String, background: OverlayBackground) -> BoxFuture<'_, bool> {
        let path = background.media_path.unwrap_or_default();
        self.log.push(format!("SetBackground {id} {path}"));
        Box::pin(async { true })
    }
    fn swap_document_page(
        &self,
        id: String,
        path: String,
        _s: Option<DocumentSlide>,
    ) -> BoxFuture<'_, bool> {
        self.log.push(format!("SwapDocumentPage {id} {path}"));
        Box::pin(async { false })
    }
    fn show_document(
        &self,
        id: String,
        theme: OverlayTheme,
        _s: Option<DocumentSlide>,
    ) -> BoxFuture<'_, bool> {
        self.log.push(format!(
            "ShowDocument {id} {}",
            theme.background.media_path.unwrap_or_default()
        ));
        Box::pin(async { true })
    }
    fn clear_text(&self, id: String, _b: Option<OverlayBackground>) -> BoxFuture<'_, bool> {
        self.log.push(format!("ClearText {id}"));
        Box::pin(async { false })
    }
    fn clear(&self, id: String) -> BoxFuture<'_, ()> {
        self.log.push(format!("Clear {id}"));
        *self.shown.lock().unwrap() = None;
        Box::pin(async {})
    }
    fn live_targets(&self, show: Option<ShowKind>) -> Vec<OverlayOutput> {
        self.outputs
            .iter()
            .filter(|o| match show {
                Some(ShowKind::Media) => o.show.media,
                Some(ShowKind::Backgrounds) => o.show.backgrounds,
                Some(ShowKind::Documents) => o.show.documents,
                None => true,
            })
            .cloned()
            .collect()
    }
    fn all_surfaces(&self) -> Vec<String> {
        self.outputs.iter().map(|o| o.id.clone()).collect()
    }
}

#[derive(Default)]
struct Program {
    calls: Calls,
    log: Arc<Log>,
    live: Mutex<Option<(LiveScriptureContext, f64)>>,
    revision: Mutex<i64>,
}

impl ProgramClient for Program {
    fn scripture(&self) -> Option<(LiveScriptureContext, f64)> {
        self.live.lock().unwrap().clone()
    }
    fn set_scripture_slide(&self, reference: String, _t: String, m: ScriptureSlideMeta) {
        record(&self.calls, &["Program scripture", &reference]);
        self.log.push(format!("Program scripture {reference}"));
        let mut revision = self.revision.lock().unwrap();
        *revision += 1;
        *self.live.lock().unwrap() = Some((
            LiveScriptureContext {
                book: m.book,
                chapter: m.chapter,
                verse_start: m.verse_start,
                verse_end: m.verse_end,
                translation: m.translation,
                revision: *revision,
                passage_id: Some(m.passage_id),
                passage_index: Some(m.passage_index),
            },
            1e15,
        ));
    }
    fn set_slide(&self, reference: String, _t: String, next: Option<ProgramSlideInfo>) {
        self.log.push(format!(
            "Program slide {reference} next={}",
            next.map(|n| n.reference).unwrap_or_default()
        ));
    }
    fn clear_current(&self) {
        self.log.push("Program clearCurrent".into());
        *self.live.lock().unwrap() = None;
    }
    fn clear_program(&self) {
        self.log.push("Program clear".into());
        *self.live.lock().unwrap() = None;
    }
}

#[derive(Default)]
struct Media {
    live: Mutex<Option<MediaItem>>,
}

impl MediaClient for Media {
    fn live_item(&self) -> Option<MediaItem> {
        self.live.lock().unwrap().clone()
    }
    fn live_playback(&self) -> Option<MediaPlayback> {
        None
    }
    fn live_cue(&self) -> f64 {
        0.0
    }
    fn clear_live_item(&self) {
        *self.live.lock().unwrap() = None;
    }
}

#[derive(Default)]
struct Scripture {
    cards: Mutex<Vec<ScriptureSuggestion>>,
    dismissed: Mutex<Vec<String>>,
    /// When set, searches wait for it, like a slow network.
    gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// Searches for this book wait for its gate; others answer at once.
    slow: Mutex<Option<(String, Arc<tokio::sync::Notify>)>>,
    /// Translations nothing is found in.
    missing: Mutex<Vec<String>>,
}

/// Verses with real words, so reading them aloud can be followed.
const READ: &[(&str, f64, f64, &str)] = &[
    (
        "Proverbs",
        5.0,
        15.0,
        "Drink water from your own cistern and running water from your own well",
    ),
    (
        "Proverbs",
        5.0,
        16.0,
        "Should your fountains be dispersed abroad streams of water in the streets",
    ),
    (
        "Luke",
        1.0,
        5.0,
        "There was in the days of Herod the king of Judaea a certain priest named Zacharias",
    ),
    (
        "Luke",
        1.0,
        6.0,
        "And they were both righteous before God walking in all the commandments",
    ),
    (
        "Luke",
        1.0,
        7.0,
        "And they had no child because that Elisabeth was barren",
    ),
    (
        "2 Chronicles",
        8.0,
        16.0,
        "Now all the work of Solomon was prepared unto the day of the foundation of the house of the LORD",
    ),
    (
        "2 Chronicles",
        8.0,
        17.0,
        "Then went Solomon to Eziongeber and to Eloth at the sea side in the land of Edom",
    ),
    (
        "2 Chronicles",
        8.0,
        18.0,
        "And Huram sent him by the hands of his servants ships and servants that had knowledge of the sea",
    ),
    (
        "John",
        11.0,
        1.0,
        "Now a certain man was sick, named Lazarus, of Bethany, the town of Mary and her sister Martha.",
    ),
    (
        "John",
        11.0,
        2.0,
        "(It was that Mary which anointed the Lord with ointment, and wiped his feet with her hair, whose brother Lazarus was sick.)",
    ),
    (
        "John",
        11.0,
        3.0,
        "Therefore his sisters sent unto him, saying, Lord, behold, he whom thou lovest is sick.",
    ),
];

fn verse_text(book: &str, chapter: f64, verse: f64) -> String {
    READ.iter()
        .find(|(b, c, v, _)| *b == book && *c == chapter && *v == verse)
        .map_or_else(
            || format!("{book} {chapter}:{verse} text"),
            |r| r.3.to_owned(),
        )
}

impl ScriptureClient for Scripture {
    fn search(
        &self,
        query: String,
        translation: String,
    ) -> BoxFuture<'_, Result<Vec<ScriptureResult>, String>> {
        // "Book C:V[-E]" or "Book C": verses 1–30 of any chapter exist.
        let (book, rest) = query.rsplit_once(' ').unwrap();
        let (chapter, verses) = match rest.split_once(':') {
            Some((c, v)) => (c.to_string(), Some(v.to_string())),
            None => (rest.to_string(), None),
        };
        let chapter: f64 = chapter.parse().unwrap();
        let range: Vec<f64> = match verses {
            // Romans 7 at its real length, for steps across a chapter end.
            None if (book, chapter) == ("Romans", 7.0) => (1..=25).map(f64::from).collect(),
            None => (1..=30).map(f64::from).collect(),
            Some(v) => {
                let (s, e) = v.split_once('-').unwrap_or((&v, &v));
                (s.parse::<u32>().unwrap()..=e.parse::<u32>().unwrap())
                    .map(f64::from)
                    .collect()
            }
        };
        let missing = self.missing.lock().unwrap().contains(&translation);
        let verses = range
            .into_iter()
            .filter(|_| !missing)
            .map(|n| serde_json::from_value(json!({ "book": book, "chapter": chapter, "verse": n, "text": verse_text(book, chapter, n) })).unwrap())
            .collect();
        let result = serde_json::from_value(
            json!({ "reference": query, "verses": [], "translation": translation }),
        )
        .map(|mut r: ScriptureResult| {
            r.verses = verses;
            r
        });
        let gate = self.gate.lock().unwrap().clone().or_else(|| {
            self.slow
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(slow, _)| *slow == book)
                .map(|(_, gate)| gate.clone())
        });
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(vec![result.unwrap()])
        })
    }
    fn receive_suggestion(&self, s: ScriptureSuggestion) {
        self.cards.lock().unwrap().push(s);
    }
    fn pending_suggestion(&self, _id: &str) -> Option<ScriptureSuggestion> {
        None
    }
    fn dismiss_suggestion(&self, id: &str) {
        self.dismissed.lock().unwrap().push(id.into());
    }
    fn request_row_translation(&self, _p: &str, _t: &str) {}
}

struct Stt {
    log: Arc<Log>,
    history: Mutex<Vec<TranscriptResult>>,
    /// When set, `start` waits for it, like a stalled socket connect.
    gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
}

impl SttClient for Stt {
    fn configure(&self, provider: SttProvider, language: &str, keyterms: Vec<String>) {
        self.log.push(format!(
            "Stt configure {provider:?} {language} {}",
            keyterms.len()
        ));
    }
    fn start(&self) -> BoxFuture<'_, Result<(), String>> {
        self.log.push("Stt start".into());
        let gate = self.gate.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(())
        })
    }
    fn stop(&self) {
        self.log.push("Stt stop".into());
    }
    fn history(&self) -> Vec<TranscriptResult> {
        self.history.lock().unwrap().clone()
    }
    fn set_history(&self, h: Vec<TranscriptResult>) {
        *self.history.lock().unwrap() = h;
    }
    fn attach_audio(&self) -> Result<(), String> {
        self.log.push("Stt attach".into());
        Ok(())
    }
    fn detach_audio(&self) {
        self.log.push("Stt detach".into());
    }
}

struct Gate {
    service: bool,
}

impl SessionGate for Gate {
    fn assert_transcription(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn has_active_service(&self) -> bool {
        self.service
    }
}

struct Settings(Mutex<OverlaySettings>);

impl SettingsClient for Settings {
    fn overlay(&self) -> OverlaySettings {
        self.0.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct Usage(Mutex<Vec<String>>);

impl UsageClient for Usage {
    fn track(&self, event: &str) {
        self.0.lock().unwrap().push(event.into());
    }
}

struct NoPlans;

impl PlanSource for NoPlans {
    fn get(&self, _id: &str) -> Option<kairo_domain::scripture::SermonPlan> {
        None
    }
    fn live_plan_id(&self) -> Option<String> {
        None
    }
    fn set_live_plan_id(&mut self, _id: Option<&str>) {}
    fn list(&self) -> Vec<kairo_domain::scripture::SermonPlan> {
        Vec::new()
    }
    fn save(
        &mut self,
        plan: kairo_domain::scripture::SermonPlan,
        _now_ms: f64,
    ) -> kairo_domain::scripture::SermonPlan {
        plan
    }
    fn delete(&mut self, _id: &str) {}
}

struct Harness {
    engine: Arc<Engine>,
    settings: Arc<Settings>,
    media: Arc<Media>,
    calls: Calls,
    orchestrator: Orchestrator,
    engine_log: Arc<Log>,
    program_log: Arc<Log>,
    stt_log: Arc<Log>,
    scripture: Arc<Scripture>,
    stt: Arc<Stt>,
    usage: Arc<Usage>,
    transcripts: broadcast::Sender<TranscriptEvent>,
    shown_at: Arc<Mutex<Vec<tokio::time::Instant>>>,
    traces: Arc<kairo_core::scripture_traces::ScriptureTraces>,
}

/// Reports every detection as an AI quote match, which waits for the
/// safety delay, unlike a spoken reference.
struct AsQuote {
    inner: Arc<dyn Detector>,
    events: broadcast::Sender<DetectorEvent>,
}

impl AsQuote {
    fn wrap(inner: Arc<dyn Detector>) -> Arc<dyn Detector> {
        let (events, _) = broadcast::channel(64);
        let mut rx = inner.subscribe();
        let tx = events.clone();
        tokio::spawn(async move {
            while let Ok(event) = rx.recv().await {
                let event = match event {
                    DetectorEvent::Detection(refs) => DetectorEvent::Detection(
                        refs.into_iter()
                            .map(|r| ScriptureReference {
                                detection_type: DetectionType::Quote,
                                ..r
                            })
                            .collect(),
                    ),
                    other => other,
                };
                let _ = tx.send(event);
            }
        });
        Arc::new(Self { inner, events })
    }
}

impl Detector for AsQuote {
    fn on_final(&self, result: &TranscriptResult) {
        self.inner.on_final(result)
    }
    fn on_interim(&self, result: &kairo_domain::transcript::InterimResult) {
        self.inner.on_interim(result)
    }
    fn release(&self, book: &str, chapter: f64, verse_start: f64) {
        self.inner.release(book, chapter, verse_start)
    }
    fn set_reading_passage(&self, passage: Option<ReadingPassage>) {
        self.inner.set_reading_passage(passage)
    }
    fn note_shown(&self, book: &str, chapter: f64, verse: f64, translation: &str) {
        self.inner.note_shown(book, chapter, verse, translation)
    }
    fn note_read(&self, book: &str, chapter: f64, verse: f64) {
        self.inner.note_read(book, chapter, verse)
    }
    fn operator_took_over(&self) {
        self.inner.operator_took_over()
    }
    fn turn(&self) -> u64 {
        self.inner.turn()
    }
    fn handled_instruction(&self) -> bool {
        self.inner.handled_instruction()
    }
    fn instruction_open(&self) -> bool {
        self.inner.instruction_open()
    }
    fn set_context(&self, speech: kairo_domain::settings::ContextSpeech, requests: bool) {
        self.inner.set_context(speech, requests);
    }
    fn paused_reading(&self) -> Option<PausedReading> {
        self.inner.paused_reading()
    }
    fn is_general_quote_current(&self, reference: &ScriptureReference) -> bool {
        self.inner.is_general_quote_current(reference)
    }
    fn set_fallback_mode(&self, on: bool) {
        self.inner.set_fallback_mode(on)
    }
    fn subscribe(&self) -> broadcast::Receiver<DetectorEvent> {
        self.events.subscribe()
    }
    fn destroy(&self) {
        self.inner.destroy()
    }
}

fn harness(service: bool) -> Harness {
    harness_with(service, false)
}

/// `quotes`: detections arrive as AI quote matches, behind the safety delay.
fn harness_with(service: bool, quotes: bool) -> Harness {
    harness_with_backgrounds(service, quotes, true)
}

fn harness_with_backgrounds(service: bool, quotes: bool, backgrounds: bool) -> Harness {
    build(service, quotes, backgrounds, None)
}

fn build(
    service: bool,
    quotes: bool,
    backgrounds: bool,
    model: Option<Arc<dyn ManagedDetectorTransport>>,
) -> Harness {
    let calls: Calls = Arc::default();
    let engine_log = Arc::new(Log::default());
    let program_log = Arc::new(Log::default());
    let stt_log = Arc::new(Log::default());
    let mut screen = make_overlay_output("screen", OverlayOutputKind::Screen);
    screen.enabled = true;
    screen.show.backgrounds = backgrounds;
    let mut overlay = normalize_overlay_settings(None);
    overlay.outputs = vec![screen.clone()];
    overlay.show_translation = true;
    let scripture = Arc::new(Scripture::default());
    let stt = Arc::new(Stt {
        log: stt_log.clone(),
        history: Mutex::default(),
        gate: Mutex::default(),
    });
    let usage = Arc::new(Usage::default());
    let shown_at = Arc::new(Mutex::new(Vec::new()));
    let (transcripts, _) = broadcast::channel(64);
    let tx = transcripts.clone();
    let live_plan = LivePlanService::new(Box::new(NoPlans));
    let plan_for_detector = live_plan.clone();
    let traces = Arc::new(kairo_core::scripture_traces::ScriptureTraces::default());
    let media = Arc::new(Media::default());
    let engine = Arc::new(Engine {
        calls: calls.clone(),
        log: engine_log.clone(),
        outputs: vec![screen],
        shown_at: shown_at.clone(),
        shown: Mutex::default(),
        refuse: Default::default(),
    });
    let settings = Arc::new(Settings(Mutex::new(overlay)));
    let services = Services {
        engine: engine.clone(),
        program: Arc::new(Program {
            calls: calls.clone(),
            log: program_log.clone(),
            ..Program::default()
        }),
        media: media.clone(),
        scripture: scripture.clone(),
        stt: stt.clone(),
        transcripts: Arc::new(move || tx.subscribe()),
        gate: Arc::new(Gate { service }),
        settings: settings.clone(),
        usage: usage.clone(),
        live_plan,
        detector: Arc::new(move |_cfg| {
            let plan = plan_for_detector.clone();
            let d: Arc<dyn Detector> = LiveDetector::new(
                model.clone(),
                ModelConfig::default(),
                None,
                Arc::new(move || plan.index()),
            );
            if quotes { AsQuote::wrap(d) } else { d }
        }),
        resilience: None,
        traces: traces.clone(),
    };
    Harness {
        engine,
        settings,
        media,
        calls,
        traces,
        orchestrator: Orchestrator::new(services),
        engine_log,
        program_log,
        stt_log,
        scripture,
        stt,
        usage,
        transcripts,
        shown_at,
    }
}

fn config(auto: bool) -> OrchestratorConfig {
    serde_json::from_value(json!({
        "audioDeviceId": "default", "sttProvider": "none", "sttApiKey": "user-key",
        "sttLanguage": "en-US", "llmProvider": "deepseek", "llmApiKey": "user-llm",
        "scriptureTranslation": "KJV", "autoMode": auto, "confidenceThreshold": 0.7,
        "autoPresentDelaySec": 1,
    }))
    .unwrap()
}

impl Harness {
    async fn say(&self, text: &str) {
        self.say_as(&format!("final-{text}"), text).await;
    }

    async fn say_as(&self, id: &str, text: &str) {
        let result: TranscriptResult = serde_json::from_value(json!({
            "id": id, "text": text, "words": [], "timestamp": 0, "duration": 1, "isFinal": true
        }))
        .unwrap();
        self.stt.history.lock().unwrap().push(result.clone());
        self.transcripts
            .send(TranscriptEvent::Final(result))
            .unwrap();
        settle().await;
    }

    async fn interim(&self, text: &str) {
        let result = serde_json::from_value(json!({
            "text": text, "stability": 0.5, "timestamp": 0
        }))
        .unwrap();
        self.transcripts
            .send(TranscriptEvent::Interim(result))
            .unwrap();
        settle().await;
    }

    /// References (with translation) that reached the screens since last asked.
    fn shown(&self) -> Vec<String> {
        self.engine_log
            .take()
            .iter()
            .filter_map(|line| line.strip_prefix("ShowSlide screen "))
            .map(|line| line.split(" | ").next().unwrap().to_owned())
            .collect()
    }

    fn cards(&self) -> Vec<String> {
        self.scripture
            .cards
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.reference.clone())
            .collect()
    }
}

async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(Duration::from_millis(1)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn starting_needs_an_active_service_and_ignores_caller_credentials() {
    let h = harness(false);
    assert_eq!(
        h.orchestrator
            .start_from_ui(config(false))
            .await
            .unwrap_err(),
        NO_ACTIVE_SERVICE
    );
    assert!(h.stt_log.take().is_empty());

    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    assert_eq!(
        h.stt_log.take(),
        ["Stt configure Deepgram en-US 31", "Stt start", "Stt attach"]
    );
    let snapshot = h.orchestrator.recovery_snapshot().await.unwrap();
    assert_eq!(snapshot["config"]["sttApiKey"], MANAGED);
    assert_eq!(snapshot["config"]["llmApiKey"], MANAGED);
    assert_eq!(snapshot["config"]["sttProvider"], "deepgram");
    let keys: Vec<_> = snapshot.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        keys,
        [
            "session",
            "pendingSuggestions",
            "transcriptHistory",
            "config"
        ]
    );
    assert!(h.orchestrator.status().await.running);
}

#[tokio::test(start_paused = true)]
async fn a_stalled_stt_start_does_not_block_status_or_stop() {
    let h = harness(true);
    let gate = Arc::new(tokio::sync::Notify::new());
    *h.stt.gate.lock().unwrap() = Some(gate.clone());
    let orchestrator = h.orchestrator.clone();
    let start = tokio::spawn(async move { orchestrator.start_from_ui(config(false)).await });
    settle().await;
    let within = Duration::from_secs(1);
    let status = tokio::time::timeout(within, h.orchestrator.status()).await;
    assert!(!status.expect("status waits on STT").running);
    tokio::time::timeout(within, h.orchestrator.stop())
        .await
        .expect("stop waits on STT");

    // The connect finishing late must not revive the stopped session.
    gate.notify_one();
    start.await.unwrap().unwrap();
    assert!(!h.orchestrator.status().await.running);
    assert_eq!(
        h.stt_log.take(),
        ["Stt configure Deepgram en-US 31", "Stt start", "Stt stop"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_lookup_finishing_after_stop_adds_no_card() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    *h.scripture.gate.lock().unwrap() = Some(gate.clone());
    h.say("Turn with me to John 3:16").await;
    tokio::time::timeout(Duration::from_secs(1), h.orchestrator.stop())
        .await
        .expect("stop waits on the lookup");
    gate.notify_waiters();
    settle().await;
    assert!(h.cards().is_empty());
}

#[tokio::test(start_paused = true)]
async fn cards_for_several_translations_arrive_in_request_order() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.say("John 3:16 in the ESV and the NIV").await;
    let translations: Vec<String> = h
        .scripture
        .cards
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.translation.clone())
        .collect();
    assert_eq!(translations, ["ESV", "NIV"]);
}

#[tokio::test(start_paused = true)]
async fn a_quote_match_presents_after_the_safety_delay() {
    let h = harness_with(true, true);
    let mut pending = h.orchestrator.subscribe_pending_auto();
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Turn with me to John 3:16").await;
    assert_eq!(h.cards(), ["John 3:16"]);
    let auto = pending.try_recv().unwrap();
    assert_eq!(auto.reference, "John 3:16");
    assert!(h.engine_log.take().is_empty(), "nothing before the delay");
    tokio::time::sleep(Duration::from_millis(1001)).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:16 (KJV) | John 3:16 text"]
    );
    assert_eq!(h.program_log.take(), ["Program scripture John 3:16 (KJV)"]);
    assert_eq!(*h.usage.0.lock().unwrap(), ["scripture_auto"]);
    let stats = h.orchestrator.stats().await.unwrap();
    assert_eq!(
        (
            stats.total_detections,
            stats.total_presentations,
            stats.total_words
        ),
        (1.0, 1.0, 6.0)
    );
}

#[tokio::test(start_paused = true)]
async fn an_auto_detection_is_traced_from_receipt_to_presenter_request() {
    use kairo_domain::scripture_trace::{ConfirmationLevel, TraceStatus};
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Turn with me to John 3:16").await;
    let card = h.scripture.cards.lock().unwrap()[0].clone();
    let id = card
        .correlation_id
        .clone()
        .expect("the card carries its trace");
    tokio::time::sleep(Duration::from_millis(1001)).await;
    settle().await;
    let records = h.traces.recent_with_metrics(None);
    assert_eq!(records.len(), 1);
    let trace = &records[0].trace;
    assert_eq!(trace.correlation_id, id);
    assert_eq!(trace.reference.as_deref(), Some("John 3:16"));
    assert_eq!(trace.status, TraceStatus::Presented);
    assert_eq!(trace.confirmation, Some(ConfirmationLevel::VisibleState));
    for (stage, at) in [
        ("lookup", trace.bible_lookup_completed_at),
        ("published", trace.suggestion_published_at),
        ("countdown", trace.countdown_started_at),
        ("countdown done", trace.countdown_completed_at),
        ("presenter", trace.presenter_request_completed_at),
    ] {
        assert!(at.is_some(), "{stage} is stamped");
    }
    assert!(records[0].metrics.total_to_presenter_request_ms.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_slow_lookup_neither_blocks_a_newer_citation_nor_overrides_it() {
    let h = harness(true);
    let gate = Arc::new(tokio::sync::Notify::new());
    *h.scripture.slow.lock().unwrap() = Some(("John".into(), gate.clone()));
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    let lookup = h.orchestrator.subscribe_lookup();
    assert_eq!(lookup.borrow().as_ref().unwrap().label, "John 3:16  ·  KJV");
    assert!(h.cards().is_empty(), "John's lookup is still out");
    h.say("Romans 8:28").await;
    assert_eq!(
        h.cards(),
        ["Romans 8:28"],
        "the newer citation is not held up"
    );
    assert!(lookup.borrow().is_none());
    gate.notify_one();
    settle().await;
    assert_eq!(h.cards(), ["Romans 8:28", "John 3:16"]);
    tokio::time::sleep(Duration::from_millis(2000)).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Romans 8:28 (KJV) | Romans 8:28 text"],
        "the late, older lookup shows a card but never takes the countdown"
    );
}

#[tokio::test(start_paused = true)]
async fn a_range_auto_presents_its_first_verse_only_when_passages_are_on() {
    for (passages, shown) in [
        (false, Vec::<&str>::new()),
        (
            true,
            vec!["ShowSlide screen Romans 8:28 (KJV) | Romans 8:28 text"],
        ),
    ] {
        let h = harness(true);
        let mut cfg = config(true);
        cfg.auto_present_passages = passages;
        h.orchestrator.start_from_ui(cfg).await.unwrap();
        h.say("Romans 8:28-30").await;
        assert_eq!(h.cards(), ["Romans 8:28", "Romans 8:29", "Romans 8:30"]);
        tokio::time::sleep(Duration::from_millis(1001)).await;
        settle().await;
        assert_eq!(h.engine_log.take(), shown, "passages {passages}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_newer_match_supersedes_the_running_countdown() {
    let h = harness_with(true, true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    h.say("Romans 8:28").await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Romans 8:28 (KJV) | Romans 8:28 text"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_spoken_reference_goes_live_without_the_safety_delay() {
    let h = harness(true);
    let mut pending = h.orchestrator.subscribe_pending_auto();
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Turn with me to John 3:16").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:16 (KJV) | John 3:16 text"],
        "no countdown for a reference spoken in full"
    );
    assert_eq!(pending.try_recv().unwrap().reference, "John 3:16");
    h.say("Romans 8:28").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Romans 8:28 (KJV) | Romans 8:28 text"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_bare_verse_after_an_aside_goes_live_in_the_main_reading() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Turn with me to Luke chapter 1 verse 7.").await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    h.say("This reminds me of Romans 8:28.").await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    h.engine_log.take();
    h.say("Let's continue from verse 20.").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Luke 1:20 (KJV) | Luke 1:20 text"],
        "not Romans 8:20, and no countdown"
    );
}

fn following(auto_clear: bool) -> OrchestratorConfig {
    let mut config = config(true);
    config.auto_present_passages = true;
    config.follow_along = true;
    config.follow_words_left = 2.0;
    config.auto_clear = auto_clear;
    config.auto_clear_delay_sec = 4.0;
    config
}

#[tokio::test(start_paused = true)]
async fn with_no_booth_a_read_passage_advances_then_clears() {
    let h = harness(true);
    let mut progress = h.orchestrator.subscribe_follow_progress();
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Proverbs 5:15-16").await;
    settle().await;
    assert_eq!(h.engine_log.take().len(), 1, "the first verse goes up");
    h.say(READ[0].3).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!(
            "ShowSlide screen Proverbs 5:16 (KJV) | {}",
            READ[1].3
        )],
        "reading the first verse moves the screen on"
    );
    let mut last = None;
    while let Ok(p) = progress.try_recv() {
        last = p;
    }
    assert_eq!(last.map(|p| p.current_index), Some(1.0));
    h.say(READ[1].3).await;
    settle().await;
    assert!(
        h.engine_log.take().is_empty(),
        "nothing clears before the pause"
    );
    tokio::time::sleep(Duration::from_secs(5)).await;
    settle().await;
    assert_eq!(h.engine_log.take(), ["ClearText screen", "Clear screen"]);
}

#[tokio::test(start_paused = true)]
async fn reading_on_past_the_detected_verse_is_followed() {
    let h = harness(true);
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Let's read Luke chapter 1 verse 5.").await;
    settle().await;
    h.engine_log.take();
    h.say(READ[2].3).await;
    settle().await;
    assert!(h.engine_log.take().is_empty(), "the end of the passage");
    h.say("And they were both righteous before God").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen Luke 1:6 (KJV) | {}", READ[3].3)],
        "its opening words carry the screen on"
    );
    h.say(&format!("{} {}", READ[3].3, READ[4].3)).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen Luke 1:7 (KJV) | {}", READ[4].3)]
    );
}

#[tokio::test(start_paused = true)]
async fn interim_chapter_warms_lookup_without_presenting_or_waiting_for_final() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.interim("John chapter 11").await;
    settle().await;
    assert!(h.cards().is_empty());
    assert!(h.shown().is_empty());
    // A cache miss would block on this gate.
    *h.scripture.gate.lock().unwrap() = Some(Arc::new(tokio::sync::Notify::new()));
    h.say("John chapter 11 verse 1").await;
    settle().await;
    assert_eq!(h.shown(), ["John 11:1 (KJV)"]);
    assert_eq!(h.cards(), ["John 11:1"]);
}

#[tokio::test(start_paused = true)]
async fn chapter_named_early_can_finish_before_or_during_a_slow_verse_lookup() {
    for overlap in [false, true] {
        let h = harness(true);
        let gate = Arc::new(tokio::sync::Notify::new());
        h.orchestrator.start_from_ui(config(true)).await.unwrap();
        if overlap {
            *h.scripture.gate.lock().unwrap() = Some(gate.clone());
        }
        h.say("John chapter number eleven").await;
        settle().await;
        assert!(h.cards().is_empty());
        assert!(h.shown().is_empty());
        *h.scripture.gate.lock().unwrap() = Some(Arc::new(tokio::sync::Notify::new()));
        h.say("I will start to read from verse number one.").await;
        if overlap {
            assert!(h.shown().is_empty());
            gate.notify_one();
        }
        settle().await;
        assert_eq!(h.shown(), ["John 11:1 (KJV)"]);
        assert_eq!(h.cards(), ["John 11:1"]);
    }
}

#[tokio::test(start_paused = true)]
async fn open_reading_follows_the_spoken_translation_without_an_end_number() {
    let h = harness(true);
    let mut cfg = following(false);
    cfg.auto_present_passages = false;
    h.orchestrator.start_from_ui(cfg).await.unwrap();
    h.say("John chapter number eleven").await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    h.say("I will start to read from verse number one. This is a long read")
        .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen John 11:1 (KJV) | {}", READ[8].3)]
    );
    let offers = h.orchestrator.subscribe_reading();
    let offer = offers.borrow().clone().expect("open reading prompt");
    assert!(!offer.approved);
    assert_eq!(
        offer.upcoming.iter().map(|v| v.verse).collect::<Vec<_>>(),
        [2., 3.]
    );
    h.orchestrator.choose_reading(&offer.passage_id, true).await;
    assert!(offers.borrow().as_ref().unwrap().approved);
    for phrase in [
        "but old",
        "see what we can learn from this.",
        "Now a certain man was sick.",
        "Lazarus of Bethany,",
        "the tongue of Mary",
    ] {
        h.say(phrase).await;
        assert!(h.engine_log.take().is_empty());
    }
    h.interim("and her sister Martha").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen John 11:2 (KJV) | {}", READ[9].3)]
    );
    {
        let cards = h.scripture.cards.lock().unwrap();
        let [fallback, withdrawn, first, second] = cards.as_slice() else {
            panic!(
                "expected fallback replacement and two reading cards: {:?}",
                cards
                    .iter()
                    .map(|s| (&s.reference, s.retracted))
                    .collect::<Vec<_>>()
            )
        };
        assert_eq!(fallback.id, withdrawn.id);
        assert_eq!(withdrawn.retracted, Some(true));
        assert_eq!(first.reference, "John 11:1");
        assert_eq!(second.reference, "John 11:2");
        assert_eq!(first.passage_id, second.passage_id);
        assert_eq!(second.passage_reference.as_deref(), Some("John 11:1-2"));
    }
    h.say("and her sister Martha.").await;
    h.say("It was that Mary who anointed the Lord with fragrant")
        .await;
    assert!(h.shown().is_empty());
    h.say("oil and wiped his feet with her hair whose brother Lazarus was sick")
        .await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen John 11:3 (KJV) | {}", READ[10].3)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_citation_is_not_an_invitation_to_follow() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 11:1").await;
    assert_eq!(h.shown(), ["John 11:1 (KJV)"]);
    assert!(h.orchestrator.subscribe_reading().borrow().is_none());
    h.say(READ[8].3).await;
    h.say(READ[9].3).await;
    assert!(h.shown().is_empty());
}

#[tokio::test(start_paused = true)]
async fn open_reading_needs_consent_and_clear_revokes_it() {
    for choice in [None, Some(false), Some(true)] {
        let h = harness(true);
        h.orchestrator.start_from_ui(config(true)).await.unwrap();
        let offers = h.orchestrator.subscribe_reading();
        h.say("I will start my reading from John 11 and verse 1")
            .await;
        settle().await;
        assert_eq!(h.shown(), ["John 11:1 (KJV)"]);
        let offer = offers.borrow().clone().expect("offer");
        h.orchestrator.choose_reading("old-passage", true).await;
        assert!(!offers.borrow().as_ref().unwrap().approved);
        if let Some(yes) = choice {
            h.orchestrator.choose_reading(&offer.passage_id, yes).await;
            if yes {
                h.orchestrator.clear_text().await;
                h.engine_log.take();
            }
            assert!(offers.borrow().is_none());
        }
        h.say(READ[8].3).await;
        h.say(READ[9].3).await;
        assert!(h.shown().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn reading_approval_does_not_follow_a_change_of_passage() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    let offers = h.orchestrator.subscribe_reading();
    h.say("I will start my reading from").await;
    h.say("Luke 1:5").await;
    let offer = offers.borrow().clone().unwrap();
    h.orchestrator.choose_reading(&offer.passage_id, true).await;
    assert!(offers.borrow().as_ref().unwrap().approved);
    h.say("John 11:1").await;
    assert!(offers.borrow().is_none());
    h.say(READ[8].3).await;
    assert_eq!(h.shown(), ["Luke 1:5 (KJV)", "John 11:1 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn an_explicit_end_keeps_the_regular_range_controls() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("I will start reading from Luke chapter one verses five to six")
        .await;
    assert!(h.orchestrator.subscribe_reading().borrow().is_none());
    h.say(READ[2].3).await;
    h.say(READ[3].3).await;
    h.say(READ[4].3).await;
    assert_eq!(h.shown(), ["Luke 1:5 (KJV)", "Luke 1:6 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn commentary_holds_a_completed_verse_and_resume_steps_once() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Luke 1:5-7").await;
    assert_eq!(h.shown(), ["Luke 1:5 (KJV)"]);
    h.say(&format!("{}. Let me explain this.", READ[2].3)).await;
    h.say("Brothers and sisters, consider what happened").await;
    h.say("Let me read that again").await;
    h.say(READ[2].3).await;
    assert!(h.shown().is_empty());
    h.say("Please let's read on.").await;
    h.say("Let's read on.").await;
    assert_eq!(h.shown(), ["Luke 1:6 (KJV)"]);
    h.say(READ[3].3).await;
    assert_eq!(h.shown(), ["Luke 1:7 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn explanation_and_repeated_opening_do_not_consume_the_rest_of_a_verse() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Luke 1:5-6").await;
    h.shown();
    h.say("There was in the days of Herod").await;
    h.say("There was in the days of Herod").await;
    h.say("Notice how the king of Judaea had a certain priest named Zacharias")
        .await;
    assert!(h.shown().is_empty());
    h.say("the king of Judaea a certain priest named Zacharias")
        .await;
    assert_eq!(h.shown(), ["Luke 1:6 (KJV)"]);
}

#[test]
fn omitted_automation_fields_agree_with_new_install_settings() {
    use kairo_domain::settings::{ContextSpeech, ScriptureSettings};
    let settings = ScriptureSettings::default();
    let cfg = config(settings.auto_mode);
    assert!(cfg.auto_mode && cfg.follow_along && cfg.auto_present_passages);
    assert_eq!(cfg.context_speech, ContextSpeech::On);
    assert_eq!(cfg.follow_words_left, settings.follow_words_left);
    assert!(!cfg.context_requests);
    let mut stored = serde_json::to_value(settings).unwrap();
    stored["autoPresentPassages"] = json!(false);
    stored["followAlong"] = json!(false);
    let opted_out: ScriptureSettings = serde_json::from_value(stored).unwrap();
    assert!(!opted_out.follow_along && !opted_out.auto_present_passages);
    let saved = serde_json::to_value(opted_out).unwrap();
    assert_eq!(saved["autoPresentPassages"], false);
    assert_eq!(saved["followAlong"], false);
}

#[tokio::test(start_paused = true)]
async fn open_reading_waits_for_evidence_after_a_missed_last_word() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Let's read Luke chapter 1 verse 5.").await;
    assert_eq!(h.shown(), ["Luke 1:5 (KJV)"]);
    h.say("There was in the days of Herod the king of Judaea a certain priest named Zach")
        .await;
    h.say("Do we understand what it means to be righteous before God?")
        .await;
    h.interim("And they were both righteous before God").await;
    assert!(h.shown().is_empty());
    h.say("And they were both just before God").await;
    assert_eq!(h.shown(), ["Luke 1:6 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn follow_along_off_leaves_the_verse_for_the_operator() {
    let h = harness(true);
    let mut config = following(true);
    config.follow_along = false;
    h.orchestrator.start_from_ui(config).await.unwrap();
    h.say("Proverbs 5:15-16").await;
    settle().await;
    h.engine_log.take();
    h.say(READ[0].3).await;
    h.say(READ[1].3).await;
    tokio::time::sleep(Duration::from_secs(20)).await;
    settle().await;
    assert!(h.engine_log.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn let_us_continue_after_an_aside_resumes_where_the_reading_stopped() {
    let h = harness(true);
    h.orchestrator
        .start_from_ui(following(false))
        .await
        .unwrap();
    h.say("Let's read Luke chapter 1 verses 5 to 7.").await;
    settle().await;
    h.say(READ[2].3).await;
    settle().await;
    assert_eq!(
        h.engine_log.take().last().unwrap(),
        &format!("ShowSlide screen Luke 1:6 (KJV) | {}", READ[3].3)
    );
    tokio::time::sleep(Duration::from_secs(30)).await;
    h.say("This reminds me of Romans 8:28.").await;
    settle().await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    h.engine_log.take();
    h.say("Let's continue our reading.").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen Luke 1:6 (KJV) | {}", READ[3].3)],
        "verse 5 was read through; verse 6 was left half-read"
    );
}

#[tokio::test(start_paused = true)]
async fn dismissing_a_card_lets_the_same_verse_come_back() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.say("John 3:16").await;
    h.say("John 3:16").await;
    assert_eq!(h.cards(), ["John 3:16"], "a repeat is deduplicated");
    let id = h.scripture.cards.lock().unwrap()[0].id.clone();
    h.orchestrator.dismiss_suggestion(&id).await;
    assert_eq!(*h.scripture.dismissed.lock().unwrap(), [id]);
    h.say("John 3:16").await;
    assert_eq!(h.cards(), ["John 3:16", "John 3:16"]);
    assert!(
        h.engine_log.take().is_empty(),
        "manual mode never presents by itself"
    );
}

#[tokio::test(start_paused = true)]
async fn next_verse_right_after_follow_along_moved_does_not_step_twice() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    let id = h.scripture.cards.lock().unwrap()[0].id.clone();
    h.orchestrator.approve_suggestion(&id).await;
    h.engine_log.take();
    // Follow-along has just moved on; the preacher then says "next verse".
    h.orchestrator.note_follow_step();
    h.say("Next verse.").await;
    settle().await;
    assert!(h.engine_log.take().is_empty(), "already showing");
    // Later, the same words step on.
    tokio::time::sleep(Duration::from_millis(4100)).await;
    h.say("Okay, next verse.").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:17 (KJV) | John 3:17 text"]
    );
}

#[tokio::test(start_paused = true)]
async fn approving_presents_and_next_verse_steps_on() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.say("John 3:16").await;
    let id = h.scripture.cards.lock().unwrap()[0].id.clone();
    h.orchestrator.approve_suggestion(&id).await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:16 (KJV) | John 3:16 text"]
    );
    // Manual mode: the spoken command becomes a card, not a push.
    h.orchestrator.set_auto_mode(false).await;
    h.say("Next verse.").await;
    assert_eq!(h.cards().last().unwrap(), "John 3:17");
    h.orchestrator.set_auto_mode(true).await;
    h.say("Okay, next verse.").await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:17 (KJV) | John 3:17 text"]
    );
}

#[tokio::test(start_paused = true)]
async fn stop_cancels_countdowns_and_restore_needs_a_service() {
    let h = harness_with(true, true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    let snapshot = h.orchestrator.recovery_snapshot().await.unwrap();
    assert_eq!(snapshot["pendingSuggestions"].as_array().unwrap().len(), 1);
    h.orchestrator.stop().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    settle().await;
    assert!(h.engine_log.take().is_empty());
    assert!(h.orchestrator.stats().await.is_none());
    assert!(h.orchestrator.recovery_snapshot().await.is_none());

    let nobody = harness(false);
    assert_eq!(
        nobody
            .orchestrator
            .restore_session(&snapshot)
            .await
            .unwrap_err(),
        NO_ACTIVE_SERVICE
    );
    let again = harness(true);
    again.orchestrator.restore_session(&snapshot).await.unwrap();
    assert!(again.orchestrator.status().await.running);
    assert_eq!(again.cards(), ["John 3:16"]);
    assert_eq!(again.stt.history().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn lyrics_documents_backgrounds_and_clearing() {
    let h = harness(true);
    assert_eq!(
        h.orchestrator
            .present_lyric_slide("Song", "  ", None, None, None)
            .await
            .unwrap_err(),
        "Slide is empty — nothing to push."
    );
    let next = ProgramSlideInfo {
        reference: "Song 2".into(),
        text: "next".into(),
    };
    h.orchestrator
        .present_lyric_slide("Song", "Amazing grace", None, None, Some(next))
        .await
        .unwrap();
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Song | Amazing grace"]
    );
    assert_eq!(h.program_log.take(), ["Program slide Song next=Song 2"]);
    assert!(
        h.orchestrator
            .present_document_page("/doc/p1.png", None)
            .await
    );
    assert_eq!(
        h.engine_log.take(),
        [
            "SwapDocumentPage screen /doc/p1.png",
            "ShowDocument screen /doc/p1.png"
        ]
    );
    assert!(
        !h.orchestrator.present_live_background().await,
        "no live background"
    );
    assert!(h.orchestrator.test_overlay().await);
    assert_eq!(
        h.engine_log.take()[0],
        "ShowSlide screen John 3:16 (KJV) | For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life."
    );
    assert!(h.orchestrator.clear_text().await);
    assert_eq!(h.engine_log.take(), ["ClearText screen", "Clear screen"]);
    assert!(h.orchestrator.clear_overlay().await);
    assert_eq!(h.engine_log.take(), ["Clear screen"]);
    assert_eq!(
        h.program_log.take(),
        ["Program clearCurrent", "Program clear"]
    );
}

#[tokio::test(start_paused = true)]
async fn retranslating_a_card_keeps_the_new_copy() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.say("John 3:16").await;
    let card = h.scripture.cards.lock().unwrap()[0].clone();
    let updated = h
        .orchestrator
        .retranslate_suggestion(card, "NKJV")
        .await
        .unwrap();
    assert_eq!(
        (updated.translation.as_str(), updated.verses.len()),
        ("NKJV", 1)
    );
    h.orchestrator.approve_suggestion(&updated.id).await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen John 3:16 (NKJV) | John 3:16 text"]
    );
}

/// Speech final to the engine's ShowSlide, without the operator delay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn speech_final_to_show_slide_latency() {
    let h = harness(true);
    let mut cfg = config(true);
    cfg.auto_present_delay_sec = 0.0;
    h.orchestrator.start_from_ui(cfg).await.unwrap();
    let mut samples = Vec::new();
    let refs: Vec<String> = (1..=21u32)
        .map(|c| format!("John {c}:{}", (c % 9) + 1))
        .chain((1..=16u32).map(|c| format!("Romans {c}:{}", (c % 9) + 1)))
        .chain((1..=3u32).map(|c| format!("Acts {c}:{}", c + 1)))
        .collect();
    for text in &refs {
        let before = h.shown_at.lock().unwrap().len();
        let sent = tokio::time::Instant::now();
        h.say(text).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while h.shown_at.lock().unwrap().len() == before {
            assert!(
                tokio::time::Instant::now() < deadline,
                "{text} never reached the engine"
            );
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        samples.push(h.shown_at.lock().unwrap()[before] - sent);
    }
    samples.sort();
    eprintln!(
        "speech final to ShowSlide: p50 {:?} p95 {:?} max {:?}",
        samples[20], samples[37], samples[39]
    );
    assert!(samples[37] < Duration::from_millis(100));
}

// ─── TypeScript oracle ──────────────────────────────────────────────────────

fn scenarios() -> serde_json::Value {
    json!({ "scenarios": [
        { "autoMode": true, "steps": [{ "say": "Turn with me to John 3:16" }, { "wait": 1100 }, { "say": "Okay, next verse." }, { "wait": 50 }] },
        { "autoMode": true, "steps": [{ "say": "John 3:16" }, { "wait": 500 }, { "say": "Romans 8:28" }, { "wait": 1500 }] },
        { "autoMode": false, "steps": [{ "say": "John 3:16" }, { "say": "John 3:16" }, { "approve": 0 }, { "say": "Next verse." }, { "wait": 50 }] },
        { "autoMode": true, "steps": [{ "say": "Romans 8:28-30" }, { "wait": 1500 }, { "approve": 1 }, { "wait": 50 }] },
        { "autoMode": true, "steps": [{ "say": "John 3:16 in the NIV" }, { "wait": 1100 }] },
        { "autoMode": true, "steps": [{ "say": "John 3:16" }, { "wait": 1100 }, { "say": "John 3:16" }, { "wait": 1100 }] },
        { "autoMode": true, "steps": [{ "say": "Romans chapter eight" }, { "wait": 6500 }] },
        { "autoMode": true, "steps": [{ "say": "John 3:16" }, { "wait": 1100 }, { "say": "Previous verse." }, { "wait": 50 }, { "say": "Go back one." }, { "wait": 50 }] },
        { "autoMode": true, "steps": [{ "say": "Next week we read Romans." }, { "wait": 100 }, { "say": "Next verse." }, { "wait": 100 }] },
        { "autoMode": true, "steps": [{ "say": "John 3:16 and Romans 8:28" }, { "wait": 1500 }] },
        { "autoMode": false, "steps": [{ "say": "Ephesians 2:8" }, { "auto": true }, { "say": "Next verse." }, { "wait": 50 }, { "say": "Philippians 4:13" }, { "wait": 1100 }] },
    ]})
}

async fn run_native(scenario: &serde_json::Value) -> serde_json::Value {
    let h = harness(true);
    h.orchestrator
        .start_from_ui(config(scenario["autoMode"].as_bool().unwrap()))
        .await
        .unwrap();
    for step in scenario["steps"].as_array().unwrap() {
        if let Some(text) = step["say"].as_str() {
            h.say(text).await;
        } else if let Some(ms) = step["wait"].as_u64() {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            settle().await;
        } else if let Some(index) = step["approve"].as_u64() {
            let ids = h.orchestrator.pending_ids().await;
            h.orchestrator
                .approve_suggestion(&ids[index as usize])
                .await;
            settle().await;
        } else if let Some(auto) = step["auto"].as_bool() {
            h.orchestrator.set_auto_mode(auto).await;
        }
    }
    h.orchestrator.stop().await;
    json!({ "cards": h.cards(), "calls": *h.calls.lock().unwrap() })
}

/// The same scenarios through Electron's real orchestrator, detector and
/// wiring with recording stubs (`tools/ts-oracle/modules/orchestrator`).
#[tokio::test(start_paused = true)]
#[ignore = "requires the Electron checkout and its node_modules"]
async fn engine_calls_match_the_typescript_orchestrator() {
    use std::io::Write;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let electron = std::env::var_os("KAIRO_ELECTRON_DIR")
        .map_or_else(|| root.join("../kairo-presenter"), std::path::PathBuf::from)
        .canonicalize()
        .unwrap();
    let oracle = root
        .join("tools/ts-oracle/modules/orchestrator")
        .canonicalize()
        .unwrap();
    let input = scenarios();
    let mut child = std::process::Command::new(electron.join("node_modules/.bin/electron"))
        .args(["--import", "tsx", "--require"])
        .arg(oracle.join("preload.cjs"))
        .args(["--require", "./scripts/test-setup.cjs"])
        .arg(oracle.join("child.mts"))
        .current_dir(&electron)
        .env("ELECTRON_RUN_AS_NODE", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let scenarios = input["scenarios"].as_array().unwrap();
    assert_eq!(expected.len(), scenarios.len());
    for (scenario, expected) in scenarios.iter().zip(expected) {
        let found = run_native(scenario).await;
        assert_eq!(found, expected, "{scenario}");
    }
    eprintln!("{} orchestrator scenarios matched", scenarios.len());
}

#[tokio::test(start_paused = true)]
async fn a_verse_the_operator_adds_to_the_row_is_followed_into() {
    let h = harness(true);
    let mut progress = h.orchestrator.subscribe_follow_progress();
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Let's read Luke chapter 1 verse 5.").await;
    settle().await;
    h.engine_log.take();
    let mut passage = None;
    while let Ok(p) = progress.try_recv() {
        passage = p.map(|p| p.passage_id).or(passage);
    }
    let added: ScriptureSuggestion = serde_json::from_value(json!({
        "id": "operator-adjacent-6",
        "reference": "Luke 1:6",
        "verses": [{ "book": "Luke", "chapter": 1, "verse": 6, "text": READ[3].3 }],
        "translation": "KJV",
        "confidence": 1,
        "source": "manual",
        "triggerText": "",
        "passageId": passage.unwrap(),
        "passageIndex": 1,
        "passageLength": 2,
    }))
    .unwrap();
    h.orchestrator.register_suggestion(added).await;
    h.say(READ[2].3).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen Luke 1:6 (KJV) | {}", READ[3].3)],
        "the added verse is next, so the passage does not end and clear"
    );
}

#[tokio::test(start_paused = true)]
async fn verses_announced_after_the_passage_wait_their_turn() {
    let h = harness(true);
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Let's read Luke chapter 1 verses 5 to 6.").await;
    settle().await;
    assert_eq!(h.engine_log.take().len(), 1, "verse 5 goes up");
    h.say("and then I'll read 9").await;
    settle().await;
    assert!(
        h.engine_log.take().is_empty(),
        "verse 9 joins the passage instead of jumping the screen"
    );
    h.say(READ[2].3).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        [format!("ShowSlide screen Luke 1:6 (KJV) | {}", READ[3].3)]
    );
    h.say(READ[3].3).await;
    settle().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Luke 1:9 (KJV) | Luke 1:9 text"],
        "after verse 6 comes the announced verse 9"
    );
}

#[tokio::test(start_paused = true)]
async fn live_files_reach_a_screen_with_theme_backgrounds_off() {
    use kairo_domain::media::MediaKind;
    let h = harness_with_backgrounds(true, false, false);
    for (ext, kind) in [("png", MediaKind::Image), ("mp4", MediaKind::Video)] {
        let path = format!("/media/slide.{ext}");
        *h.media.live.lock().unwrap() = Some(MediaItem {
            id: "slide".into(),
            name: "slide".into(),
            path: path.clone(),
            kind,
            ext: ext.into(),
            folder: String::new(),
            size_bytes: 100.,
        });
        assert!(h.orchestrator.present_live_background().await);
        assert_eq!(
            h.engine_log.take(),
            [format!("SetBackground screen {path}")]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_theme_reaches_the_text_already_on_air() {
    let h = harness(true);
    let recolour = |color: &str| {
        let mut overlay = h.settings.0.lock().unwrap();
        overlay.outputs[0].theme.verse.color = color.into();
    };
    // Nothing on air: nothing is drawn.
    recolour("#111111");
    h.orchestrator.retheme().await;
    assert!(h.engine_log.take().is_empty());

    h.orchestrator
        .present_lyric_slide("Song", "Amazing grace", None, None, None)
        .await
        .unwrap();
    h.engine_log.take();
    // The same theme again is not redrawn.
    h.orchestrator.retheme().await;
    assert!(h.engine_log.take().is_empty());

    recolour("#222222");
    h.orchestrator.retheme().await;
    assert_eq!(
        h.engine_log.take(),
        ["ShowSlide screen Song | Amazing grace"]
    );
    let shown = h.engine.shown_text("screen").unwrap();
    assert_eq!(shown.theme.verse.color, "#222222");

    h.orchestrator.clear_overlay().await;
    h.engine_log.take();
    recolour("#333333");
    h.orchestrator.retheme().await;
    assert!(h.engine_log.take().is_empty(), "cleared text stays cleared");
}

// ─── Plan 012: following what the preacher wants ────────────────────────────

/// Long enough for every countdown and chapter wait.
async fn let_pass(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn what_is_said_decides_what_goes_up() {
    let passages = |on| {
        let mut config = config(true);
        config.auto_present_passages = on;
        config
    };
    let cases: &[(&[&str], &[&str])] = &[
        (
            &["Give me the sixteenth verse of the third chapter of John"],
            &["John 3:16 (KJV)"],
        ),
        (
            &[
                "Second epistle of Paul to Timothy",
                "chapter one",
                "pick it from seven",
            ],
            &["2 Timothy 1:7 (KJV)"],
        ),
        (
            &["John three sixteen, sorry, seventeen"],
            &["John 3:17 (KJV)"],
        ),
        (
            &["Don't put John three sixteen up yet", "Put it up now"],
            &["John 3:16 (KJV)"],
        ),
        (&["Don't put John three sixteen up yet"], &[]),
        (&["Don't put", "John three sixteen up yet"], &[]),
        (&["We'll come to Romans eight twenty-eight later"], &[]),
        (
            &["Don't show John, give me Mark 4:38"],
            &["Mark 4:38 (KJV)"],
        ),
        (
            &[
                "Romans 8:28",
                "There were twenty-eight people here last week",
                "Do not be afraid",
            ],
            &["Romans 8:28 (KJV)"],
        ),
        (
            &[
                "Romans 8:28",
                "Next verse… back two… give me that in Amplified",
            ],
            &[
                "Romans 8:28 (KJV)",
                "Romans 8:29 (KJV)",
                "Romans 8:27 (KJV)",
                "Romans 8:27 (AMPC)",
            ],
        ),
        (
            &[
                "Turn to Romans 8:28",
                "Back one",
                "Give me that in the Amplified",
                "John 3:16",
                "Back to where we stopped in Romans",
            ],
            &[
                "Romans 8:28 (KJV)",
                "Romans 8:27 (KJV)",
                "Romans 8:27 (AMPC)",
                "John 3:16 (KJV)",
                "Romans 8:27 (AMPC)",
            ],
        ),
        (
            &["Romans 8:1", "Go back two"],
            &["Romans 8:1 (KJV)", "Romans 7:24 (KJV)"],
        ),
        (&["Show Romans 8:28-30"], &["Romans 8:28 (KJV)"]),
        (&["John 3:99", "Next verse", "Put that up"], &[]),
        (
            &[
                "Don't put John 3:16 up yet",
                "Turn to Luke 1:5",
                "Put that up",
            ],
            &["Luke 1:5 (KJV)"],
        ),
    ];
    for (said, expected) in cases {
        let h = harness(true);
        h.orchestrator.start_from_ui(passages(true)).await.unwrap();
        for text in *said {
            h.say(text).await;
        }
        let_pass(8).await;
        assert_eq!(h.shown(), *expected, "{said:?}");

        // The same words with Auto Mode off change nothing by any route,
        // and approving the last card still works.
        let h = harness(true);
        let mut manual = passages(true);
        manual.auto_mode = false;
        h.orchestrator.start_from_ui(manual).await.unwrap();
        for text in *said {
            h.say(text).await;
        }
        let_pass(8).await;
        assert_eq!(h.shown(), [""; 0], "manual: {said:?}");
        let last = h.orchestrator.pending_ids().await.pop();
        if let Some(id) = last {
            h.orchestrator.approve_suggestion(&id).await;
            assert_eq!(h.shown().len(), 1, "approving: {said:?}");
        }

        // Stopped, nothing is heard at all.
        let h = harness(true);
        h.orchestrator.start_from_ui(passages(true)).await.unwrap();
        h.orchestrator.stop().await;
        for text in *said {
            let _ = h.transcripts.send(TranscriptEvent::Final(
                serde_json::from_value(json!({
                    "id": text, "text": text, "words": [], "timestamp": 0, "duration": 1, "isFinal": true
                }))
                .unwrap(),
            ));
        }
        let_pass(8).await;
        assert_eq!(h.shown(), [""; 0], "stopped: {said:?}");
    }
    let h = harness(true);
    h.orchestrator.start_from_ui(passages(false)).await.unwrap();
    h.say("Show Romans 8:28-30").await;
    assert_eq!(h.shown(), [""; 0]);
    assert_eq!(h.cards(), ["Romans 8:28", "Romans 8:29", "Romans 8:30"]);
}

#[tokio::test(start_paused = true)]
async fn live_speech_revised_by_its_final_leaves_one_verse() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.interim("John three sixteen").await;
    h.say("John three sixty").await;
    assert_eq!(h.shown(), ["John 3:16 (KJV)"], "once");

    // In manual mode the misheard card goes.
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.interim("Romans 8:28").await;
    assert_eq!(h.orchestrator.pending_ids().await.len(), 1);
    h.say("Romans 8:38").await;
    let cards = h.scripture.cards.lock().unwrap().clone();
    let gone: Vec<_> = cards
        .iter()
        .filter(|c| c.retracted == Some(true))
        .map(|c| c.reference.as_str())
        .collect();
    assert_eq!(gone, ["Romans 8:28"]);
    assert_eq!(h.orchestrator.pending_ids().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn waiting_stops_a_countdown_and_a_lookup() {
    let h = harness_with(true, true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    h.say("Hold on").await;
    let_pass(3).await;
    assert_eq!(h.shown(), [""; 0], "the countdown");
    assert_eq!(h.orchestrator.pending_ids().await.len(), 1, "still offered");

    let h = harness(true);
    let gate = Arc::new(tokio::sync::Notify::new());
    *h.scripture.slow.lock().unwrap() = Some(("John".into(), gate.clone()));
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    h.say("Don't put that up yet").await;
    gate.notify_one();
    let_pass(3).await;
    assert_eq!(h.shown(), [""; 0], "the lookup");
}

#[tokio::test(start_paused = true)]
async fn the_operator_wins_over_a_lookup_and_a_countdown() {
    for action in ["approve", "lyrics", "clear", "auto off", "restart"] {
        for quotes in [true, false] {
            let h = harness_with(true, quotes);
            h.orchestrator.start_from_ui(config(true)).await.unwrap();
            h.orchestrator.set_auto_mode(false).await;
            h.say("Mark 4:38").await;
            let mark = h.orchestrator.pending_ids().await.pop().unwrap();
            h.orchestrator.set_auto_mode(true).await;
            let gate = Arc::new(tokio::sync::Notify::new());
            if !quotes {
                *h.scripture.slow.lock().unwrap() = Some(("John".into(), gate.clone()));
            }
            h.say("John 3:16").await;
            match action {
                "approve" => {
                    h.orchestrator.approve_suggestion(&mark).await;
                }
                "lyrics" => h
                    .orchestrator
                    .present_lyric_slide("Song", "la", None, None, None)
                    .await
                    .unwrap(),
                "clear" => {
                    h.orchestrator.clear_text().await;
                }
                "auto off" => h.orchestrator.set_auto_mode(false).await,
                _ => {
                    h.orchestrator.stop().await;
                    h.orchestrator.start_from_ui(config(true)).await.unwrap();
                }
            }
            gate.notify_one();
            let_pass(5).await;
            let john: Vec<_> = h
                .shown()
                .into_iter()
                .filter(|s| s.starts_with("John"))
                .collect();
            assert_eq!(john, [""; 0], "{action}, quotes {quotes}");
        }
    }
}

/// The model answers "John 3:16, explicitly" once let go.
struct SlowModel(Arc<tokio::sync::Notify>);

impl ManagedDetectorTransport for SlowModel {
    fn request(
        &self,
        _: kairo_domain::cloud::ManagedRequest,
    ) -> BoxFuture<'_, Result<serde_json::Value, ModelError>> {
        Box::pin(async {
            self.0.notified().await;
            let answer = json!([{
                "book": "John", "chapter": 3, "verseStart": 16, "verseEnd": null,
                "confidence": 0.95, "detectionType": "explicit", "sourceText": "John verse 16",
            }]);
            Ok(json!({"choices": [{"message": {"content": answer.to_string()}}]}))
        })
    }
}

#[tokio::test(start_paused = true)]
async fn a_model_answer_cannot_replace_what_the_operator_chose() {
    for takes_over in [false, true] {
        let gate = Arc::new(tokio::sync::Notify::new());
        let h = build(true, false, true, Some(Arc::new(SlowModel(gate.clone()))));
        h.orchestrator.start_from_ui(config(true)).await.unwrap();
        h.say("Mark 4:38").await;
        h.say("It is written that he loved the world").await;
        let_pass(3).await;
        if takes_over {
            h.orchestrator
                .present_lyric_slide("Song", "la", None, None, None)
                .await
                .unwrap();
        }
        h.shown();
        gate.notify_one();
        let_pass(5).await;
        assert_eq!(h.cards().last().unwrap(), "John 3:16", "still offered");
        let expected: &[&str] = if takes_over {
            &[]
        } else {
            &["John 3:16 (KJV)"]
        };
        assert_eq!(h.shown(), expected, "operator {takes_over}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_next_verse_already_shown_is_used_up() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    h.shown();
    h.orchestrator.note_follow_step();
    h.say_as("a", "Next verse").await;
    let_pass(5).await;
    h.say_as("a", "Next verse").await;
    assert_eq!(h.shown(), [""; 0], "a duplicate final");
    h.say_as("b", "Next verse").await;
    assert_eq!(h.shown(), ["John 3:17 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn a_translation_we_lack_waits_for_a_yes() {
    let h = harness(true);
    // "AMP" is the Classic edition in the catalogue.
    h.scripture.missing.lock().unwrap().push("AMPC".into());
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Give me John 3:16 in AMP").await;
    let_pass(3).await;
    assert_eq!(h.shown(), [""; 0]);
    let card = h.scripture.cards.lock().unwrap()[0].clone();
    assert_eq!(card.translation, "KJV");
    assert_eq!(card.requested_translation.as_deref(), Some("AMPC"));
    h.orchestrator.approve_suggestion(&card.id).await;
    assert_eq!(h.shown(), ["John 3:16 (KJV)"]);
    h.say("Give me that in AMP").await;
    assert_eq!(h.shown(), [""; 0], "the verse stays as it is");
}

#[tokio::test(start_paused = true)]
async fn a_verse_no_screen_took_goes_up_when_asked_again() {
    use std::sync::atomic::Ordering;
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.engine.refuse.store(true, Ordering::SeqCst);
    h.say("John 3:16").await;
    h.engine.refuse.store(false, Ordering::SeqCst);
    h.shown();
    h.say("John 3:16").await;
    assert_eq!(h.shown(), ["John 3:16 (KJV)"]);
    h.say("John 3:16").await;
    assert_eq!(h.shown(), [""; 0], "now it is up");
}

#[tokio::test(start_paused = true)]
async fn reading_on_keeps_a_held_verse_waiting() {
    let h = harness(true);
    h.orchestrator
        .start_from_ui(following(false))
        .await
        .unwrap();
    h.say("Proverbs 5:15-16").await;
    h.say("Don't put John 3:16 up yet").await;
    h.say(READ[0].3).await;
    assert_eq!(
        h.shown(),
        ["Proverbs 5:15 (KJV)", "Proverbs 5:16 (KJV)"],
        "the held verse does not move the reading"
    );
    h.say("Put it up now").await;
    assert_eq!(h.shown(), ["John 3:16 (KJV)"]);
}

#[tokio::test(start_paused = true)]
async fn switching_instructions_off_mid_service_keeps_the_screen() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("Romans 8:28").await;
    h.say("Don't put John 3:16 up yet").await;
    h.shown();
    let off = kairo_domain::settings::ScriptureAutomation {
        context_speech: kairo_domain::settings::ContextSpeech::Off,
        ..Default::default()
    };
    h.orchestrator.set_automation(off).await;
    h.say("Put it up now").await;
    let_pass(3).await;
    assert!(h.engine_log.take().is_empty());
    h.say("Mark 4:38").await;
    assert_eq!(h.shown(), ["Mark 4:38 (KJV)"]);
}

fn staged(speech: kairo_domain::settings::ContextSpeech) -> OrchestratorConfig {
    OrchestratorConfig {
        context_speech: speech,
        ..config(true)
    }
}

#[tokio::test(start_paused = true)]
async fn each_stage_trusts_spoken_instructions_a_little_more() {
    use kairo_domain::settings::ContextSpeech::*;
    let hold: &[&str] = &["Don't put John 3:16 up yet", "Put it up now"];
    let corrected: &[&str] = &["John 3:16", "Sorry, seventeen."];
    let plain: &[&str] = &["Romans 8:28", "Next verse"];
    let chain: &[&str] = &["Romans 8:28", "Go back two"];
    let cases = [
        // Off and observing answer alike: observing must change nothing.
        (Off, hold, vec!["John 3:16 (KJV)"]),
        (Observe, hold, vec!["John 3:16 (KJV)"]),
        (Suggest, hold, vec![]),
        (On, hold, vec!["John 3:16 (KJV)"]),
        (Suggest, corrected, vec!["John 3:16 (KJV)"]),
        (On, corrected, vec!["John 3:16 (KJV)", "John 3:17 (KJV)"]),
        (
            Suggest,
            plain,
            vec!["Romans 8:28 (KJV)", "Romans 8:29 (KJV)"],
        ),
        (Observe, chain, vec!["Romans 8:28 (KJV)"]),
        (Suggest, chain, vec!["Romans 8:28 (KJV)"]),
        (On, chain, vec!["Romans 8:28 (KJV)", "Romans 8:26 (KJV)"]),
    ];
    let mut quiet = Vec::new();
    for (stage, said, expected) in cases {
        let h = harness(true);
        h.orchestrator.start_from_ui(staged(stage)).await.unwrap();
        let mut shown = Vec::new();
        for text in said {
            h.say(text).await;
            shown.extend(h.shown());
        }
        let_pass(8).await;
        shown.extend(h.shown());
        assert_eq!(shown, expected, "{stage:?}: {said:?}");
        if said == hold && matches!(stage, Off | Observe) {
            let pending = h.orchestrator.pending_ids().await.len();
            let dismissed = h.scripture.dismissed.lock().unwrap().len();
            quiet.push((h.cards(), dismissed, pending));
        }
        if stage == Suggest && said != plain && said != chain {
            assert!(!h.cards().is_empty(), "{said:?}: still offered");
        }
    }
    assert_eq!(quiet[0], quiet[1], "observing leaves the same cards");
}

#[tokio::test(start_paused = true)]
async fn observing_counts_where_the_rules_differ_and_says_nothing() {
    use kairo_domain::settings::ContextSpeech::Observe;
    let detector = LiveDetector::new(None, ModelConfig::default(), None, Arc::new(|| None));
    detector.set_context(Observe, false);
    let mut events = detector.subscribe();
    for (n, (text, differences)) in [
        ("John 3:16", 0),
        ("Not yet", 1),
        ("Turn to Luke 4:18", 1),
        ("We'll come to Romans 8:28 later", 2),
    ]
    .into_iter()
    .enumerate()
    {
        let result = serde_json::from_value(json!({
            "id": n.to_string(), "text": text, "words": [], "timestamp": 0, "duration": 1,
            "isFinal": true
        }))
        .unwrap();
        detector.on_final(&result);
        assert_eq!(detector.differences(), differences, "{text}");
    }
    while let Ok(event) = events.try_recv() {
        assert!(
            matches!(event, DetectorEvent::Detection(_)),
            "the shadow's decision leaked: {event:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn changing_stage_drops_what_was_on_its_way() {
    use kairo_domain::settings::{ContextSpeech::Observe, ScriptureAutomation};
    let h = harness_with(true, true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    h.orchestrator
        .set_automation(ScriptureAutomation {
            context_speech: Observe,
            ..Default::default()
        })
        .await;
    let_pass(5).await;
    assert_eq!(h.shown(), [""; 0]);
    assert_eq!(h.orchestrator.pending_ids().await.len(), 1, "still offered");
}

/// Records what is sent and answers with nothing.
#[derive(Default)]
struct Recorder(Mutex<Vec<kairo_domain::cloud::ManagedRequest>>);

impl ManagedDetectorTransport for Recorder {
    fn request(
        &self,
        request: kairo_domain::cloud::ManagedRequest,
    ) -> BoxFuture<'_, Result<serde_json::Value, ModelError>> {
        self.0.lock().unwrap().push(request);
        Box::pin(async { Ok(json!({"choices": [{"message": {"content": "[]"}}]})) })
    }
}

#[tokio::test(start_paused = true)]
async fn context_is_sent_only_when_asked_for_and_never_offline() {
    use kairo_domain::settings::ContextSpeech;
    let said = "It is written that he loved the world";
    for (stage, requests, offline) in [
        (ContextSpeech::On, true, false),
        (ContextSpeech::On, false, false),
        (ContextSpeech::Observe, false, false),
        (ContextSpeech::On, true, true),
        (ContextSpeech::Observe, true, true),
    ] {
        let sent = Arc::new(Recorder::default());
        let detector = LiveDetector::new(
            Some(sent.clone()),
            ModelConfig::default(),
            None,
            Arc::new(|| None),
        );
        detector.set_fallback_mode(offline);
        detector.set_context(stage, requests);
        for (n, text) in ["Turn to Romans 8:28", said].into_iter().enumerate() {
            let result = serde_json::from_value(json!({
                "id": n.to_string(), "text": text, "words": [], "timestamp": 0, "duration": 1,
                "isFinal": true
            }))
            .unwrap();
            detector.on_final(&result);
        }
        let_pass(5).await;
        let sent = sent.0.lock().unwrap();
        // Observing sends nothing of its own.
        assert_eq!(
            sent.len(),
            usize::from(!offline),
            "{stage:?} {requests} {offline}"
        );
        if let Some(request) = sent.first() {
            let body = request.body.as_ref().unwrap().to_string();
            assert_eq!(body.contains("Romans 8:28-28"), requests);
        }
    }
}

#[tokio::test]
async fn a_trace_ends_at_the_frame_the_audience_sees() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("John 3:16").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let records = h.traces.recent_with_metrics(None);
    let shown = records
        .iter()
        .find(|r| r.trace.presenter_state_confirmed_at.is_some())
        .expect("a confirmed frame");
    assert!(shown.metrics.presenter_confirmation_ms.unwrap() >= 35.0);
    assert!(shown.metrics.total_ms.unwrap() >= 35.0);
}

#[tokio::test(start_paused = true)]
async fn a_held_instruction_is_not_a_reading_even_if_it_quotes_the_verse() {
    let h = harness(true);
    h.orchestrator
        .start_from_ui(following(false))
        .await
        .unwrap();
    h.say("Proverbs 5:15-16").await;
    assert_eq!(h.shown(), ["Proverbs 5:15 (KJV)"]);
    let instruction = format!("Don't show Proverbs 5:16 yet, {}", READ[0].3);
    h.interim(&instruction).await;
    h.say(&instruction).await;
    let_pass(3).await;
    assert!(h.shown().is_empty(), "follow-along bypassed a hold");
    h.say("Put it up now").await;
    assert_eq!(h.shown(), ["Proverbs 5:16 (KJV)"]);
}

/// From a sermon: the first verse of a list goes up, the others follow the
/// reading, even when the end of a verse is misheard.
#[tokio::test(start_paused = true)]
async fn a_list_of_verses_is_read_from_its_first() {
    let h = harness(true);
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Please turn your bible with me to second Chronicles chapter number eight")
        .await;
    h.interim("verse 16, 17, and 18.").await;
    h.say("verse 16, 17, and 18. It reads, and I quote,").await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["2 Chronicles 8:16 (KJV)"]);
    h.say("Now all the work of Solomon was prepared").await;
    h.say("unto the day of the foundation of the house of the Lord")
        .await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["2 Chronicles 8:17 (KJV)"]);
    h.say("then Solomon went to Ezekiel Geba").await;
    h.say("and Enna to the Sikos in the land of").await;
    let_pass(1).await;
    assert!(h.shown().is_empty(), "still verse 17");
    h.say("And Eram sent him shapes by the hands of his servants")
        .await;
    h.say("and servants that had knowledge of the sea").await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["2 Chronicles 8:18 (KJV)"]);
}

/// From a sermon: "Verse 17 of Acts 7" waited behind Acts 7:1.
#[tokio::test(start_paused = true)]
async fn a_verse_named_by_itself_goes_up_at_once() {
    let h = harness(true);
    h.orchestrator.start_from_ui(following(true)).await.unwrap();
    h.say("Acts 7:1").await;
    h.say("Verse 17 of Act seven.").await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["Acts 7:1 (KJV)", "Acts 7:17 (KJV)"]);
    h.say("Titus three verse eight and fourteen").await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["Titus 3:8 (KJV)"], "14 waits");
    h.say("Verse number 14.").await;
    let_pass(1).await;
    assert_eq!(h.shown(), ["Titus 3:14 (KJV)"], "until it is named");
}

/// From a sermon: "in Luke chapter five Jesus borrowed the boat".
#[tokio::test(start_paused = true)]
async fn a_chapter_mentioned_leaves_the_screen_alone() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    h.say("that's what you find in Luke chapter five").await;
    let_pass(8).await;
    assert_eq!(h.cards(), ["Luke 5:1"]);
    assert!(h.shown().is_empty());
}

// ─── Scenario datasets ──────────────────────────────────────────────────────

/// Every book of the Bible, with the extra ways a preacher (or speech to
/// text) names it.
const BOOKS: &[(&str, &[&str])] = &[
    ("Genesis", &[]),
    ("Exodus", &[]),
    ("Leviticus", &[]),
    ("Numbers", &[]),
    ("Deuteronomy", &[]),
    ("Joshua", &[]),
    ("Judges", &[]),
    ("Ruth", &[]),
    ("1 Samuel", &["First Samuel", "1st Samuel"]),
    ("2 Samuel", &["Second Samuel", "2nd Samuel"]),
    ("1 Kings", &["First Kings"]),
    ("2 Kings", &["Second Kings"]),
    ("1 Chronicles", &["First Chronicles"]),
    ("2 Chronicles", &["Second Chronicles"]),
    ("Ezra", &[]),
    ("Nehemiah", &[]),
    ("Esther", &[]),
    ("Job", &[]),
    ("Psalms", &["Psalm"]),
    ("Proverbs", &[]),
    ("Ecclesiastes", &[]),
    ("Song of Solomon", &["Song of Songs"]),
    ("Isaiah", &[]),
    ("Jeremiah", &[]),
    ("Lamentations", &[]),
    ("Ezekiel", &[]),
    ("Daniel", &[]),
    ("Hosea", &[]),
    ("Joel", &[]),
    ("Amos", &[]),
    ("Obadiah", &[]),
    ("Jonah", &[]),
    ("Micah", &[]),
    ("Nahum", &[]),
    ("Habakkuk", &[]),
    ("Zephaniah", &[]),
    ("Haggai", &[]),
    ("Zechariah", &[]),
    ("Malachi", &[]),
    ("Matthew", &[]),
    ("Mark", &[]),
    ("Luke", &[]),
    ("John", &["Saint John"]),
    ("Acts", &["Acts of the Apostles"]),
    ("Romans", &[]),
    ("1 Corinthians", &["First Corinthians", "1st Corinthians"]),
    ("2 Corinthians", &["Second Corinthians"]),
    ("Galatians", &[]),
    ("Ephesians", &[]),
    ("Philippians", &[]),
    ("Colossians", &[]),
    ("1 Thessalonians", &["First Thessalonians"]),
    ("2 Thessalonians", &["Second Thessalonians"]),
    ("1 Timothy", &["First Timothy"]),
    ("2 Timothy", &["Second Timothy"]),
    ("Titus", &[]),
    ("Philemon", &[]),
    ("Hebrews", &[]),
    ("James", &[]),
    ("1 Peter", &["First Peter"]),
    ("2 Peter", &["Second Peter"]),
    ("1 John", &["First John", "1st John"]),
    ("2 John", &["Second John"]),
    ("3 John", &["Third John"]),
    ("Jude", &[]),
    ("Revelation", &["Revelations"]),
];

fn words(n: u32) -> String {
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    match n {
        0..20 => ONES[n as usize].into(),
        20..100 if n.is_multiple_of(10) => TENS[(n / 10) as usize].into(),
        20..100 => format!("{} {}", TENS[(n / 10) as usize], ONES[(n % 10) as usize]),
        _ if n.is_multiple_of(100) => format!("{} hundred", ONES[(n / 100) as usize]),
        _ => format!(
            "{} hundred and {}",
            ONES[(n / 100) as usize],
            words(n % 100)
        ),
    }
}

/// (category, speech, expected references on screen) for every book.
fn generated_cases() -> Vec<(String, String, Vec<String>)> {
    use kairo_scripture::verse_bounds::is_valid_scripture_reference as valid;
    let mut cases = Vec::new();
    for (book, aliases) in BOOKS {
        let one_chapter = !valid(book, 2., 1., None);
        let picks: Vec<(u32, u32)> = [(1, 1), (3, 16), (12, 2), (23, 4), (119, 105), (5, 28)]
            .into_iter()
            .filter(|&(c, v)| valid(book, c.into(), v.into(), None))
            .take(3)
            .collect();
        for name in std::iter::once(*book).chain(aliases.iter().copied()) {
            for &(c, v) in &picks {
                let (cw, vw) = (words(c), words(v));
                let want = vec![format!("{book} {c}:{v} (KJV)")];
                let mut add =
                    |tag: &str, speech: String| cases.push((tag.to_owned(), speech, want.clone()));
                add("digits colon", format!("{name} {c}:{v}"));
                add(
                    "chapter verse digits",
                    format!("{name} chapter {c} verse {v}"),
                );
                add(
                    "chapter verse words",
                    format!("{name} chapter {cw} verse {vw}"),
                );
                add("bare words", format!("{name} {cw} verse {vw}"));
                add(
                    "invitation",
                    format!("Turn with me to {name} chapter {c}, verse {v}"),
                );
                add(
                    "open bibles",
                    format!("Please open your Bibles to {name} {c} verse {v}"),
                );
                add("verse of book", format!("Verse {v} of {name} chapter {c}"));
                add("and verse", format!("{name} {c} and verse {v}"));
                add(
                    "book of",
                    format!("The book of {name}, chapter {cw}, verse {vw}"),
                );
                add(
                    "verse number",
                    format!("{name} chapter {c} verse number {v}"),
                );
                add(
                    "mid sentence",
                    format!("And as it says in {name} {c}:{v}, we are not alone"),
                );
                if one_chapter {
                    add("one chapter bare", format!("{name} verse {v}"));
                }
            }
        }
    }
    cases
}

#[derive(serde::Deserialize)]
struct Scenario {
    tag: String,
    say: Vec<String>,
    show: Vec<String>,
    /// A reading offer is expected for this passage.
    #[serde(default)]
    offer: Option<String>,
    /// A known gap: reported, never failed.
    #[serde(default)]
    known: Option<String>,
}

async fn run_scenario(say: &[String]) -> (Vec<String>, Option<String>) {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(true)).await.unwrap();
    let offers = h.orchestrator.subscribe_reading();
    let mut shown = Vec::new();
    for s in say {
        h.say(s).await;
        tokio::time::advance(Duration::from_secs(3)).await;
        settle().await;
        shown.extend(h.shown());
    }
    let offer = offers.borrow().clone().map(|o| o.reference);
    (shown, offer)
}

/// Per-category pass counts, with the first failures of each.
fn report(results: &[(String, bool, String)]) -> String {
    let mut tags: Vec<&str> = results.iter().map(|r| r.0.as_str()).collect();
    tags.sort();
    tags.dedup();
    let mut out = String::new();
    for tag in tags {
        let rows: Vec<_> = results.iter().filter(|r| r.0 == tag).collect();
        let pass = rows.iter().filter(|r| r.1).count();
        out += &format!("{tag:<28} {pass:>4}/{:<4}\n", rows.len());
        for r in rows.iter().filter(|r| !r.1).take(6) {
            out += &format!("    ✗ {}\n", r.2);
        }
    }
    out
}

/// Every book in every common phrasing puts exactly that verse on screen.
#[tokio::test(start_paused = true)]
async fn every_book_in_every_phrasing_goes_live() {
    let mut results = Vec::new();
    for (tag, speech, want) in generated_cases() {
        let (shown, _) = run_scenario(std::slice::from_ref(&speech)).await;
        let ok = shown == want;
        results.push((tag, ok, format!("{speech:?} → {shown:?}, want {want:?}")));
    }
    let failed = results.iter().filter(|r| !r.1).count();
    println!("{} cases\n{}", results.len(), report(&results));
    assert_eq!(failed, 0, "\n{}", report(&results));
}

/// Hand-written speech: negatives, holds, follow-ups, corrections, readings.
#[tokio::test(start_paused = true)]
async fn scenario_corpus() {
    let mut results = Vec::new();
    let mut known = Vec::new();
    for (n, line) in include_str!("fixtures/scenarios.jsonl").lines().enumerate() {
        if line.trim().is_empty() || line.starts_with("//") {
            continue;
        }
        let case: Scenario =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
        let want: Vec<String> = case
            .show
            .iter()
            .map(|r| {
                if r.contains('(') {
                    r.clone()
                } else {
                    format!("{r} (KJV)")
                }
            })
            .collect();
        let (shown, offer) = run_scenario(&case.say).await;
        let ok = shown == want && (case.offer.is_none() || offer == case.offer);
        let line = format!("{:?} → {shown:?} offer {offer:?}, want {want:?}", case.say);
        match case.known {
            Some(why) if !ok => known.push(format!("{line} ({why})")),
            Some(_) => results.push((case.tag, false, format!("{line} (now passes: drop known)"))),
            None => results.push((case.tag, ok, line)),
        }
    }
    println!(
        "{}\nknown gaps:\n  {}",
        report(&results),
        known.join("\n  ")
    );
    assert!(results.iter().all(|r| r.1), "\n{}", report(&results));
}

#[tokio::test(start_paused = true)]
async fn returning_to_an_earlier_passage_sends_a_fresh_suggestion() {
    let h = harness(true);
    h.orchestrator.start_from_ui(config(false)).await.unwrap();
    h.say_as("first", "John 3:16").await;
    h.say_as("second", "Romans 8:1").await;
    h.say_as("return", "John 3:16").await;
    assert_eq!(h.cards(), ["John 3:16", "Romans 8:1", "John 3:16"]);
    assert!(h.engine_log.take().is_empty());
}
