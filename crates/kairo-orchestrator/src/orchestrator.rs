//! The orchestrator. From `src/main/orchestrator.ts`.
//!
//! One actor: every public call takes the state lock for its whole run, so
//! calls are handled one at a time in arrival order, as on Electron's single
//! event loop. Auto-present countdowns are timer tasks that re-enter through
//! the same lock; a countdown cancelled or superseded before it fires does
//! nothing.

use crate::clients::{
    ColoredLine, EngineClient, MediaClient, ProgramClient, ScriptureClient, ScriptureSlideMeta,
    SessionGate, SettingsClient, ShowKind, SttClient, TranscriptEvent, UsageClient, chapter_verses,
};
use crate::detector::{
    Detector, DetectorEvent, PausedReading, ReadingIntent, ReadingPassage, ScriptureReference,
    can_auto_present, is_confirmed,
};
use crate::dispatch::dispatch_to_outputs;
use crate::live_plan::LivePlanService;
use crate::reading_activity::{self, Activity, Listening};
use crate::voice::{
    BoxFuture, LiveScriptureContext, VoiceCommand, VoiceDeps, VoiceNavigation, follow_up_context,
    is_on_screen, pick_command_context, reading_translation,
};
use kairo_core::scripture_traces::ScriptureTraces;
use kairo_domain::documents::DocumentSlide;
use kairo_domain::js::number_to_string;
use kairo_domain::lyrics::slides::LyricColumn;
use kairo_domain::media::theme_for_push;
use kairo_domain::output_health::dispatch_health;
use kairo_domain::overlay::{
    MediaFit, OverlayBackgroundType, OverlayContentKind, OverlayDispatchResult, OverlayOutput,
    OverlayTheme,
};
use kairo_domain::overlay_content::format_overlay_verse_text;
use kairo_domain::overlay_outputs::{drawn_outputs, monitor_output, output_theme_for};
use kairo_domain::program::ProgramSlideInfo;
use kairo_domain::scripture::live_progress::{
    PassageEnding, PassageFollowState, passage_ending, read_on_progress, tokenize,
    update_passage_follow_strict,
};
use kairo_domain::scripture::live_progress::{ReadingOffer, verse_list_reference};
use kairo_domain::scripture::plan::{PlanReference, match_plan_reference};
use kairo_domain::scripture::small::single_verse_suggestion;
use kairo_domain::scripture::trace::{
    CompleteInput, ConfirmationLevel, ScriptureResolver, ScriptureTraceStage as Stage,
    TraceFailureReason, TraceStartInput, TraceStatus, TranscriptSource,
};
use kairo_domain::scripture::{PendingAutoPresent, ScriptureSuggestion, ScriptureVerse};
use kairo_domain::settings::{ContextSpeech, ScriptureAutomation};
use kairo_domain::status::{
    HealthStatus, OrchestratorConfig, OrchestratorStatus, ServiceHealth, ServiceName, SessionStats,
    SttProvider,
};
use kairo_scripture::model_detector::DetectionType;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

/// Managed services credential marker (`MANAGED` in `cloud/managed.ts`).
pub const MANAGED: &str = "kairo-managed";
/// Haiku: about $0.80/MTok in, $4.00/MTok out; ~900 tokens in, ~150 out.
pub const COST_PER_CALL_USD: f64 = (900.0 * 0.8 + 150.0 * 4.0) / 1_000_000.0;
/// How long a detected passage stays the place spoken commands step from.
const FOLLOW_UP_WINDOW_MS: f64 = 120_000.0;
pub const NO_ACTIVE_SERVICE: &str = "Create a service in Operator before starting transcription.";

use kairo_domain::js::now_ms;

fn random_suffix() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..11].to_owned()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub session_id: String,
    pub started_at: f64,
    pub total_detections: f64,
    pub total_presentations: f64,
    pub detector_calls: f64,
    pub avg_detector_latency_ms: f64,
    pub start_history_length: f64,
}

/// Verse content formatted once per push and shared by every destination.
#[derive(Clone, Debug, PartialEq)]
struct PushContent {
    reference: String,
    text: String,
    colored: Option<Vec<ColoredLine>>,
    column: Option<LyricColumn>,
}

/// Builds a detector for a session's config.
pub type DetectorFactory = Arc<dyn Fn(&OrchestratorConfig) -> Arc<dyn Detector> + Send + Sync>;

/// Everything the orchestrator drives.
#[derive(Clone)]
pub struct Services {
    pub engine: Arc<dyn EngineClient>,
    pub program: Arc<dyn ProgramClient>,
    pub media: Arc<dyn MediaClient>,
    pub scripture: Arc<dyn ScriptureClient>,
    pub stt: Arc<dyn SttClient>,
    pub transcripts: Arc<dyn Fn() -> broadcast::Receiver<TranscriptEvent> + Send + Sync>,
    pub gate: Arc<dyn SessionGate>,
    pub settings: Arc<dyn SettingsClient>,
    pub usage: Arc<dyn UsageClient>,
    pub live_plan: LivePlanService,
    pub detector: DetectorFactory,
    /// The app core whose resilience actor owns health and detector
    /// fallback (`resilienceManager`).
    pub resilience: Option<kairo_core::AppCore>,
    /// Detection-to-screen latency, read by Settings → Scripture timing.
    pub traces: Arc<ScriptureTraces>,
}

struct State {
    cfg: Option<OrchestratorConfig>,
    running: bool,
    health: Vec<ServiceHealth>,
    auto_timers: HashMap<String, JoinHandle<()>>,
    /// Insertion order is kept for recovery snapshots.
    pending: Vec<ScriptureSuggestion>,
    /// The verse behind each card, so dismissing it releases the dedup.
    suggestion_refs: HashMap<String, CardSource>,
    /// Requests taken back while their lookup was still out, newest last.
    withdrawn: VecDeque<u64>,
    /// No screen took the last verse: asking for it again is a retry.
    unshown: bool,
    session: Option<Session>,
    detector: Option<Arc<dyn Detector>>,
    pumps: Vec<JoinHandle<()>>,
    /// Bumped by every `start` and `stop`, so a start that awaited STT
    /// without the lock can tell it was superseded.
    start_generation: u64,
    /// A `start` is awaiting STT.
    starting: bool,
    /// The passage on screen, followed as it is read aloud.
    follow: Option<Following>,
    /// The followed passage whose auto-clear is counting down.
    auto_clear: Option<(String, JoinHandle<()>)>,
    /// Chapters of recent readings, newest first, fetched when each began,
    /// so going back to a reading after an aside needs no lookup.
    chapters: Vec<ChapterText>,
    warming: Option<ChapterWarmup>,
}

struct CardSource {
    intent: ReadingIntent,
    partial: bool,
    book: String,
    chapter: f64,
    verse: f64,
    request: u64,
}

/// Withdrawn requests remembered; lookups take seconds at most.
const WITHDRAWN_KEPT: usize = 64;

/// What must still hold for automation to change the screen, checked again
/// at the last moment: lookups, countdowns and other pushes take time.
#[derive(Clone, Debug)]
enum Gate {
    /// A verse heard, during that turn of the detector.
    Heard { request: u64, turn: u64 },
    /// A spoken step or translation, from that program revision.
    Command { revision: i64, generation: u64 },
    /// Follow-along, before any later operator action.
    Follow { takeovers: u64 },
}

/// Chapters kept, one per recent reading.
const CHAPTERS_KEPT: usize = 4;

struct ChapterWarmup {
    book: String,
    chapter: f64,
    translation: String,
    ready: watch::Receiver<bool>,
}

impl ChapterWarmup {
    fn matches(&self, book: &str, chapter: f64, translation: &str) -> bool {
        self.book.eq_ignore_ascii_case(book)
            && self.chapter == chapter
            && self.translation == translation
            && self.ready.has_changed().is_ok()
    }
}

#[derive(Clone, Debug)]
pub struct PendingLookup {
    pub label: String,
    seq: u64,
    request: u64,
}

struct ChapterText {
    book: String,
    chapter: f64,
    translation: String,
    verses: Vec<ScriptureVerse>,
}

impl ChapterText {
    fn is(&self, book: &str, chapter: f64, translation: &str) -> bool {
        self.book.eq_ignore_ascii_case(book)
            && self.chapter == chapter
            && self.translation == translation
    }

    /// Verses `start..=end`, when the chapter has every one of them.
    fn range(&self, start: f64, end: f64) -> Option<Vec<ScriptureVerse>> {
        let verses: Vec<ScriptureVerse> = self
            .verses
            .iter()
            .filter(|v| v.verse >= start && v.verse <= end)
            .cloned()
            .collect();
        (verses.len() as f64 == end - start + 1.0).then_some(verses)
    }
}

/// What was just heard reads on in `next` rather than `current`: at least
/// four of its content words in order, two thirds of them, and twice what
/// `current` has. Recognition can garble the end of a verse, and the reading
/// must not stay behind for it. Returns how far into `next` it got.
fn reads_next(current: &str, next: &str, phrase: &str) -> Option<(usize, usize)> {
    let heard = tokenize(phrase);
    let matched = |verse: &str| {
        let verse = tokenize(verse);
        let (mut reached, mut hits) = (0, 0);
        for word in &heard {
            if let Some(at) = verse[reached..].iter().position(|w| w == word) {
                reached += at + 1;
                hits += 1;
            }
        }
        (reached, hits)
    };
    let (reached, hits) = matched(next);
    (hits >= 4 && hits * 3 >= heard.len() * 2 && hits >= matched(current).1 * 2)
        .then_some((reached, hits))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadingMode {
    Bounded,
    Evidence,
    Ask,
    Approved,
    Stay,
}

/// A passage being read aloud and its cards, one per verse.
struct Following {
    listening: Listening,
    mode: ReadingMode,
    preview: Option<ScriptureSuggestion>,
    state: PassageFollowState,
    cards: Vec<ScriptureSuggestion>,
    /// Words of the utterance being spoken that earlier verses used up.
    used: usize,
    /// The finished phrase before this one, heard on the same verse.
    phrase: String,
    /// When the passage went up: verses announced just after it ("and then
    /// 9 and 10") join it.
    since: std::time::Instant,
}

/// How long after a passage goes up a later verse of it joins it rather
/// than going up on its own.
const JOIN_WINDOW: Duration = Duration::from_secs(30);

impl Following {
    fn current(&self) -> Option<&ScriptureVerse> {
        self.cards
            .iter()
            .find(|c| c.passage_index.unwrap_or(0.0) == self.state.current_index)
            .and_then(|c| c.verses.first())
    }
}

impl State {
    fn chapter(&self, book: &str, chapter: f64, translation: &str) -> Option<&ChapterText> {
        self.chapters
            .iter()
            .find(|c| c.is(book, chapter, translation))
    }

    fn pending(&self, id: &str) -> Option<&ScriptureSuggestion> {
        self.pending.iter().find(|s| s.id == id)
    }

    /// The passage an added verse would wait behind, with its cards: the one
    /// about to go up, or else the one being read.
    fn passage_ahead(&self) -> Option<(String, Vec<ScriptureSuggestion>)> {
        let due = self.auto_timers.keys().find_map(|id| self.pending(id));
        if let Some(passage) = due.and_then(|card| card.passage_id.clone()) {
            let cards = self
                .pending
                .iter()
                .filter(|c| c.passage_id.as_ref() == Some(&passage))
                .cloned()
                .collect();
            return Some((passage, cards));
        }
        self.follow
            .as_ref()
            .filter(|f| f.since.elapsed() < JOIN_WINDOW)
            .map(|f| (f.state.passage_id.clone(), f.cards.clone()))
    }

    fn take_pending(&mut self, id: &str) -> Option<ScriptureSuggestion> {
        let at = self.pending.iter().position(|s| s.id == id)?;
        Some(self.pending.remove(at))
    }

    fn put_pending(&mut self, suggestion: ScriptureSuggestion) {
        match self.pending.iter_mut().find(|s| s.id == suggestion.id) {
            Some(slot) => *slot = suggestion,
            None => self.pending.push(suggestion),
        }
    }

    fn update_health(
        &mut self,
        service: ServiceName,
        status: HealthStatus,
        last_error: Option<String>,
    ) {
        let entry = ServiceHealth {
            service,
            status,
            last_error: last_error.filter(|e| !e.is_empty()),
            last_updated: now_ms(),
        };
        match self.health.iter_mut().find(|h| h.service == service) {
            Some(slot) => *slot = entry,
            None => self.health.push(entry),
        }
    }
}

/// Synchronously readable state for voice navigation.
#[derive(Default)]
struct Quick {
    running: bool,
    auto_mode: bool,
    follow_up: Option<(LiveScriptureContext, f64)>,
    follow_up_revision: i64,
}

struct Inner {
    services: Services,
    state: tokio::sync::Mutex<State>,
    /// Serializes pushes to the engine so screens see them in order. Held
    /// across engine awaits instead of `state`, which must never be.
    present: tokio::sync::Mutex<()>,
    /// What kind of text each output was last sent, for [`Orchestrator::retheme`].
    shown_kinds: Mutex<HashMap<String, OverlayContentKind>>,
    quick: Mutex<Quick>,
    status: broadcast::Sender<OrchestratorStatus>,
    pending_auto: broadcast::Sender<PendingAutoPresent>,
    reading: watch::Sender<Option<ReadingOffer>>,
    lookup: watch::Sender<Option<PendingLookup>>,
    follow_progress: broadcast::Sender<Option<PassageFollowState>>,
    voice: std::sync::OnceLock<VoiceNavigation>,
    /// Bounds concurrent detection lookups so a slow one never stalls the
    /// detector pump, without letting a burst flood the Bible service.
    lookups: Arc<tokio::sync::Semaphore>,
    /// Sequence of the newest detection that could auto-present. A lookup
    /// that finishes behind it may still show a card but never a countdown.
    latest_auto: std::sync::atomic::AtomicU64,
    next_detection: std::sync::atomic::AtomicU64,
    /// When follow-along last moved the screen, so a spoken "next verse" that
    /// arrives right after does not step twice.
    scripture_live_at: Mutex<Option<tokio::time::Instant>>,
    /// Operator actions on the program so far. Anything automatic that
    /// began before the newest one gives way to it.
    takeovers: std::sync::atomic::AtomicU64,
}

/// A spoken "next verse" this soon after a verse went live asks for the verse
/// already showing.
const NEXT_ALREADY_SHOWN: Duration = Duration::from_secs(4);

/// Detection lookups in flight at once.
const DETECTION_LOOKUPS: usize = 2;

#[derive(Clone)]
pub struct Orchestrator {
    inner: Arc<Inner>,
}

fn initial_health() -> Vec<ServiceHealth> {
    [
        ServiceName::Audio,
        ServiceName::Stt,
        ServiceName::Detector,
        ServiceName::Output,
    ]
    .into_iter()
    .map(|service| ServiceHealth {
        service,
        status: HealthStatus::Ok,
        last_error: None,
        last_updated: now_ms(),
    })
    .collect()
}

struct VoiceHost(Weak<Inner>);

impl VoiceDeps for VoiceHost {
    fn enabled(&self) -> bool {
        self.0
            .upgrade()
            .is_some_and(|i| i.quick.lock().unwrap_or_else(|e| e.into_inner()).running)
    }

    fn auto_mode(&self) -> bool {
        self.0
            .upgrade()
            .is_some_and(|i| i.quick.lock().unwrap_or_else(|e| e.into_inner()).auto_mode)
    }

    fn current(&self) -> Option<LiveScriptureContext> {
        let inner = self.0.upgrade()?;
        Orchestrator { inner }.command_context()
    }

    fn chapter(
        &self,
        book: String,
        chapter: f64,
        translation: String,
    ) -> BoxFuture<'_, Result<Vec<ScriptureVerse>, String>> {
        Box::pin(async move {
            let inner = self.0.upgrade().ok_or("stopped")?;
            chapter_verses(
                inner.services.scripture.as_ref(),
                &book,
                chapter,
                translation,
            )
            .await
        })
    }

    fn paused_reading(&self) -> BoxFuture<'_, Option<PausedReading>> {
        Box::pin(async move {
            let inner = self.0.upgrade()?;
            let detector = inner.state.lock().await.detector.clone()?;
            detector.paused_reading()
        })
    }

    fn present(&self, suggestion: ScriptureSuggestion, revision: i64) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(inner) = self.0.upgrade() {
                let orchestrator = Orchestrator { inner };
                let gate = Gate::Command {
                    revision,
                    generation: orchestrator.voice().generation(),
                };
                orchestrator
                    .present_scripture(suggestion, None, Some(gate))
                    .await;
            }
        })
    }

    fn suggest(&self, suggestion: ScriptureSuggestion) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let orchestrator = Orchestrator { inner };
        orchestrator.note_follow_up(&suggestion);
        orchestrator
            .inner
            .services
            .scripture
            .receive_suggestion(suggestion.clone());
        // Pending is recorded once the state lock is free.
        tokio::spawn(async move {
            orchestrator
                .inner
                .state
                .lock()
                .await
                .put_pending(suggestion);
        });
    }

    fn retranslate_row(&self, passage_id: &str, translation: &str) -> bool {
        let Some(inner) = self.0.upgrade() else {
            return false;
        };
        {
            let mut quick = inner.quick.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((context, _)) = quick.follow_up.as_mut()
                && context.passage_id.as_deref() == Some(passage_id)
            {
                // The next spoken step continues in the new translation.
                context.translation = translation.to_owned();
            }
        }
        inner
            .services
            .scripture
            .request_row_translation(passage_id, translation);
        true
    }

    fn error(&self, error: String) {
        tracing::warn!(error, "voice navigation");
    }
}

/// `readingPassageOf`: the whole passage a presented verse belongs to.
pub fn reading_passage_of(suggestion: &ScriptureSuggestion) -> Option<ReadingPassage> {
    let first = suggestion.verses.first()?;
    if let Some(range) = suggestion
        .passage_reference
        .as_deref()
        .and_then(parse_passage_range)
        && range.0 == first.chapter
    {
        return Some(ReadingPassage {
            book: first.book.clone(),
            chapter: first.chapter,
            start: range.1,
            end: range.2,
            text: String::new(),
        });
    }
    let last = suggestion.verses.last()?;
    Some(ReadingPassage {
        book: first.book.clone(),
        chapter: first.chapter,
        start: first.verse,
        end: if last.chapter == first.chapter {
            last.verse
        } else {
            first.verse
        },
        text: String::new(),
    })
}

/// `/^(.+?)\s+(\d+):(\d+)(?:[-–—](\d+))?$/` → (chapter, start, end).
fn parse_passage_range(reference: &str) -> Option<(f64, f64, f64)> {
    let (_, tail) = reference.rsplit_once(char::is_whitespace)?;
    let (chapter, verses) = tail.split_once(':')?;
    let (start, end) = match verses.split_once(['-', '–', '—']) {
        Some((s, e)) => (s, Some(e)),
        None => (verses, None),
    };
    let num = |s: &str| {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<f64>().ok())
            .flatten()
    };
    let start = num(start)?;
    Some((
        num(chapter)?,
        start,
        match end {
            Some(e) => num(e)?,
            None => start,
        },
    ))
}

impl Orchestrator {
    /// Spawns voice navigation on the current runtime.
    pub fn new(services: Services) -> Self {
        let (status, _) = broadcast::channel(64);
        let (pending_auto, _) = broadcast::channel(64);
        let (follow_progress, _) = broadcast::channel(64);
        let inner = Arc::new(Inner {
            services,
            state: tokio::sync::Mutex::new(State {
                cfg: None,
                running: false,
                health: initial_health(),
                auto_timers: HashMap::new(),
                pending: Vec::new(),
                suggestion_refs: HashMap::new(),
                withdrawn: VecDeque::new(),
                unshown: false,
                session: None,
                detector: None,
                pumps: Vec::new(),
                start_generation: 0,
                starting: false,
                follow: None,
                auto_clear: None,
                chapters: Vec::new(),
                warming: None,
            }),
            present: tokio::sync::Mutex::new(()),
            shown_kinds: Mutex::default(),
            quick: Mutex::new(Quick::default()),
            status,
            pending_auto,
            reading: watch::channel(None).0,
            lookup: watch::channel(None).0,
            follow_progress,
            voice: std::sync::OnceLock::new(),
            lookups: Arc::new(tokio::sync::Semaphore::new(DETECTION_LOOKUPS)),
            latest_auto: Default::default(),
            next_detection: Default::default(),
            scripture_live_at: Mutex::new(None),
            takeovers: Default::default(),
        });
        let voice = VoiceNavigation::new(Arc::new(VoiceHost(Arc::downgrade(&inner))));
        let _ = inner.voice.set(voice);
        Self { inner }
    }

    fn voice(&self) -> &VoiceNavigation {
        self.inner
            .voice
            .get()
            .expect("voice navigation set at construction")
    }

    fn quick(&self) -> std::sync::MutexGuard<'_, Quick> {
        self.inner.quick.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn subscribe_status(&self) -> broadcast::Receiver<OrchestratorStatus> {
        self.inner.status.subscribe()
    }

    pub fn subscribe_pending_auto(&self) -> broadcast::Receiver<PendingAutoPresent> {
        self.inner.pending_auto.subscribe()
    }

    /// Where the reading of the passage on screen has got; `None` when
    /// nothing is followed.
    pub fn subscribe_follow_progress(&self) -> broadcast::Receiver<Option<PassageFollowState>> {
        self.inner.follow_progress.subscribe()
    }

    pub fn subscribe_reading(&self) -> watch::Receiver<Option<ReadingOffer>> {
        self.inner.reading.subscribe()
    }

    /// Consent belongs to the displayed reading, never to the next service.
    pub async fn choose_reading(&self, passage: &str, follow: bool) {
        let mut state = self.inner.state.lock().await;
        if !state.cfg.as_ref().is_some_and(|cfg| cfg.follow_along) {
            return;
        }
        let Some(f) = &mut state.follow else { return };
        if f.state.passage_id != passage
            || !matches!(f.mode, ReadingMode::Ask | ReadingMode::Approved)
        {
            return;
        }
        f.mode = if follow {
            ReadingMode::Approved
        } else {
            ReadingMode::Stay
        };
        Self::prepare_reading(&self.inner, &mut state);
    }

    pub fn subscribe_lookup(&self) -> watch::Receiver<Option<PendingLookup>> {
        self.inner.lookup.subscribe()
    }

    fn status_of(state: &State) -> OrchestratorStatus {
        OrchestratorStatus {
            running: state.running,
            auto_mode: state.cfg.as_ref().is_some_and(|c| c.auto_mode),
            health: state.health.clone(),
            total_presentations: state
                .session
                .as_ref()
                .map_or(0.0, |s| s.total_presentations),
        }
    }

    fn emit_status(&self, state: &State) {
        let _ = self.inner.status.send(Self::status_of(state));
    }

    pub async fn status(&self) -> OrchestratorStatus {
        Self::status_of(&*self.inner.state.lock().await)
    }

    pub async fn stats(&self) -> Option<SessionStats> {
        let state = self.inner.state.lock().await;
        self.stats_of(&state)
    }

    fn stats_of(&self, state: &State) -> Option<SessionStats> {
        let session = state.session.as_ref()?;
        let history = self.inner.services.stt.history();
        let total_words: usize = history
            .iter()
            .skip(session.start_history_length as usize)
            .map(|r| {
                if r.words.is_empty() {
                    r.text
                        .split(kairo_domain::js::is_whitespace)
                        .filter(|w| !w.is_empty())
                        .count()
                } else {
                    r.words.len()
                }
            })
            .sum();
        Some(SessionStats {
            session_id: session.session_id.clone(),
            started_at: session.started_at,
            duration_ms: now_ms() - session.started_at,
            total_words: total_words as f64,
            total_detections: session.total_detections,
            total_presentations: session.total_presentations,
            detector_calls: session.detector_calls,
            avg_detector_latency_ms: session.avg_detector_latency_ms,
            estimated_cost_usd: session.detector_calls * COST_PER_CALL_USD,
        })
    }

    /// `orchestrator:start` from the UI: needs the transcription licence and an
    /// active service. The caller's credentials are ignored; managed services
    /// and Deepgram are always used.
    pub async fn start_from_ui(&self, config: OrchestratorConfig) -> Result<(), String> {
        self.inner.services.gate.assert_transcription().await?;
        if !self.inner.services.gate.has_active_service() {
            return Err(NO_ACTIVE_SERVICE.into());
        }
        let hydrated = OrchestratorConfig {
            stt_api_key: MANAGED.into(),
            llm_api_key: MANAGED.into(),
            stt_provider: SttProvider::Deepgram,
            ..config
        };
        self.start(hydrated).await;
        Ok(())
    }

    pub async fn start(&self, config: OrchestratorConfig) {
        let mut state = self.inner.state.lock().await;
        if state.running {
            self.stop_locked(&mut state);
        }
        tracing::info!(provider = ?config.stt_provider, language = config.stt_language, "orchestrator starting");
        state.cfg = Some(config.clone());
        self.quick().auto_mode = config.auto_mode;
        self.create_detector(&mut state, &config);
        if !config.llm_api_key.is_empty() {
            state.update_health(ServiceName::Detector, HealthStatus::Ok, None);
        }
        self.configure_stt(&config);
        state.start_generation += 1;
        state.starting = true;
        let generation = state.start_generation;
        // Connecting STT can take seconds on bad Wi-Fi: stop, status and
        // approvals must not wait for it.
        drop(state);
        let started = self.inner.services.stt.start().await;
        let mut state = self.inner.state.lock().await;
        if state.start_generation != generation {
            // A newer start owns STT now; a stop wants it stopped.
            if !state.starting && started.is_ok() {
                self.inner.services.stt.stop();
            }
            return;
        }
        state.starting = false;
        Self::apply_stt_start(&mut state, started);
        self.attach_audio(&mut state);
        state.session = Some(Session {
            session_id: format!("session-{}", now_ms()),
            started_at: now_ms(),
            total_detections: 0.0,
            total_presentations: 0.0,
            detector_calls: 0.0,
            avg_detector_latency_ms: 0.0,
            start_history_length: self.inner.services.stt.history().len() as f64,
        });
        state.running = true;
        self.quick().running = true;
        self.emit_status(&state);
        tracing::info!(session = ?state.session.as_ref().map(|s| &s.session_id), "orchestrator started");
    }

    fn apply_stt_start(state: &mut State, started: Result<(), String>) {
        match started {
            Ok(()) => state.update_health(ServiceName::Stt, HealthStatus::Ok, None),
            Err(error) => {
                tracing::error!(error, "stt start failed");
                state.update_health(ServiceName::Stt, HealthStatus::Error, Some(error));
            }
        }
    }

    fn attach_audio(&self, state: &mut State) {
        match self.inner.services.stt.attach_audio() {
            Ok(()) => state.update_health(ServiceName::Audio, HealthStatus::Ok, None),
            Err(error) => {
                tracing::error!(error, "audio stream setup failed");
                state.update_health(ServiceName::Audio, HealthStatus::Error, Some(error));
            }
        }
    }

    /// Book names boosted, the live playlist's own books first.
    fn configure_stt(&self, config: &OrchestratorConfig) {
        let books: Vec<String> = self
            .inner
            .services
            .live_plan
            .with_index(|index| {
                index.map(|i| i.ordered.iter().map(|e| e.verse.book.clone()).collect())
            })
            .unwrap_or_default();
        let refs: Vec<&str> = books.iter().map(String::as_str).collect();
        self.inner.services.stt.configure(
            config.stt_provider,
            &config.stt_language,
            kairo_stt::keyterms::scripture_keyterms(&config.stt_language, &refs),
        );
    }

    pub async fn stop(&self) {
        let mut state = self.inner.state.lock().await;
        if state.starting {
            // The pending start sees the new generation and stops STT itself.
            state.starting = false;
            state.start_generation += 1;
            for pump in state.pumps.drain(..) {
                pump.abort();
            }
            if let Some(detector) = state.detector.take() {
                detector.destroy();
            }
            return;
        }
        self.stop_locked(&mut state);
    }

    fn stop_locked(&self, state: &mut State) {
        if !state.running {
            return;
        }
        tracing::info!("orchestrator stopping");
        self.inner.lookup.send_replace(None);
        state.warming = None;
        state.running = false;
        state.start_generation += 1;
        {
            let mut quick = self.quick();
            quick.running = false;
            quick.follow_up = None;
        }
        self.voice().reset();
        for (_, timer) in state.auto_timers.drain() {
            timer.abort();
        }
        state.pending.clear();
        state.suggestion_refs.clear();
        state.unshown = false;
        self.end_follow(state);
        self.inner.services.stt.detach_audio();
        self.inner.services.stt.stop();
        for pump in state.pumps.drain(..) {
            pump.abort();
        }
        if let Some(detector) = state.detector.take() {
            detector.destroy();
        }
        self.emit_status(state);
        if let Some(stats) = self.stats_of(state) {
            tracing::info!(
                duration_sec = (stats.duration_ms / 1000.0).round(),
                words = stats.total_words,
                detections = stats.total_detections,
                presentations = stats.total_presentations,
                cost_usd = format!("{:.4}", stats.estimated_cost_usd),
                "session complete"
            );
        }
        state.session = None;
    }

    /// Builds the detector and subscribes it to live transcription; built even
    /// without a model key so local detection still drives the Operator.
    fn create_detector(&self, state: &mut State, config: &OrchestratorConfig) {
        for pump in state.pumps.drain(..) {
            pump.abort();
        }
        if let Some(old) = state.detector.take() {
            old.destroy();
        }
        state.suggestion_refs.clear();
        state.withdrawn.clear();
        let detector = (self.inner.services.detector)(config);
        detector.set_context(config.context_speech, config.context_requests);
        state.detector = Some(detector.clone());

        let weak = Arc::downgrade(&self.inner);
        let mut events = detector.subscribe();
        state.pumps.push(tokio::spawn(async move {
            loop {
                let event = match events.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                let Some(inner) = weak.upgrade() else { return };
                Orchestrator { inner }.on_detector_event(event).await;
            }
        }));

        // Offline or the model refused twice: detect locally until a probe.
        if let Some(core) = self.inner.services.resilience.clone() {
            let detector = detector.clone();
            let mut status = core.watch::<kairo_domain::status::ResilienceStatus>();
            state.pumps.push(tokio::spawn(async move {
                while let Some(status) = status.next().await {
                    // A weak link also pauses AI calls: they would time out
                    // and compete with the audio for the same upload.
                    detector.set_fallback_mode(
                        !status.internet_connected
                            || status.claude_fallback_active
                            || kairo_domain::status::stt_connection_weak(&status.health),
                    );
                }
            }));
        }

        // Finals drive analysis directly; commands are claimed first.
        let weak = Arc::downgrade(&self.inner);
        let mut transcripts = (self.inner.services.transcripts)();
        state.pumps.push(tokio::spawn(async move {
            loop {
                let event = match transcripts.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                let Some(inner) = weak.upgrade() else { return };
                let orchestrator = Orchestrator { inner };
                let detector = orchestrator.inner.state.lock().await.detector.clone();
                let Some(detector) = detector else { continue };
                match event {
                    TranscriptEvent::Final(result) => {
                        // Each final has one owner: a command is not also
                        // a reading, and "don't go to…" is not a command.
                        if !detector.instruction_open()
                            && orchestrator.takes_command(&result.text).await
                            && orchestrator
                                .voice()
                                .claim(&result, orchestrator.just_stepped())
                        {
                            orchestrator.end_utterance().await;
                            continue;
                        }
                        detector.on_final(&result);
                        if detector.handled_instruction() {
                            orchestrator.end_utterance().await;
                        } else {
                            orchestrator.advance_follow(&result.text, true).await;
                        }
                    }
                    TranscriptEvent::Interim(result) => {
                        detector.on_interim(&result);
                        if !detector.handled_instruction()
                            && crate::voice::parse_voice_commands(&result.text).is_empty()
                        {
                            orchestrator.advance_follow(&result.text, false).await;
                        }
                    }
                }
            }
        }));
    }

    async fn on_detector_event(&self, event: DetectorEvent) {
        match event {
            DetectorEvent::Detection(refs) => self.spawn_detection(refs),
            DetectorEvent::ChapterNamed(book, chapter) => {
                let mut state = self.inner.state.lock().await;
                if state.running
                    && let Some(cfg) = &state.cfg
                {
                    let translation =
                        reading_translation(self.command_context().as_ref(), book, chapter)
                            .unwrap_or_else(|| cfg.scripture_translation.clone());
                    self.prefetch_chapter(&mut state, book.to_owned(), chapter, translation);
                }
            }
            DetectorEvent::QuoteRetracted(evidence) => {
                let mut state = self.inner.state.lock().await;
                let retracted: Vec<_> = state
                    .pending
                    .iter()
                    .filter(|s| {
                        s.suggestion_only == Some(true)
                            && s.quote_evidence.as_deref() == Some(evidence.as_str())
                    })
                    .cloned()
                    .collect();
                for suggestion in retracted {
                    self.dismiss_locked(&mut state, &suggestion.id);
                    let mut withdrawn = suggestion;
                    withdrawn.retracted = Some(true);
                    self.inner.services.scripture.receive_suggestion(withdrawn);
                }
            }
            DetectorEvent::Withdrawn(requests) => {
                let mut state = self.inner.state.lock().await;
                self.withdraw(&mut state, &requests);
            }
            DetectorEvent::StandDown => {
                self.voice().cancel();
                let mut state = self.inner.state.lock().await;
                Self::cancel_autos(&mut state);
            }
            DetectorEvent::PlanProgress { reference, item_id } => {
                self.inner
                    .services
                    .live_plan
                    .observe(&reference, Some(&item_id));
            }
            DetectorEvent::Stats {
                total_calls,
                average_latency_ms,
            } => {
                if let Some(session) = self.inner.state.lock().await.session.as_mut() {
                    session.detector_calls = total_calls as f64;
                    session.avg_detector_latency_ms = average_latency_ms;
                }
            }
            DetectorEvent::Error(message) => {
                tracing::error!(message, "detector error");
                let mut state = self.inner.state.lock().await;
                state.update_health(
                    ServiceName::Detector,
                    HealthStatus::Error,
                    Some(message.clone()),
                );
                self.emit_status(&state);
                drop(state);
                self.detector_failed(&message);
            }
            DetectorEvent::RequestSuccess => {
                if let Some(core) = &self.inner.services.resilience
                    && let Err(error) = core
                        .call(kairo_core::resilience::DetectorStateChange::Succeeded)
                        .await
                {
                    tracing::warn!(%error, "could not report detector success");
                }
            }
        }
    }

    /// Takes back the cards of requests the preacher corrected. What already
    /// went up stays: its card is no longer pending.
    fn withdraw(&self, state: &mut State, requests: &[u64]) {
        self.inner.lookup.send_if_modified(|slot| {
            if slot.as_ref().is_some_and(|p| requests.contains(&p.request)) {
                *slot = None;
                true
            } else {
                false
            }
        });
        state.withdrawn.extend(requests);
        let excess = state.withdrawn.len().saturating_sub(WITHDRAWN_KEPT);
        state.withdrawn.drain(..excess);
        let cards: Vec<_> = state
            .pending
            .iter()
            .filter(|s| {
                state
                    .suggestion_refs
                    .get(&s.id)
                    .is_some_and(|source| requests.contains(&source.request))
            })
            .cloned()
            .collect();
        for card in cards {
            // The detector has settled its dedup already: nothing to release.
            state.suggestion_refs.remove(&card.id);
            self.dismiss_locked(state, &card.id);
            let mut withdrawn = card;
            withdrawn.retracted = Some(true);
            self.inner.services.scripture.receive_suggestion(withdrawn);
        }
    }

    /// The operator is changing the program: countdowns, lookups, spoken
    /// steps and model answers still on their way no longer may.
    async fn operator_took_over(&self) {
        self.inner
            .takeovers
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.voice().cancel();
        let mut state = self.inner.state.lock().await;
        Self::cancel_autos(&mut state);
        if let Some(detector) = &state.detector {
            detector.operator_took_over();
        }
    }

    fn takeovers(&self) -> u64 {
        self.inner
            .takeovers
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    fn may_present(&self, state: &State, gate: &Gate, suggestion: &ScriptureSuggestion) -> bool {
        let Some(cfg) = state.cfg.as_ref().filter(|_| state.running) else {
            return false;
        };
        match gate {
            Gate::Heard { request, turn } => {
                cfg.auto_mode
                    && state.detector.as_ref().is_some_and(|d| d.turn() == *turn)
                    && (*request == 0 || !state.withdrawn.contains(request))
            }
            Gate::Command {
                revision,
                generation,
            } => {
                cfg.auto_mode
                    && self.voice().generation() == *generation
                    && self.command_context().map(|c| c.revision) == Some(*revision)
            }
            Gate::Follow { takeovers } => {
                cfg.follow_along
                    && self.takeovers() == *takeovers
                    && state.follow.as_ref().is_some_and(|f| {
                        !matches!(f.mode, ReadingMode::Ask | ReadingMode::Stay)
                            && Some(f.state.passage_id.as_str()) == suggestion.passage_id.as_deref()
                            && Some(f.state.current_index) == suggestion.passage_index
                    })
            }
        }
    }

    /// Two failures in a row switch detection to the local fallback; a probe
    /// 30 s later lets the model try again. The fallback itself follows the
    /// published `ResilienceStatus` (see `create_detector`).
    fn detector_failed(&self, message: &str) {
        let Some(core) = self.inner.services.resilience.clone() else {
            return;
        };
        let message = message.to_owned();
        tokio::spawn(async move {
            use kairo_core::resilience::{DetectorFailed, probe_after_delay};
            match core.call(DetectorFailed(message)).await {
                Ok(Some(ticket)) => {
                    if let Err(error) = probe_after_delay(&core, ticket).await {
                        tracing::warn!(%error, "detector probe failed");
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "could not report detector failure"),
            }
        });
    }

    /// The connectivity poll and the periodic recovery save
    /// (`kairo_core::resilience::monitor`), until the returned task is aborted.
    pub fn spawn_monitoring(&self) -> Option<JoinHandle<()>> {
        let core = self.inner.services.resilience.clone()?;
        let weak = Arc::downgrade(&self.inner);
        Some(tokio::spawn(async move {
            let snapshot = move || {
                let weak = weak.clone();
                async move {
                    let inner = weak.upgrade().ok_or("orchestrator dropped")?;
                    Ok(Orchestrator { inner }.recovery_snapshot().await)
                }
            };
            if let Err(error) = kairo_core::resilience::monitor(&core, snapshot).await {
                tracing::warn!(%error, "resilience monitoring stopped");
            }
        }))
    }

    fn note_follow_up(&self, suggestion: &ScriptureSuggestion) {
        let mut quick = self.quick();
        quick.follow_up_revision -= 1;
        if let Some(context) = follow_up_context(suggestion, quick.follow_up_revision) {
            quick.follow_up = Some((context, now_ms()));
        }
    }

    /// The same two-minute window as a spoken translation follow-up.
    fn recent_follow_up(&self) -> Option<(LiveScriptureContext, f64)> {
        self.quick()
            .follow_up
            .clone()
            .filter(|(_, at)| now_ms() - at <= FOLLOW_UP_WINDOW_MS)
    }

    fn command_context(&self) -> Option<LiveScriptureContext> {
        pick_command_context(
            self.inner.services.program.scripture(),
            self.recent_follow_up(),
        )
    }

    /// Presents a waiting card. False when no card has this id, so the
    /// operator is never told a verse is live that was not sent.
    pub async fn approve_suggestion(&self, id: &str) -> bool {
        self.operator_took_over().await;
        let mut state = self.inner.state.lock().await;
        if let Some(suggestion) = state.pending(id).cloned() {
            Self::cancel_auto(&mut state, id);
            state.take_pending(id);
            drop(state);
            self.inner.services.usage.track("scripture_manual");
            self.present_scripture(suggestion, None, None).await;
            return true;
        }
        drop(state);
        // A manual search card from the scripture service.
        let Some(manual) = self.inner.services.scripture.pending_suggestion(id) else {
            return false;
        };
        self.inner.services.usage.track("scripture_manual");
        self.present_scripture(manual, None, None).await;
        true
    }

    /// A verse the operator added to a row (its ‹ and › buttons). It joins
    /// the passage being followed, so reading on into it moves the screen
    /// there instead of clearing at the passage's old end.
    pub async fn register_suggestion(&self, suggestion: ScriptureSuggestion) {
        self.inner
            .services
            .scripture
            .receive_suggestion(suggestion.clone());
        if suggestion.retracted == Some(true) {
            return;
        }
        let mut state = self.inner.state.lock().await;
        if let Some(following) = state.follow.as_mut()
            && suggestion.passage_id.as_deref() == Some(following.state.passage_id.as_str())
        {
            if !following
                .cards
                .iter()
                .any(|c| c.passage_index == suggestion.passage_index)
            {
                following.cards.push(suggestion.clone());
            }
            // The passage goes on: its old last verse no longer ends it.
            Self::cancel_auto_clear(&mut state);
        }
        state.put_pending(suggestion);
    }

    pub async fn dismiss_suggestion(&self, id: &str) {
        let mut state = self.inner.state.lock().await;
        self.dismiss_locked(&mut state, id);
    }

    fn dismiss_locked(&self, state: &mut State, id: &str) {
        Self::cancel_auto(state, id);
        state.take_pending(id);
        if let Some(following) = state.follow.as_mut() {
            following.cards.retain(|c| c.id != id);
            if following.current().is_none() {
                self.end_follow(state);
            }
        }
        // The next time the preacher says this verse it must come back.
        if let Some(source) = state.suggestion_refs.remove(id)
            && let Some(detector) = &state.detector
        {
            detector.release(&source.book, source.chapter, source.verse);
        }
        self.inner.services.scripture.dismiss_suggestion(id);
    }

    pub async fn dismiss_auto(&self, id: &str) {
        Self::cancel_auto(&mut *self.inner.state.lock().await, id);
        tracing::info!(id, "auto-present dismissed by user");
    }

    pub async fn set_auto_mode(&self, enabled: bool) {
        let mut state = self.inner.state.lock().await;
        if let Some(cfg) = state.cfg.as_mut() {
            cfg.auto_mode = enabled;
            self.quick().auto_mode = enabled;
        }
        if !enabled {
            self.voice().cancel();
            Self::cancel_autos(&mut state);
        }
    }

    pub async fn set_confidence_threshold(&self, threshold: f64) {
        if let Some(cfg) = self.inner.state.lock().await.cfg.as_mut() {
            cfg.confidence_threshold = threshold.clamp(0.0, 1.0);
        }
    }

    /// Passage auto-present, the countdown, follow-along and auto-clear,
    /// changed mid-service.
    pub async fn set_automation(&self, automation: ScriptureAutomation) {
        let mut state = self.inner.state.lock().await;
        if let Some(cfg) = state.cfg.as_mut() {
            cfg.auto_present_passages = automation.auto_present_passages;
            cfg.auto_present_delay_sec = f64::from(automation.auto_present_delay_sec.value());
            cfg.follow_along = automation.follow_along;
            cfg.follow_words_left = automation.follow_words_left.max(0.0);
            cfg.auto_clear = automation.auto_clear;
            cfg.auto_clear_delay_sec = automation.auto_clear_delay_sec.max(0.0);
            let context = (automation.context_speech, automation.context_requests);
            if (cfg.context_speech, cfg.context_requests) != context {
                (cfg.context_speech, cfg.context_requests) = context;
                // What the old rules had on its way goes no further.
                self.voice().cancel();
                Self::cancel_autos(&mut state);
                if let Some(detector) = &state.detector {
                    detector.set_context(automation.context_speech, automation.context_requests);
                }
            }
        }
        Self::prepare_reading(&self.inner, &mut state);
        if !automation.auto_clear {
            Self::cancel_auto_clear(&mut state);
        }
    }

    /// Auto-clear: takes scripture off the screens, but only while this verse
    /// is still what they show. Lyrics or a newer verse are left alone.
    async fn clear_scripture_if_live(
        &self,
        book: &str,
        chapter: f64,
        verse: f64,
        takeovers: u64,
    ) -> bool {
        let _present = self.inner.present.lock().await;
        if self.takeovers() != takeovers {
            return false;
        }
        let live = self.inner.services.program.scripture().map(|(c, _)| c);
        let showing = live.is_some_and(|c| {
            c.book.eq_ignore_ascii_case(book)
                && c.chapter == chapter
                && c.verse_start <= verse
                && verse <= c.verse_end.max(c.verse_start)
        });
        if !showing {
            return false;
        }
        tracing::info!(book, chapter, verse, "auto-clear: passage read through");
        self.clear_text_locked().await
    }

    pub async fn set_scripture_translation(&self, translation: &str) {
        if let Some(cfg) = self.inner.state.lock().await.cfg.as_mut() {
            cfg.scripture_translation = translation.into();
        }
    }

    fn cancel_auto(state: &mut State, id: &str) {
        if let Some(timer) = state.auto_timers.remove(id) {
            timer.abort();
        }
    }

    fn cancel_autos(state: &mut State) {
        for (_, timer) in state.auto_timers.drain() {
            timer.abort();
        }
    }

    /// Hands a detection to a bounded lookup task and returns at once, so a
    /// slow lookup cannot delay newer detections or retractions behind it.
    fn spawn_detection(&self, refs: Vec<ScriptureReference>) {
        use std::sync::atomic::Ordering;
        let seq = self.inner.next_detection.fetch_add(1, Ordering::SeqCst) + 1;
        if refs.iter().any(can_auto_present) {
            self.inner.latest_auto.store(seq, Ordering::SeqCst);
            self.inner
                .lookup
                .send_if_modified(|slot| slot.take().is_some());
        }
        let this = self.clone();
        let lookups = self.inner.lookups.clone();
        tokio::spawn(async move {
            let Ok(_permit) = lookups.acquire_owned().await else {
                return;
            };
            this.handle_detection(refs, seq).await;
        });
    }

    async fn handle_detection(&self, refs: Vec<ScriptureReference>, seq: u64) {
        let mut state = self.inner.state.lock().await;
        let Some(cfg) = state.cfg.clone() else { return };
        if !state.running {
            return;
        }
        let session_id = state.session.as_ref().map(|s| s.session_id.clone());
        // One pass per translation named; none named takes the playlist's or default.
        let requests: Vec<(ScriptureReference, Option<String>)> = refs
            .into_iter()
            .flat_map(|r| {
                if r.translations.is_empty() {
                    vec![(r, None)]
                } else {
                    r.translations
                        .clone()
                        .into_iter()
                        .map(|t| (r.clone(), Some(t)))
                        .collect()
                }
            })
            .collect();
        for (reference, requested) in requests {
            if state.withdrawn.contains(&reference.request) {
                continue;
            }
            let confirmed = is_confirmed(&reference);
            let plan_ref = PlanReference {
                book: reference.book.clone(),
                chapter: reference.chapter,
                verse_start: reference.verse_start,
                verse_end: reference.verse_end,
            };
            let live_plan = &self.inner.services.live_plan;
            let plan_entries = live_plan
                .with_index(|index| match_plan_reference(index, &plan_ref, requested.as_deref()));
            let plan_entry = plan_entries.first().cloned();
            // Progress follows the playlist even in a translation it does not hold.
            let progress = plan_entry.clone().or_else(|| {
                requested.as_ref().and_then(|_| {
                    live_plan
                        .with_index(|index| match_plan_reference(index, &plan_ref, None))
                        .into_iter()
                        .next()
                })
            });
            if let Some(entry) = progress.as_ref().filter(|_| confirmed) {
                live_plan.observe(&entry.reference, Some(&entry.plan_item_id));
            }
            let reading = reading_translation(
                self.command_context().as_ref(),
                &reference.book,
                reference.chapter,
            );
            let mut translation = requested
                .clone()
                .or_else(|| plan_entry.as_ref().map(|e| e.translation.clone()))
                .or_else(|| reading.clone())
                .unwrap_or_else(|| cfg.scripture_translation.clone());
            let mut requested_translation = None;
            let trace = self.start_trace(&reference, &translation, &cfg);
            let traces = &self.inner.services.traces;
            let mut verses: Vec<ScriptureVerse> =
                plan_entries.iter().map(|e| e.verse.clone()).collect();
            // The chapter being read is already here: no lookup.
            if verses.is_empty()
                && let Some(found) = state
                    .chapter(&reference.book, reference.chapter, &translation)
                    .and_then(|c| {
                        c.range(
                            reference.verse_start,
                            reference.verse_end.unwrap_or(reference.verse_start),
                        )
                    })
            {
                verses = found;
            }
            if verses.is_empty() {
                let warming = state
                    .warming
                    .as_ref()
                    .filter(|w| w.matches(&reference.book, reference.chapter, &translation))
                    .map(|w| w.ready.clone());
                if confirmed
                    && self
                        .inner
                        .latest_auto
                        .load(std::sync::atomic::Ordering::SeqCst)
                        == seq
                {
                    let name = crate::voice::reference_text(
                        &reference.book,
                        reference.chapter,
                        reference.verse_start,
                        reference.verse_end.unwrap_or(reference.verse_start),
                    );
                    self.inner.lookup.send_replace(Some(PendingLookup {
                        seq,
                        request: reference.request,
                        label: format!("{name}  ·  {translation}"),
                    }));
                }
                // Lookups go to the network: never hold the state across them.
                drop(state);
                traces.mark(trace.as_deref(), Stage::BibleLookupStartedAt);
                let scripture = self.inner.services.scripture.clone();
                let lookup_ref = reference.clone();
                let quiet = requested
                    .clone()
                    .or_else(|| plan_entry.is_none().then(|| reading.clone()).flatten());
                let found =
                    kairo_scripture::api_bible::detection::lookup_with_translation_fallback(
                        |candidate: String| {
                            let scripture = scripture.clone();
                            let r = lookup_ref.clone();
                            let ready = warming.clone().filter(|_| candidate == translation);
                            async move {
                                let end = r
                                    .verse_end
                                    .map(|e| format!("-{}", number_to_string(e)))
                                    .unwrap_or_default();
                                let query = format!(
                                    "{} {}:{}{end}",
                                    r.book,
                                    number_to_string(r.chapter),
                                    number_to_string(r.verse_start)
                                );
                                // Never wait for a speculative chapter. Take the first
                                // successful result if the verse overlaps its download.
                                let search = scripture.search(query, candidate.clone());
                                tokio::pin!(search);
                                let response = if let Some(mut ready) = ready {
                                    tokio::select! {
                                        result = &mut search => result,
                                        result = ready.changed() => {
                                            if result.is_ok() && let Some(verses) = self.inner.state.lock().await
                                                .chapter(&r.book, r.chapter, &candidate)
                                                .and_then(|c| c.range(r.verse_start, r.verse_end.unwrap_or(r.verse_start))) {
                                                return Ok(verses);
                                            }
                                            search.await
                                        }
                                    }
                                } else { search.await };
                                Ok::<_, String>(match response {
                                    Ok(results) => {
                                        results.into_iter().flat_map(|x| x.verses).collect()
                                    }
                                    Err(error) => {
                                        tracing::warn!(book = r.book, error, "bible lookup error");
                                        Vec::new()
                                    }
                                })
                            }
                        },
                        &translation,
                        quiet.as_deref(),
                        &cfg.scripture_translation,
                    )
                    .await;
                self.inner.lookup.send_if_modified(|slot| {
                    if slot.as_ref().is_some_and(|p| p.seq == seq) {
                        *slot = None;
                        true
                    } else {
                        false
                    }
                });
                traces.mark(trace.as_deref(), Stage::BibleLookupCompletedAt);
                state = self.inner.state.lock().await;
                if let Ok(found) = found {
                    verses = found.verses;
                    translation = found.translation;
                    requested_translation = requested.as_ref().and(found.requested_translation);
                }
            }
            // A lookup can finish after stop or after another service started.
            if !state.running || state.session.as_ref().map(|s| s.session_id.clone()) != session_id
            {
                traces.complete(trace.as_deref(), TraceStatus::Cancelled.into());
                return;
            }
            if state.withdrawn.contains(&reference.request) {
                traces.complete(trace.as_deref(), TraceStatus::Superseded.into());
                continue;
            }
            let detector = state.detector.clone();
            if reference.suggestion_only
                && !detector
                    .as_ref()
                    .is_some_and(|d| d.is_general_quote_current(&reference))
            {
                traces.complete(trace.as_deref(), TraceStatus::Superseded.into());
                continue;
            }
            let live = self.inner.services.program.scripture().map(|(c, _)| c);
            // No card reached the operator, or the passage is already showing
            // word for word (another card would only repeat it): let the next
            // mention try again.
            let on_screen = verses.len() == 1
                && !state.unshown
                && is_on_screen(
                    live.as_ref(),
                    &reference.book,
                    reference.chapter,
                    reference.verse_start,
                    reference.verse_end,
                    &translation,
                );
            if verses.is_empty() || on_screen {
                if let Some(d) = &detector {
                    d.release(&reference.book, reference.chapter, reference.verse_start);
                }
                traces.complete(
                    trace.as_deref(),
                    if on_screen {
                        TraceStatus::Cancelled.into()
                    } else {
                        CompleteInput {
                            failure_reason: Some(TraceFailureReason::VerseNotFound),
                            ..TraceStatus::Failed.into()
                        }
                    },
                );
                continue;
            }
            let ranged = reference
                .verse_end
                .is_some_and(|e| e > reference.verse_start);
            // "Verses 3 to 5, and then 9": a verse added to a list joins the
            // passage it follows and waits its turn, instead of jumping the
            // screen ahead.
            let joined = (confirmed && reference.joins)
                .then(|| state.passage_ahead())
                .flatten()
                .and_then(|(passage, cards)| {
                    let held: Vec<&ScriptureVerse> = cards
                        .iter()
                        .filter(|c| c.translation == translation)
                        .filter_map(|c| c.verses.first())
                        .collect();
                    let follows = !held.is_empty()
                        && held.len() == cards.len()
                        && held.iter().all(|v| {
                            v.book == reference.book
                                && v.chapter == reference.chapter
                                && v.verse < reference.verse_start
                        });
                    follows.then(|| {
                        let mut numbers: Vec<f64> = held.iter().map(|v| v.verse).collect();
                        numbers.extend(verses.iter().map(|v| v.verse));
                        let next = cards
                            .iter()
                            .map(|c| c.passage_index.unwrap_or(0.0))
                            .fold(f64::NEG_INFINITY, f64::max)
                            + 1.0;
                        (
                            passage,
                            next,
                            verse_list_reference(&reference.book, reference.chapter, &numbers),
                        )
                    })
                });
            let passage_id = format!(
                "{}-{}-{}-{}-{}-{}",
                reference
                    .book
                    .to_lowercase()
                    .split(kairo_domain::js::is_whitespace)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("-"),
                number_to_string(reference.chapter),
                number_to_string(reference.verse_start),
                number_to_string(reference.verse_end.unwrap_or(reference.verse_start)),
                translation.to_lowercase(),
                now_ms()
            );
            let passage_reference = if ranged {
                format!(
                    "{} {}:{}-{}",
                    reference.book,
                    number_to_string(reference.chapter),
                    number_to_string(reference.verse_start),
                    number_to_string(reference.verse_end.unwrap_or_default())
                )
            } else {
                format!(
                    "{} {}:{}",
                    reference.book,
                    number_to_string(reference.chapter),
                    number_to_string(reference.verse_start)
                )
            };
            let (passage_id, passage_reference, first_index) = match &joined {
                Some((id, next, title)) => (id.clone(), title.clone(), *next),
                None => (passage_id, passage_reference, 0.0),
            };
            let count = verses.len();
            let total = first_index as usize + count;
            for (index, verse) in verses.iter().enumerate() {
                let Value::Object(fields) = json!({
                    "id": format!("{}-{}", now_ms(), random_suffix()),
                    "reference": format!("{} {}:{}", verse.book, number_to_string(verse.chapter), number_to_string(verse.verse)),
                    "verses": if verse.text.is_empty() { vec![] } else { vec![verse.clone()] },
                    "translation": translation,
                    "requestedTranslation": requested_translation,
                    "confidence": reference.confidence,
                    "source": "auto",
                    "suggestionOnly": reference.suggestion_only.then_some(true),
                    "ambiguous": reference.ambiguous.then_some(true),
                    "provisional": reference.provisional.then_some(true),
                    "quoteEvidence": reference.quote_evidence,
                    "triggerText": reference.source_text,
                    "passageId": passage_id,
                    "passageReference": passage_reference,
                    "passageIndex": first_index + index as f64,
                    "passageLength": total,
                    "planId": plan_entry.as_ref().map(|e| e.plan_id.clone()),
                    "planItemId": plan_entry.as_ref().map(|e| e.plan_item_id.clone()),
                    "planMatch": plan_entry.as_ref().map(|_| if reference.detection_type == DetectionType::Quote { "quote" } else { "reference" }),
                    "correlationId": trace,
                }) else {
                    unreachable!()
                };
                let suggestion = crate::suggestion::from_fields(fields);
                // A chapter-only fallback may have arrived during the pause.
                // Retire it before the confirmed card claims the same verse.
                if confirmed
                    && let Some(mut prior) = state
                        .pending
                        .iter()
                        .find(|s| {
                            s.reference == suggestion.reference
                                && s.translation == suggestion.translation
                                && state.suggestion_refs.get(&s.id).is_some_and(|r| r.partial)
                        })
                        .cloned()
                {
                    state.suggestion_refs.remove(&prior.id);
                    self.dismiss_locked(&mut state, &prior.id);
                    prior.retracted = Some(true);
                    self.inner.services.scripture.receive_suggestion(prior);
                }
                state.put_pending(suggestion.clone());
                if joined.is_some()
                    && let Some(following) = state
                        .follow
                        .as_mut()
                        .filter(|f| suggestion.passage_id.as_ref() == Some(&f.state.passage_id))
                {
                    following.cards.push(suggestion.clone());
                    // A newly specified list supplies its own stopping point.
                    following.mode = ReadingMode::Bounded;
                    Self::prepare_reading(&self.inner, &mut state);
                    Self::cancel_auto_clear(&mut state);
                }
                state.suggestion_refs.insert(
                    suggestion.id.clone(),
                    CardSource {
                        intent: reference.intent,
                        partial: reference.detection_type == DetectionType::Partial,
                        book: reference.book.clone(),
                        chapter: reference.chapter,
                        verse: verse.verse,
                        request: reference.request,
                    },
                );
                if let Some(session) = state.session.as_mut() {
                    session.total_detections += 1.0;
                }
                self.inner
                    .services
                    .scripture
                    .receive_suggestion(suggestion.clone());
                if index == 0 {
                    traces.mark(trace.as_deref(), Stage::SuggestionPublishedAt);
                }
                // Each card moves the follow-up on, so "next verse" continues after it.
                if confirmed {
                    self.note_follow_up(&suggestion);
                }
                let gate = Gate::Heard {
                    request: reference.request,
                    turn: reference.turn,
                };
                // The settings as they are now, not before the lookup. A
                // translation standing in for the one asked for needs a yes.
                if let Some(cfg) = state.cfg.clone()
                    && self.may_present(&state, &gate, &suggestion)
                    && requested_translation.is_none()
                    && index == 0
                    && joined.is_none()
                    && (count == 1 || cfg.auto_present_passages)
                    && can_auto_present(&reference)
                    && self
                        .inner
                        .latest_auto
                        .load(std::sync::atomic::Ordering::SeqCst)
                        <= seq
                    && reference.confidence >= cfg.confidence_threshold
                    && let Some(content) = self.prepare_projection(&suggestion)
                {
                    let delay_sec = if crate::detector::presents_at_once(&reference) {
                        0.0
                    } else {
                        cfg.auto_present_delay_sec
                    };
                    self.schedule_auto(&mut state, delay_sec, suggestion, content, gate);
                }
            }
            state.update_health(ServiceName::Detector, HealthStatus::Ok, None);
        }
        self.emit_status(&state);
    }

    /// Starts a latency trace for a recognised reference. References without
    /// a receipt time (tests, manual entry) are not traced.
    fn start_trace(
        &self,
        reference: &ScriptureReference,
        translation: &str,
        cfg: &OrchestratorConfig,
    ) -> Option<String> {
        let received = reference.stt_received_at?;
        let range = reference
            .verse_end
            .filter(|end| *end > reference.verse_start)
            .map(|end| format!("-{}", number_to_string(end)))
            .unwrap_or_default();
        Some(
            self.inner.services.traces.start(TraceStartInput {
                correlation_id: String::new(),
                source_text: reference.source_text.clone(),
                transcript_source: reference
                    .transcript_source
                    .unwrap_or(TranscriptSource::Final),
                resolver: reference.resolver.unwrap_or(ScriptureResolver::Explicit),
                translation: Some(translation.into()),
                auto_present_delay_ms: Some(if crate::detector::presents_at_once(reference) {
                    0.0
                } else {
                    cfg.auto_present_delay_sec * 1000.0
                }),
                presenter_connection_mode: None,
                reference: Some(format!(
                    "{} {}:{}{range}",
                    reference.book,
                    number_to_string(reference.chapter),
                    number_to_string(reference.verse_start)
                )),
                stt_received_at: received,
                detection_started_at: reference.detection_started_at,
                citation_recognized_at: None,
            }),
        )
    }

    /// The operator's window to cancel before a verse reaches the room. One
    /// countdown at a time: a newer one supersedes the older, even at 0 s.
    fn schedule_auto(
        &self,
        state: &mut State,
        delay_sec: f64,
        suggestion: ScriptureSuggestion,
        content: PushContent,
        gate: Gate,
    ) {
        let delay_ms = delay_sec * 1000.0;
        Self::cancel_autos(state);
        let weak = Arc::downgrade(&self.inner);
        let id = suggestion.id.clone();
        let fired = suggestion.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs_f64((delay_ms / 1000.0).max(0.0))).await;
            let Some(inner) = weak.upgrade() else { return };
            let orchestrator = Orchestrator { inner };
            let mut state = orchestrator.inner.state.lock().await;
            if state.auto_timers.remove(&fired.id).is_none() {
                return;
            }
            drop(state);
            orchestrator
                .inner
                .services
                .traces
                .mark(fired.correlation_id.as_deref(), Stage::CountdownCompletedAt);
            if orchestrator
                .present_scripture(fired, Some(content), Some(gate))
                .await
            {
                orchestrator.inner.services.usage.track("scripture_auto");
            }
        });
        state.auto_timers.insert(id.clone(), timer);
        self.inner.services.traces.mark(
            suggestion.correlation_id.as_deref(),
            Stage::CountdownStartedAt,
        );
        let _ = self.inner.pending_auto.send(PendingAutoPresent {
            suggestion_id: id,
            reference: suggestion.reference.clone(),
            expires_at: now_ms() + delay_ms,
        });
        tracing::info!(
            reference = suggestion.reference,
            delay_sec,
            "auto-present scheduled"
        );
    }

    /// Looks the card's verse up in another translation; presenting it later
    /// uses the new copy.
    pub async fn retranslate_suggestion(
        &self,
        suggestion: ScriptureSuggestion,
        translation: &str,
    ) -> Result<ScriptureSuggestion, String> {
        let results = self
            .inner
            .services
            .scripture
            .search(suggestion.reference.clone(), translation.into())
            .await?;
        let verses: Vec<ScriptureVerse> = results.into_iter().flat_map(|r| r.verses).collect();
        if verses.is_empty() {
            return Err(format!(
                "{translation} isn't available for {}. Download it or add an API.Bible key in Settings → Scripture.",
                suggestion.reference
            ));
        }
        let updated = ScriptureSuggestion {
            requested_translation: None,
            translation: translation.into(),
            verses,
            ..suggestion
        };
        self.inner.state.lock().await.put_pending(updated.clone());
        Ok(updated)
    }

    pub async fn present_scripture_directly(&self, suggestion: ScriptureSuggestion) {
        self.inner.services.usage.track("scripture_manual");
        self.operator_took_over().await;
        self.present_scripture(suggestion, None, None).await;
    }

    /// Follow-along moved on by itself a moment ago, so "next verse" asks for
    /// what is already showing.
    fn just_stepped(&self) -> bool {
        self.inner
            .scripture_live_at
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|at| at.elapsed() < NEXT_ALREADY_SHOWN)
    }

    /// Counted steps and chains are context rules too: before those act on
    /// the screen, only the single commands do.
    async fn takes_command(&self, text: &str) -> bool {
        let state = self.inner.state.lock().await;
        state
            .cfg
            .as_ref()
            .is_some_and(|c| c.context_speech == ContextSpeech::On)
            || matches!(
                crate::voice::parse_voice_command(text),
                Some(command) if !matches!(command, VoiceCommand::Step(n) if n.abs() > 1)
            )
    }

    /// A finished command is not part of the reading, but it ends the phrase.
    async fn end_utterance(&self) {
        if let Some(following) = self.inner.state.lock().await.follow.as_mut() {
            following.used = 0;
        }
    }

    /// Follows the reading of what just went live. A single verse is
    /// followed too, so auto-clear can tell when it has been read.
    fn follow_presented(&self, state: &mut State, suggestion: &ScriptureSuggestion) {
        Self::cancel_auto_clear(state);
        let Some(passage) = suggestion.passage_id.clone() else {
            return self.end_follow(state);
        };
        let index = suggestion.passage_index.unwrap_or(0.0);
        let fresh = || PassageFollowState {
            passage_id: passage.clone(),
            current_index: index,
            matched_token_indexes: Vec::new(),
            read_to: None,
            heard_count: None,
        };
        let mut following = match state.follow.take() {
            Some(f) if f.state.passage_id == passage => f,
            _ => {
                if let Some(first) = suggestion.verses.first() {
                    self.prefetch_chapter(
                        state,
                        first.book.clone(),
                        first.chapter,
                        suggestion.translation.clone(),
                    );
                }
                let mode = match state.suggestion_refs.get(&suggestion.id).map(|r| r.intent) {
                    Some(ReadingIntent::Start) => ReadingMode::Ask,
                    Some(ReadingIntent::Read) => ReadingMode::Evidence,
                    _ => ReadingMode::Bounded,
                };
                let mode = if state
                    .pending
                    .iter()
                    .any(|s| s.passage_id.as_ref() == Some(&passage))
                {
                    ReadingMode::Bounded
                } else {
                    mode
                };
                Following {
                    listening: Listening::default(),
                    mode,
                    preview: None,
                    since: std::time::Instant::now(),
                    used: 0,
                    phrase: String::new(),
                    state: fresh(),
                    cards: state
                        .pending
                        .iter()
                        .filter(|s| s.passage_id.as_deref() == Some(passage.as_str()))
                        .cloned()
                        .collect(),
                }
            }
        };
        // Follow-along itself presented this card: what was heard since stays.
        if following.state.current_index != index {
            following.state = fresh();
            following.listening = Listening::default();
        }
        if !following
            .cards
            .iter()
            .any(|c| c.passage_index.unwrap_or(0.0) == index)
        {
            following.cards.push(suggestion.clone());
        }
        state.follow = Some(following);
        Self::prepare_reading(&self.inner, state);
        self.publish_follow(state);
    }

    /// Fetches the chapter a reading began in, so it can be followed past
    /// the verses detected and its verses are found without a lookup.
    fn prefetch_chapter(&self, state: &mut State, book: String, chapter: f64, translation: String) {
        if state.chapter(&book, chapter, &translation).is_some()
            || state
                .warming
                .as_ref()
                .is_some_and(|w| w.matches(&book, chapter, &translation))
        {
            return;
        }
        let (done, ready) = watch::channel(false);
        state.warming = Some(ChapterWarmup {
            book: book.clone(),
            chapter,
            translation: translation.clone(),
            ready,
        });
        let generation = state.start_generation;
        let weak = Arc::downgrade(&self.inner);
        let scripture = self.inner.services.scripture.clone();
        tokio::spawn(async move {
            match chapter_verses(scripture.as_ref(), &book, chapter, translation.clone()).await {
                Ok(verses) if !verses.is_empty() => {
                    let Some(inner) = weak.upgrade() else { return };
                    let mut state = inner.state.lock().await;
                    if state.start_generation != generation {
                        return;
                    }
                    state
                        .chapters
                        .retain(|c| !c.is(&book, chapter, &translation));
                    state.chapters.insert(
                        0,
                        ChapterText {
                            book,
                            chapter,
                            translation,
                            verses,
                        },
                    );
                    state.chapters.truncate(CHAPTERS_KEPT);
                    Self::prepare_reading(&inner, &mut state);
                    done.send_replace(true);
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(book, chapter, error, "chapter prefetch failed"),
            }
        });
    }

    /// The verse after the passage's last card, as a card of the passage,
    /// when the reader went on into it.
    fn read_on(
        state: &State,
        following: &Following,
        text: &str,
    ) -> Option<(ScriptureSuggestion, f64, f64)> {
        let last = following.state.current_index;
        let card = following
            .cards
            .iter()
            .find(|c| c.passage_index.unwrap_or(0.0) == last)?;
        let verse = card.verses.first()?;
        let chapter = state.chapter(&verse.book, verse.chapter, &card.translation)?;
        let next = chapter
            .verses
            .iter()
            .find(|v| v.verse == verse.verse + 1.0)?;
        let (reached, hits) = read_on_progress(&next.text, &following.phrase, text)?;
        Some((
            Self::continuation(following, next, &card.translation, text),
            reached,
            hits,
        ))
    }

    fn continuation(
        following: &Following,
        next: &ScriptureVerse,
        translation: &str,
        text: &str,
    ) -> ScriptureSuggestion {
        let last = following.state.current_index;
        let mut card = crate::suggestion::manual(
            format!("follow-{}-{}", following.state.passage_id, last + 1.0),
            crate::voice::reference_text(&next.book, next.chapter, next.verse, next.verse),
            vec![next.clone()],
            translation.to_owned(),
            text.to_owned(),
            Some(following.state.passage_id.clone()),
            Some(last + 1.0),
        );
        let mut numbers: Vec<_> = following
            .cards
            .iter()
            .flat_map(|s| &s.verses)
            .map(|v| v.verse)
            .collect();
        numbers.push(next.verse);
        card.passage_reference = Some(verse_list_reference(&next.book, next.chapter, &numbers));
        card.passage_length = Some(last + 2.0);
        card
    }

    /// Keep speculative verses out of pending suggestions, history and spoken
    /// navigation. The first preview participates in matching only after Yes.
    fn prepare_reading(inner: &Inner, state: &mut State) {
        let Some(f) = state.follow.as_mut() else {
            return;
        };
        f.preview = None;
        let offer = (|| {
            if !matches!(f.mode, ReadingMode::Ask | ReadingMode::Approved)
                || !state.cfg.as_ref()?.follow_along
                || f.cards
                    .iter()
                    .any(|s| s.passage_index.unwrap_or_default() > f.state.current_index)
            {
                return None;
            }
            let card = f
                .cards
                .iter()
                .find(|s| s.passage_index.unwrap_or_default() == f.state.current_index)?;
            let verse = card.verses.first()?;
            let chapter = state
                .chapters
                .iter()
                .find(|c| c.is(&verse.book, verse.chapter, &card.translation))?;
            let upcoming: Vec<_> = [1., 2.]
                .into_iter()
                .map_while(|offset| {
                    chapter
                        .verses
                        .iter()
                        .find(|v| v.verse == verse.verse + offset)
                        .cloned()
                })
                .collect();
            let next = upcoming.first()?;
            if f.mode == ReadingMode::Approved {
                f.preview = Some(Self::continuation(f, next, &card.translation, ""));
            }
            Some(ReadingOffer {
                passage_id: f.state.passage_id.clone(),
                reference: card.reference.clone(),
                upcoming,
                approved: f.mode == ReadingMode::Approved,
            })
        })();
        inner.reading.send_if_modified(|current| {
            if *current == offer {
                return false;
            }
            *current = offer;
            true
        });
    }

    fn end_follow(&self, state: &mut State) {
        Self::cancel_auto_clear(state);
        if state.follow.take().is_some() {
            self.inner.reading.send_replace(None);
            self.publish_follow(state);
        }
    }

    fn publish_follow(&self, state: &State) {
        let _ = self
            .inner
            .follow_progress
            .send(state.follow.as_ref().map(|f| f.state.clone()));
    }

    fn cancel_auto_clear(state: &mut State) {
        if let Some((_, timer)) = state.auto_clear.take() {
            timer.abort();
        }
    }

    /// A reading moves the screen to the next verse of the passage on
    /// screen (`advanceAutoFollowFromText`). Presenting is spawned, so the
    /// transcript path never waits on a screen.
    async fn advance_follow(&self, text: &str, final_text: bool) {
        if kairo_domain::js::trim(text).is_empty() {
            return;
        }
        let mut state = self.inner.state.lock().await;
        let follow_along = state.cfg.as_ref().is_some_and(|c| c.follow_along);
        let words_left = state.cfg.as_ref().map_or(0.0, |c| c.follow_words_left);
        let detector = state.detector.clone();
        let Some(following) = state.follow.as_mut() else {
            return;
        };
        let follow_along =
            follow_along && !matches!(following.mode, ReadingMode::Ask | ReadingMode::Stay);
        let tracking =
            follow_along && (following.mode == ReadingMode::Approved || following.cards.len() > 1);
        let cue = tracking.then(|| reading_activity::cue(text)).flatten();
        let resume_end = cue == Some(Activity::Resuming) && following.listening.held_end;
        if tracking && !resume_end {
            let repeat = final_text
                && following.state.read_to.unwrap_or_default() >= 3.
                && following.current().is_some_and(|v| {
                    reading_activity::repeated(
                        &v.text,
                        text,
                        following.state.read_to.unwrap_or_default() as usize,
                    )
                });
            if let Some(activity) = cue.or(repeat.then_some(Activity::Repeating)) {
                if final_text {
                    following.listening.enter(activity);
                    following.used = 0;
                    following.phrase.clear();
                    Self::cancel_auto_clear(&mut state);
                }
                return;
            }
        }
        let previewing = follow_along
            && following.preview.is_some()
            && !following
                .cards
                .iter()
                .any(|s| s.passage_index == Some(following.state.current_index + 1.));
        if previewing && let Some(next) = following.preview.take() {
            following.cards.push(next);
        }
        let aside = if tracking {
            reading_activity::aside_after(text)
        } else {
            None
        };
        let (mut update, used) = update_passage_follow_strict(
            &following.state,
            aside.unwrap_or(text),
            &following.cards,
            final_text,
            words_left as usize,
            following.used,
        );
        if final_text && update.next_suggestion_id.is_none() {
            let index = following.state.current_index + 1.0;
            let next = following
                .cards
                .iter()
                .find(|c| c.passage_index == Some(index));
            if let (Some(card), Some(verse)) = (next, following.current())
                && let Some(words) = card.verses.first().map(|v| v.text.as_str())
                && let Some((reached, heard)) =
                    reads_next(&verse.text, words, &format!("{} {text}", following.phrase))
            {
                update.next_suggestion_id = Some(card.id.clone());
                update.state = PassageFollowState {
                    current_index: index,
                    matched_token_indexes: Vec::new(),
                    read_to: Some(reached as f64),
                    heard_count: Some(heard as f64),
                    ..update.state
                };
            }
        }
        if tracking
            && let Some(next) = following
                .cards
                .iter()
                .find(|c| c.passage_index == Some(following.state.current_index + 1.))
        {
            let paused = matches!(
                following.listening.activity,
                Activity::Explaining | Activity::Repeating
            );
            let matched = update.state.heard_count.unwrap_or_default()
                - following.state.heard_count.unwrap_or_default();
            let next_started = paused
                && following.listening.held_end
                && next
                    .verses
                    .first()
                    .is_some_and(|v| read_on_progress(&v.text, &following.phrase, text).is_some());
            if resume_end {
                update.next_suggestion_id = Some(next.id.clone());
                update.state = PassageFollowState {
                    current_index: following.state.current_index + 1.,
                    read_to: Some(0.),
                    heard_count: Some(0.),
                    matched_token_indexes: vec![],
                    ..update.state
                };
            } else if aside.is_some()
                || (paused
                    && !next_started
                    && (following.listening.held_end
                        || (update.next_suggestion_id.is_none() && matched < 2.)))
            {
                if previewing {
                    following.preview = following.cards.pop();
                }
                if final_text {
                    if aside.is_some() {
                        following.listening.held_end |= update.next_suggestion_id.is_some();
                        following.listening.enter(Activity::Explaining);
                    }
                    following.phrase = text.to_owned();
                    following.used = 0;
                    Self::cancel_auto_clear(&mut state);
                }
                return;
            } else if final_text && update.next_suggestion_id.is_none() {
                following.listening.observe(matched);
            }
        }
        if previewing && update.next_suggestion_id.is_none() {
            following.preview = following.cards.pop();
        }
        // A finished phrase ends its utterance; the next one starts over.
        following.used = if final_text { 0 } else { used };
        if final_text {
            tracing::info!(
                verse = following.state.current_index,
                read_to = update.state.read_to,
                heard = update.state.heard_count,
                next = update.next_suggestion_id.as_deref(),
                follow_along,
                "follow-along heard a phrase"
            );
        }
        // An interim only ever moves the screen on; otherwise it changes nothing.
        if !final_text && update.next_suggestion_id.is_none() {
            return;
        }
        let read = following.current().cloned();
        let Some(next) = update.next_suggestion_id else {
            following.state = update.state;
            let ending = passage_ending(&following.state, &following.cards);
            let through = ending == PassageEnding::Complete;
            let extra = state
                .follow
                .as_ref()
                .filter(|f| {
                    final_text
                        && follow_along
                        && f.mode == ReadingMode::Evidence
                        && ending != PassageEnding::Reading
                })
                .and_then(|f| Self::read_on(&state, f, text));
            if (through || extra.is_some())
                && let (Some(detector), Some(verse)) = (&detector, &read)
            {
                detector.note_read(&verse.book, verse.chapter, verse.verse);
            }
            let Some((card, reached, hits)) = extra else {
                if final_text && let Some(following) = state.follow.as_mut() {
                    following.phrase.clear();
                    following.phrase.push_str(text);
                }
                self.publish_follow(&state);
                if through {
                    self.arm_auto_clear(&mut state);
                }
                return;
            };
            if let Some(following) = state.follow.as_mut() {
                following.cards.push(card.clone());
                following.phrase.clear();
                following.state = PassageFollowState {
                    current_index: card.passage_index.unwrap_or(0.0),
                    read_to: Some(reached),
                    heard_count: Some(hits),
                    matched_token_indexes: Vec::new(),
                    ..following.state.clone()
                };
            }
            drop(state);
            self.present_next(card, true);
            return;
        };
        // Follow-along off: the operator moves the screen, so the reading
        // stays on the verse that is showing.
        if !follow_along {
            return;
        }
        following.phrase.clear();
        following.listening = Listening::default();
        following.state = update.state;
        let card = following.cards.iter().find(|c| c.id == next).cloned();
        if let (Some(detector), Some(verse)) = (&detector, &read) {
            detector.note_read(&verse.book, verse.chapter, verse.verse);
        }
        let Some(card) = card.filter(|c| c.suggestion_only != Some(true)) else {
            self.publish_follow(&state);
            return;
        };
        Self::cancel_auto(&mut state, &card.id);
        state.take_pending(&card.id);
        drop(state);
        self.present_next(card, previewing);
    }

    /// Follow-along moved on to `card`: it goes up at once, unless the
    /// operator put something else up, or the reading moved, meanwhile.
    /// Presenting publishes the progress, so the booth changes with the
    /// screens and not ahead of them.
    fn present_next(&self, card: ScriptureSuggestion, extended: bool) {
        let takeovers = self.takeovers();
        let weak = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            let Some(inner) = weak.upgrade() else { return };
            let this = Orchestrator { inner };
            this.note_follow_step();
            let added = extended.then(|| card.clone());
            if this
                .present_scripture(card, None, Some(Gate::Follow { takeovers }))
                .await
            {
                if let Some(card) = added {
                    this.inner.services.scripture.receive_suggestion(card);
                }
            } else {
                // Nothing moved, so "next verse" is a step again.
                *this
                    .inner
                    .scripture_live_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
            }
        });
    }

    /// Once the passage on screen has been read through, scripture clears
    /// after the configured pause, unless something else goes live first.
    fn arm_auto_clear(&self, state: &mut State) {
        let Some(delay) = state
            .cfg
            .as_ref()
            .filter(|c| c.auto_clear)
            .map(|c| c.auto_clear_delay_sec)
        else {
            return;
        };
        let Some(following) = &state.follow else {
            return;
        };
        let passage = following.state.passage_id.clone();
        let index = following.state.current_index;
        if state
            .auto_clear
            .as_ref()
            .is_some_and(|(armed, _)| *armed == passage)
        {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        let armed = passage.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs_f64(delay.max(0.0))).await;
            let Some(inner) = weak.upgrade() else { return };
            let this = Orchestrator { inner };
            let (verse, takeovers) = {
                let mut state = this.inner.state.lock().await;
                // Taken first: clearing ends the follow, which cancels this timer.
                if state.auto_clear.take().is_none() {
                    return;
                }
                let Some(verse) = state
                    .follow
                    .as_ref()
                    .filter(|f| f.state.passage_id == armed && f.state.current_index == index)
                    .and_then(Following::current)
                    .cloned()
                else {
                    return;
                };
                (verse, this.takeovers())
            };
            this.clear_scripture_if_live(&verse.book, verse.chapter, verse.verse, takeovers)
                .await;
        });
        state.auto_clear = Some((passage, timer));
    }

    /// Follow-along just moved the screen on by itself.
    pub fn note_follow_step(&self) {
        *self
            .inner
            .scripture_live_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tokio::time::Instant::now());
    }

    /// Puts a verse on the screens. `gate` is for automation: with the
    /// screens its own, it must still be wanted. `false` when it was not.
    async fn present_scripture(
        &self,
        suggestion: ScriptureSuggestion,
        prepared: Option<PushContent>,
        gate: Option<Gate>,
    ) -> bool {
        let _present = self.inner.present.lock().await;
        if let Some(gate) = &gate {
            let mut state = self.inner.state.lock().await;
            if !self.may_present(&state, gate, &suggestion) {
                tracing::info!(
                    reference = suggestion.reference,
                    ?gate,
                    "no longer wanted on screen"
                );
                self.inner.services.traces.complete(
                    suggestion.correlation_id.as_deref(),
                    TraceStatus::Cancelled.into(),
                );
                return false;
            }
            state.take_pending(&suggestion.id);
        }
        let suggestion = single_verse_suggestion(&suggestion);
        let content = prepared.or_else(|| self.prepare_projection(&suggestion));
        let traces = &self.inner.services.traces;
        let trace = suggestion.correlation_id.as_deref();
        traces.mark(trace, Stage::PresenterRequestStartedAt);
        let results = match &content {
            Some(content) => {
                self.dispatch_content(content, OverlayContentKind::Scripture)
                    .await
            }
            None => Vec::new(),
        };
        traces.mark(trace, Stage::PresenterRequestCompletedAt);
        traces.mark(trace, Stage::PresenterStateCheckStartedAt);
        // Accepted by a screen; its frame is confirmed below, once drawn.
        traces.complete(
            trace,
            if results.iter().any(|r| r.ok) {
                CompleteInput {
                    confirmation: Some(ConfirmationLevel::RequestAccepted),
                    ..TraceStatus::Presented.into()
                }
            } else {
                CompleteInput {
                    failure_reason: Some(TraceFailureReason::PresenterRejected),
                    ..TraceStatus::Failed.into()
                }
            },
        );
        self.watch_frame(&suggestion, &results);
        let mut state = self.inner.state.lock().await;
        let state = &mut *state;
        self.record_dispatch_health(state, &results);
        // Live in the program whether or not a screen took it.
        if !results.iter().any(|r| r.ok) {
            tracing::warn!(
                reference = suggestion.reference,
                "scripture is live but no screen took it"
            );
        }
        state.unshown = !results.is_empty() && !results.iter().any(|r| r.ok);
        if state.unshown
            && let Some(detector) = &state.detector
            && let Some(first) = suggestion.verses.first()
        {
            // Saying it again is how a preacher retries.
            detector.release(&first.book, first.chapter, first.verse);
        }
        self.inner
            .services
            .live_plan
            .observe(&suggestion.reference, suggestion.plan_item_id.as_deref());
        if let Some(session) = state.session.as_mut() {
            session.total_presentations += 1.0;
        }
        // Reading this passage aloud from here on is following along.
        if let Some(detector) = &state.detector {
            let passage = reading_passage_of(&suggestion).map(|mut passage| {
                // Every card of this passage, so the whole reading is known.
                let mut verses: Vec<&ScriptureVerse> = state
                    .pending
                    .iter()
                    .filter(|s| s.passage_id.is_some() && s.passage_id == suggestion.passage_id)
                    .flat_map(|s| s.verses.iter())
                    .chain(suggestion.verses.iter())
                    .collect();
                verses.sort_by(|a, b| a.verse.total_cmp(&b.verse));
                verses.dedup_by(|a, b| a.verse == b.verse);
                passage.text = verses
                    .iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                passage
            });
            detector.set_reading_passage(passage);
            if let Some(first) = suggestion.verses.first() {
                detector.note_shown(
                    &first.book,
                    first.chapter,
                    first.verse,
                    &suggestion.translation,
                );
            }
        }
        self.follow_presented(state, &suggestion);
        if let (Some(content), Some(first), Some(last)) = (
            &content,
            suggestion.verses.first(),
            suggestion.verses.last(),
        ) {
            self.inner.services.program.set_scripture_slide(
                content.reference.clone(),
                content.text.clone(),
                ScriptureSlideMeta {
                    book: first.book.clone(),
                    chapter: first.chapter,
                    verse_start: first.verse,
                    verse_end: last.verse,
                    translation: suggestion.translation.clone(),
                    passage_id: suggestion
                        .passage_id
                        .clone()
                        .unwrap_or_else(|| suggestion.id.clone()),
                    passage_index: suggestion.passage_index.unwrap_or(0.0),
                },
            );
        }
        self.emit_status(state);
        true
    }

    /// Stamps the trace when the first screen has the verse in a frame. The
    /// waits are taken now, so they are for this slide and not a later one.
    fn watch_frame(&self, suggestion: &ScriptureSuggestion, results: &[OverlayDispatchResult]) {
        let Some(trace) = suggestion.correlation_id.clone() else {
            return;
        };
        let mut frames: futures_util::stream::FuturesUnordered<_> = results
            .iter()
            .filter(|r| r.ok)
            .map(|r| self.inner.services.engine.slide_frame(r.output_id.clone()))
            .collect();
        let traces = self.inner.services.traces.clone();
        tokio::spawn(async move {
            while let Some(shown) = futures_util::StreamExt::next(&mut frames).await {
                if shown {
                    return traces.frame_shown(Some(&trace));
                }
            }
        });
    }

    pub async fn present_lyric_slide(
        &self,
        reference: &str,
        text: &str,
        colored: Option<Vec<ColoredLine>>,
        column: Option<LyricColumn>,
        next: Option<ProgramSlideInfo>,
    ) -> Result<(), String> {
        if kairo_domain::js::trim(text).is_empty() {
            return Err("Slide is empty — nothing to push.".into());
        }
        self.operator_took_over().await;
        let _present = self.inner.present.lock().await;
        let content = PushContent {
            reference: reference.into(),
            text: text.into(),
            colored,
            column,
        };
        let results = self
            .dispatch_content(&content, OverlayContentKind::Lyrics)
            .await;
        let mut state = self.inner.state.lock().await;
        self.record_dispatch_health(&mut state, &results);
        // Lyrics replaced the verse: reading on must not bring it back.
        self.end_follow(&mut state);
        if !results.iter().any(|r| r.ok) {
            tracing::warn!(reference, "lyric slide is live but no screen took it");
        }
        if let Some(session) = state.session.as_mut() {
            session.total_presentations += 1.0;
        }
        self.inner
            .services
            .program
            .set_slide(reference.into(), text.into(), next);
        self.emit_status(&state);
        Ok(())
    }

    /// Everything that can be prepared before the safety delay.
    fn prepare_projection(&self, suggestion: &ScriptureSuggestion) -> Option<PushContent> {
        let suggestion = single_verse_suggestion(suggestion);
        let overlay = self.inner.services.settings.overlay();
        let text = format_overlay_verse_text(
            &suggestion.verses,
            overlay.show_verse_numbers,
            Some(overlay.max_verses),
        )?;
        if text.is_empty() {
            return None;
        }
        Some(PushContent {
            // A playlist verse may carry its own reference line.
            reference: kairo_domain::scripture::query::verse_reference_line(
                suggestion.verses.first(),
                &suggestion.reference,
                &suggestion.translation,
                overlay.show_translation,
            ),
            text,
            colored: None,
            column: None,
        })
    }

    async fn dispatch_content(
        &self,
        content: &PushContent,
        kind: OverlayContentKind,
    ) -> Vec<OverlayDispatchResult> {
        let stored = self.inner.services.settings.overlay().outputs;
        let only_monitor = monitor_output(&stored).is_some();
        let outputs = drawn_outputs(stored);
        let results = dispatch_to_outputs(&outputs, kind, |output| {
            let content = content.clone();
            Box::pin(async move { Ok(self.push_rendered(output, kind, content).await) })
        })
        .await;
        // The operator's monitor is not a screen: nothing took the push.
        if only_monitor { Vec::new() } else { results }
    }

    /// The dock's live background under `theme`, per `themeForPush`.
    fn with_live_background(
        &self,
        theme: OverlayTheme,
        force: bool,
        show: &kairo_domain::program::OutputShowFilter,
    ) -> OverlayTheme {
        let media = &self.inner.services.media;
        let live = show.media.then(|| media.live_item()).flatten();
        let force = force || !show.backgrounds;
        let playback = media.live_playback().unwrap_or_default();
        theme_for_push(
            theme,
            show.backgrounds || live.is_some(),
            live.as_ref().map(|i| (i.path.as_str(), i.kind)),
            &playback,
            Some(media.live_cue()),
            force,
        )
    }

    async fn push_rendered(
        &self,
        output: &OverlayOutput,
        kind: OverlayContentKind,
        content: PushContent,
    ) -> Option<String> {
        let engine = &self.inner.services.engine;
        // A missing sink still gets the slide when the engine composes the
        // output, so the monitor previews it; the push counts as not taken.
        let missing = engine.unavailable_reason(output);
        if missing.is_some() && !engine.composes(output) {
            return missing;
        }
        self.inner
            .shown_kinds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(output.id.clone(), kind);
        let theme = self.with_live_background(
            output_theme_for(output, kind),
            kind == OverlayContentKind::Lyrics,
            &output.show,
        );
        let started = std::time::Instant::now();
        let shown = engine
            .show_slide(
                output.id.clone(),
                content.reference.clone(),
                content.text,
                theme,
                content.colored,
                content.column,
            )
            .await;
        let ms = started.elapsed().as_millis();
        tracing::info!(
            output = output.name,
            ?kind,
            reference = content.reference,
            shown,
            ms,
            "pushed"
        );
        if ms > 750 {
            tracing::warn!(output = output.name, ms, "slow push");
        }
        if let Some(reason) = missing {
            return Some(reason);
        }
        if shown {
            return None;
        }
        Some(
            match output.kind {
                kairo_domain::overlay::OverlayOutputKind::Screen => {
                    "Screen window is not available"
                }
                kairo_domain::overlay::OverlayOutputKind::Device => {
                    "Video card surface is not available"
                }
                _ => "NDI sender unavailable",
            }
            .into(),
        )
    }

    /// Redraws the text on the outputs whose saved theme is no longer the one
    /// it was drawn with, so a new look shows at once instead of with the next
    /// slide.
    pub async fn retheme(&self) {
        let _present = self.inner.present.lock().await;
        let engine = &self.inner.services.engine;
        for output in engine.live_targets(None) {
            let kind = self
                .inner
                .shown_kinds
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&output.id)
                .copied();
            let (Some(kind), Some(shown)) = (kind, engine.shown_text(&output.id)) else {
                continue;
            };
            // The engine's routing may not have the new theme yet.
            let outputs = drawn_outputs(self.inner.services.settings.overlay().outputs);
            let Some(output) = outputs.iter().find(|o| o.id == output.id) else {
                continue;
            };
            let theme = self.with_live_background(
                output_theme_for(output, kind),
                kind == OverlayContentKind::Lyrics,
                &output.show,
            );
            if theme != shown.theme {
                engine
                    .show_slide(
                        output.id.clone(),
                        shown.reference,
                        shown.text,
                        theme,
                        shown.colored,
                        shown.column,
                    )
                    .await;
            }
        }
    }

    fn record_dispatch_health(&self, state: &mut State, results: &[OverlayDispatchResult]) {
        let line = dispatch_health(results).output;
        state.update_health(ServiceName::Output, line.status, line.last_error);
    }

    /// A document page on every output that shows documents.
    pub async fn present_document_page(
        &self,
        media_path: &str,
        slide: Option<DocumentSlide>,
    ) -> bool {
        self.operator_took_over().await;
        let _present = self.inner.present.lock().await;
        let engine = &self.inner.services.engine;
        let targets = engine.live_targets(Some(ShowKind::Documents));
        if targets.is_empty() {
            return false;
        }
        let mut any = false;
        for output in &targets {
            // Reuse the current document surface for responsive page turns.
            if engine
                .swap_document_page(output.id.clone(), media_path.into(), slide.clone())
                .await
            {
                any = true;
                continue;
            }
            let mut theme = output_theme_for(output, OverlayContentKind::Scripture);
            theme.background.kind = OverlayBackgroundType::Image;
            theme.background.media_path = Some(media_path.into());
            theme.background.media_fit = Some(MediaFit::Contain);
            theme.background.hue = Some(0.0);
            theme.background.opacity = 1.0;
            theme.background.brightness = Some(1.0);
            theme.background.contrast = Some(1.0);
            theme.background.saturation = Some(1.0);
            any |= engine
                .show_document(output.id.clone(), theme, slide.clone())
                .await;
        }
        if !any {
            return false;
        }
        self.inner.services.media.clear_live_item();
        true
    }

    pub async fn present_live_background(&self) -> bool {
        let _present = self.inner.present.lock().await;
        if self.inner.services.media.live_item().is_none() {
            return false;
        }
        let targets = self
            .inner
            .services
            .engine
            .live_targets(Some(ShowKind::Media));
        if targets.is_empty() {
            return false;
        }
        let mut any = false;
        for output in &targets {
            any |= self.show_live_background_on(output, true).await;
        }
        any
    }

    async fn show_live_background_on(&self, output: &OverlayOutput, swap: bool) -> bool {
        let engine = &self.inner.services.engine;
        let theme = self.with_live_background(
            output_theme_for(output, OverlayContentKind::Scripture),
            true,
            &output.show,
        );
        let swapped = swap
            && engine
                .set_background(output.id.clone(), theme.background.clone())
                .await;
        swapped
            || engine
                .show_slide(
                    output.id.clone(),
                    String::new(),
                    String::new(),
                    theme,
                    None,
                    None,
                )
                .await
    }

    /// The Theme page's "Send test verse": John 3:16 (KJV) through the real routing.
    pub async fn test_overlay(&self) -> bool {
        let sample = crate::suggestion::manual(
            "overlay-test".into(),
            "John 3:16".into(),
            vec![serde_json::from_value(json!({
                "book": "John", "chapter": 3, "verse": 16,
                "text": "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life."
            }))
            .expect("sample verse")],
            "KJV".into(),
            String::new(),
            None,
            None,
        );
        let Some(content) = self.prepare_projection(&sample) else {
            return false;
        };
        let _present = self.inner.present.lock().await;
        self.dispatch_content(&content, OverlayContentKind::Scripture)
            .await
            .iter()
            .any(|r| r.ok)
    }

    /// Clears the text; where nothing was painted, the dock background goes up
    /// instead, or the surface is blanked.
    pub async fn clear_text(&self) -> bool {
        self.operator_took_over().await;
        let _present = self.inner.present.lock().await;
        self.clear_text_locked().await
    }

    /// [`clear_text`](Self::clear_text) with the screens already held.
    async fn clear_text_locked(&self) -> bool {
        self.inner.services.program.clear_current();
        {
            let mut state = self.inner.state.lock().await;
            self.end_follow(&mut state);
            if let Some(detector) = &state.detector {
                detector.set_reading_passage(None);
            }
        }
        let engine = &self.inner.services.engine;
        let surfaces = engine.all_surfaces();
        if surfaces.is_empty() {
            return true;
        }
        let targets = engine.live_targets(Some(ShowKind::Media));
        let live = self.inner.services.media.live_item().is_some();
        for surface in surfaces {
            let target = targets.iter().find(|t| t.id == surface);
            let background = target.filter(|_| live).map(|t| {
                self.with_live_background(
                    output_theme_for(t, OverlayContentKind::Scripture),
                    true,
                    &t.show,
                )
                .background
            });
            if engine.clear_text(surface.clone(), background).await {
                continue;
            }
            match target.filter(|_| live) {
                Some(target) => {
                    self.show_live_background_on(target, false).await;
                }
                None => engine.clear(surface).await,
            }
        }
        true
    }

    /// Blank every screen and feed and reset the live program.
    pub async fn clear_overlay(&self) -> bool {
        self.operator_took_over().await;
        let _present = self.inner.present.lock().await;
        for surface in self.inner.services.engine.all_surfaces() {
            self.inner.services.engine.clear(surface).await;
        }
        self.inner.services.media.clear_live_item();
        self.inner.services.program.clear_program();
        // Blanked: reading on must not bring the verse back.
        self.end_follow(&mut *self.inner.state.lock().await);
        true
    }

    /// The `session-recovery.json` snapshot while running.
    pub async fn recovery_snapshot(&self) -> Option<Value> {
        let state = self.inner.state.lock().await;
        if !state.running {
            return None;
        }
        let session = state.session.as_ref()?;
        Some(json!({
            "session": session,
            "pendingSuggestions": state.pending,
            "transcriptHistory": self.inner.services.stt.history(),
            "config": state.cfg,
        }))
    }

    /// `restoreSession`: needs an active service. Each part of the blob is
    /// validated on its own; an unusable part is skipped.
    pub async fn restore_session(&self, snapshot: &Value) -> Result<(), String> {
        if snapshot.is_null() {
            return Ok(());
        }
        if !self.inner.services.gate.has_active_service() {
            return Err(NO_ACTIVE_SERVICE.into());
        }
        let mut state = self.inner.state.lock().await;
        if state.running {
            self.stop_locked(&mut state);
        }
        state.cfg = snapshot
            .get("config")
            .and_then(|c| serde_json::from_value(c.clone()).ok());
        state.session = snapshot
            .get("session")
            .and_then(|s| serde_json::from_value(s.clone()).ok());
        state.pending.clear();
        if let Some(list) = snapshot.get("pendingSuggestions").and_then(Value::as_array) {
            for raw in list {
                if let Ok(suggestion) = serde_json::from_value::<ScriptureSuggestion>(raw.clone()) {
                    self.inner
                        .services
                        .scripture
                        .receive_suggestion(suggestion.clone());
                    state.put_pending(suggestion);
                }
            }
        }
        if let Some(list) = snapshot.get("transcriptHistory").and_then(Value::as_array) {
            let history = list
                .iter()
                .filter_map(|r| serde_json::from_value(r.clone()).ok())
                .collect();
            self.inner.services.stt.set_history(history);
        }
        state.running = true;
        self.quick().running = true;
        if let Some(cfg) = state.cfg.clone() {
            self.quick().auto_mode = cfg.auto_mode;
            state.update_health(ServiceName::Detector, HealthStatus::Ok, None);
            // Same wiring as a cold start, key or no key.
            self.create_detector(&mut state, &cfg);
            self.configure_stt(&cfg);
            state.start_generation += 1;
            let generation = state.start_generation;
            drop(state);
            let started = self.inner.services.stt.start().await;
            state = self.inner.state.lock().await;
            if state.start_generation != generation {
                // Stopped (or started afresh) while STT connected.
                if !state.starting && started.is_ok() {
                    self.inner.services.stt.stop();
                }
                return Ok(());
            }
            Self::apply_stt_start(&mut state, started);
            self.attach_audio(&mut state);
        }
        self.emit_status(&state);
        tracing::info!(session = ?state.session.as_ref().map(|s| &s.session_id), "session recovery successful");
        Ok(())
    }

    /// Ids of the cards still pending, oldest first.
    pub async fn pending_ids(&self) -> Vec<String> {
        self.inner
            .state
            .lock()
            .await
            .pending
            .iter()
            .map(|s| s.id.clone())
            .collect()
    }

    /// The detector the session runs, for resilience's fallback switch.
    pub async fn detector(&self) -> Option<Arc<dyn Detector>> {
        self.inner.state.lock().await.detector.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_passage_spans_the_detected_range() {
        let verse = |n: f64| -> ScriptureVerse {
            serde_json::from_value(json!({ "book": "John", "chapter": 1, "verse": n, "text": "t" }))
                .unwrap()
        };
        let mut s = crate::suggestion::manual(
            "x".into(),
            "John 1:3".into(),
            vec![verse(3.0)],
            "KJV".into(),
            String::new(),
            None,
            None,
        );
        s.passage_reference = Some("John 1:1-10".into());
        assert_eq!(
            reading_passage_of(&s).map(|p| (p.start, p.end)),
            Some((1.0, 10.0))
        );
        s.passage_reference = Some("John 2:1".into());
        assert_eq!(
            reading_passage_of(&s).map(|p| (p.start, p.end)),
            Some((3.0, 3.0))
        );
        s.verses.clear();
        assert_eq!(reading_passage_of(&s), None);
        assert_eq!(
            parse_passage_range("1 John 3:16–18"),
            Some((3.0, 16.0, 18.0))
        );
        assert_eq!(parse_passage_range("John 3"), None);
    }

    #[test]
    fn cost_per_call_matches_electron() {
        assert!((COST_PER_CALL_USD - 0.00132).abs() < 1e-12);
    }
}

#[cfg(test)]
mod reading_tests {
    use super::reads_next;

    /// As recognised in a sermon: the end of verse 17 was lost.
    #[test]
    fn a_reading_is_followed_past_a_garbled_ending() {
        let v17 =
            "Then went Solomon to Eziongeber, and to Eloth, at the sea side in the land of Edom.";
        let v18 = "And Huram sent him by the hands of his servants ships, and servants that had \
                   knowledge of the sea; and they went with the servants of Solomon to Ophir";
        let v16 = "Now all the work of Solomon was prepared unto the day of the foundation of the \
                   house of the LORD, and until it was finished. So the house of the LORD was perfected.";
        assert!(
            reads_next(
                v17,
                v18,
                "And Eram sent him shapes by the hands of his servants \
                 and servants that had knowledge of the sea"
            )
            .is_some()
        );
        for still in [
            "then Solomon went to Ezekiel Geba and Enna to the Sikos in the land of",
            "it was not only finished, it was completed. every part of it was well ordered",
            "the servants of Solomon were wise men",
        ] {
            assert!(reads_next(v17, v18, still).is_none(), "{still}");
            assert!(reads_next(v16, v17, "So the house of the Lord was completed").is_none());
        }
    }
}
