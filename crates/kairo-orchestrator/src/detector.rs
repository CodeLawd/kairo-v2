//! The live scripture detector, composed from prompt 035–037's parts: the
//! deterministic citation detector, the managed model queue and the regex
//! fallback. From the `ScriptureDetector` facade and
//! `live-detection-wiring.ts`.
//!
//! Transcripts are processed synchronously, in arrival order, on the
//! caller's task. A timer task sleeps until the next chapter fallback or
//! queued model work is due (or until woken by new work) and dispatches it; in fallback mode (offline or the provider refusing)
//! queued work goes through the local regex instead.

use futures_util::future::BoxFuture as ModelFuture;
use kairo_domain::cloud::ManagedRequest;
use kairo_domain::scripture::plan::SermonPlanIndex;
use kairo_domain::settings::ContextSpeech;
use kairo_domain::transcript::{InterimResult, TranscriptResult};
use kairo_scripture::citation::{ExplicitCitation, match_explicit_scriptures};
use kairo_scripture::live_detector::{
    CitationEmission, LiveCitationDetector, LocalEvidence, ReadingKind, ScriptureResolver,
    SpeechAction, TranscriptEvent, TranscriptKind,
};
use kairo_scripture::model_detector::{
    DetectionType, ManagedDetectorTransport, ManagedModelDetector, ModelConfig, ModelError,
    ModelOutcome, ModelQueue, ModelWork,
};
use kairo_scripture::service::QuoteCandidate;
use kairo_scripture::verse_bounds::is_valid_scripture_reference;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};

/// Only an explicit starting cue invites continuous, early advancement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingIntent {
    #[default]
    Citation,
    Read,
    Start,
}

fn reading_intent(text: &str) -> ReadingIntent {
    use std::sync::LazyLock;
    static START: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
        r"(?i)\b(?:(?:start|begin|starting|beginning|commence)(?:\s+(?:my|our|the|to|by))?\s+read(?:ing)?(?:\s+(?:from|at|in|with))?|read(?:ing)?\s+(?:from|starting|beginning)|(?:start|begin|starting|beginning)\s+(?:from|at|with)\s+verse)\b"
    ).unwrap()
    });
    static READ: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\bread(?:ing)?\b").unwrap());
    if START.is_match(text) {
        ReadingIntent::Start
    } else if READ.is_match(text) {
        ReadingIntent::Read
    } else {
        ReadingIntent::Citation
    }
}

/// One detected reference, as the orchestrator handles it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptureReference {
    pub intent: ReadingIntent,
    pub book: String,
    pub chapter: f64,
    pub verse_start: f64,
    pub verse_end: Option<f64>,
    pub confidence: f64,
    pub detection_type: DetectionType,
    pub source_text: String,
    pub stt_received_at: Option<f64>,
    pub detection_started_at: Option<f64>,
    pub transcript_source: Option<TranscriptKind>,
    pub resolver: Option<ScriptureResolver>,
    /// A model result that landed after a newer local detection.
    pub superseded: bool,
    /// General corpus quotations need operator approval.
    pub suggestion_only: bool,
    pub ambiguous: bool,
    pub provisional: bool,
    pub quote_evidence: Option<String>,
    /// Translations named with the reference, in spoken order.
    pub translations: Vec<String>,
    /// Named in a list after another verse: it waits its turn behind it.
    pub joins: bool,
    /// What the preacher wants done with it.
    pub action: SpeechAction,
    /// Names the request in [`DetectorEvent::Withdrawn`]; 0 for quotes.
    pub request: u64,
    /// [`Detector::turn`] when it was heard. Automation acts only on the
    /// current turn.
    pub turn: u64,
}

impl ScriptureReference {
    pub fn from_emission(e: &CitationEmission, epoch_ms: f64, turn: u64) -> Self {
        Self {
            intent: ReadingIntent::Citation,
            joins: e.joins,
            action: e.action,
            request: e.id,
            turn,
            book: e.reference.book.to_owned(),
            chapter: e.reference.chapter,
            verse_start: e.reference.verse_start,
            verse_end: e.reference.verse_end,
            confidence: e.confidence,
            detection_type: e.detection_type,
            source_text: e.reference.source_text.clone(),
            stt_received_at: Some(epoch_ms + e.received_at_ms as f64),
            detection_started_at: Some(epoch_ms + e.emitted_at_ms as f64),
            transcript_source: Some(e.source),
            resolver: Some(e.resolver),
            superseded: e.superseded,
            suggestion_only: false,
            ambiguous: e.ambiguous,
            provisional: false,
            quote_evidence: None,
            translations: e.translations.clone(),
        }
    }

    fn citation(&self) -> Option<ExplicitCitation> {
        Some(ExplicitCitation {
            book: canonical_book(&self.book)?,
            chapter: self.chapter,
            verse_start: self.verse_start,
            verse_end: self.verse_end,
            source_text: self.source_text.clone(),
        })
    }
}

/// The detector's own `&'static` name for a display book name.
fn canonical_book(book: &str) -> Option<&'static str> {
    kairo_scripture::citation::canonical_book(&book.to_lowercase())
}

/// `canAutoPresentScriptureReference`.
pub fn can_auto_present(reference: &ScriptureReference) -> bool {
    reference.action == SpeechAction::Display
        && reference.detection_type != DetectionType::Partial
        && !reference.superseded
        && !reference.suggestion_only
        && !reference.ambiguous
        && !reference.provisional
        && is_valid_scripture_reference(
            &reference.book,
            reference.chapter,
            reference.verse_start,
            reference.verse_end,
        )
}

/// The passage the service is in now, shown or not: playlist progress and
/// spoken steps follow it, and nothing less certain.
pub fn is_confirmed(reference: &ScriptureReference) -> bool {
    can_auto_present(reference) && !reference.ambiguous && !reference.provisional
}

/// A reference spoken in full ("John 3:16") and read by the local parser, or
/// a verse placed in a remembered reading. It goes live at once: the safety
/// delay is for quotes, paraphrases, guesses and resumes two readings fit,
/// where the operator may need to step in.
pub fn presents_at_once(reference: &ScriptureReference) -> bool {
    reference.detection_type == DetectionType::Explicit
        && reference
            .resolver
            .is_none_or(|r| matches!(r, ScriptureResolver::Explicit | ScriptureResolver::Reading))
        && !reference.ambiguous
        && !reference.provisional
}

/// The passage the preacher is reading, so reading it aloud is not a quote.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadingPassage {
    pub book: String,
    pub chapter: f64,
    pub start: f64,
    pub end: f64,
    /// The passage's words, where known, so speech that reads it aloud is
    /// recognised even when quote search ranks only its parallels.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DetectorEvent {
    ChapterNamed(&'static str, f64),
    Detection(Vec<ScriptureReference>),
    /// A provisional general quote was withdrawn; evidence key.
    QuoteRetracted(String),
    /// Requests a correction or a revised final took back.
    Withdrawn(Vec<u64>),
    /// "Not yet": nothing pending may go up by itself.
    StandDown,
    PlanProgress {
        reference: String,
        item_id: String,
    },
    Stats {
        total_calls: u64,
        average_latency_ms: f64,
    },
    Error(String),
    RequestSuccess,
}

/// Where the main reading paused.
#[derive(Clone, Debug, PartialEq)]
pub struct PausedReading {
    pub book: String,
    pub chapter: f64,
    pub verse: f64,
    pub translation: Option<String>,
}

pub trait Detector: Send + Sync {
    fn on_final(&self, result: &TranscriptResult);
    fn on_interim(&self, result: &InterimResult);
    /// Lets the next mention of this verse through the dedup again.
    fn release(&self, book: &str, chapter: f64, verse_start: f64);
    fn set_reading_passage(&self, passage: Option<ReadingPassage>);
    /// This verse went on screen: the reading it belongs to has got here.
    fn note_shown(&self, book: &str, chapter: f64, verse: f64, translation: &str);
    /// Follow-along heard this verse read to its end.
    fn note_read(&self, book: &str, chapter: f64, verse: f64);
    /// Where the main reading paused, while an aside is the newest reading.
    fn paused_reading(&self) -> Option<PausedReading>;
    /// The operator put something else up: speech heard before it may still
    /// be suggested, but not shown by itself.
    fn operator_took_over(&self);
    /// Changes with every takeover and spoken "not yet"; no two detectors
    /// share a turn.
    fn turn(&self) -> u64;
    /// "Don't go to the…" was cut off, so what comes next is not a command.
    fn instruction_open(&self) -> bool;
    /// The current utterance belongs to the instruction parser, not follow-along.
    fn handled_instruction(&self) -> bool;
    /// How far spoken instructions are trusted, and whether the model gets
    /// the readings with unplaced speech. Switched mid-service; work begun
    /// under the old setting goes no further.
    fn set_context(&self, speech: ContextSpeech, requests: bool);
    fn is_general_quote_current(&self, reference: &ScriptureReference) -> bool;
    fn set_fallback_mode(&self, on: bool);
    fn subscribe(&self) -> broadcast::Receiver<DetectorEvent>;
    fn destroy(&self);
}

/// Local Bible data for chapter-quote and plan matching. Synchronous: it
/// runs inside transcript processing.
pub trait LocalEvidenceSource: Send + Sync {
    fn chapter_verses(&self, book: &str, chapter: f64) -> Vec<QuoteCandidate>;
    fn parallel_verses(&self, _chapter: u32, _verse: u32) -> Vec<QuoteCandidate> {
        Vec::new()
    }
    fn quote_candidates(&self, phrase: &str) -> Vec<QuoteCandidate>;
}

pub type PlanIndexProvider = Arc<dyn Fn() -> Option<SermonPlanIndex> + Send + Sync>;

struct SharedTransport(Arc<dyn ManagedDetectorTransport>);

impl ManagedDetectorTransport for SharedTransport {
    fn request(&self, request: ManagedRequest) -> ModelFuture<'_, Result<Value, ModelError>> {
        self.0.request(request)
    }
}

/// The rules not in charge, hearing the same service. Nothing they decide
/// leaves this file.
struct Shadow {
    rules: LiveCitationDetector,
    /// This utterance's decisions, from the rules in charge and from these.
    acted: Vec<String>,
    shadowed: Vec<String>,
}

fn decision(e: &CitationEmission) -> String {
    let r = &e.reference;
    let end = r
        .verse_end
        .map_or_else(String::new, |end| format!("-{end}"));
    let action = if e.displays() || e.action != SpeechAction::Display {
        format!("{:?}", e.action)
    } else {
        "Suggest".into()
    };
    format!("{action} {} {}:{}{end}", r.book, r.chapter, r.verse_start)
}

struct State {
    reading_cue: Option<u64>,
    live: LiveCitationDetector,
    speech: ContextSpeech,
    /// Kept while observing, or while only suggesting.
    shadow: Option<Shadow>,
    /// Utterances the two sets of rules decided differently.
    differences: u64,
    context_requests: bool,
    queue: ModelQueue,
    fallback_mode: bool,
    model_busy: bool,
    destroyed: bool,
    turn: u64,
}

impl State {
    /// Both sets of rules hear what happens around the speech.
    fn each(&mut self, mut tell: impl FnMut(&mut LiveCitationDetector)) {
        tell(&mut self.live);
        if let Some(shadow) = &mut self.shadow {
            tell(&mut shadow.rules);
        }
    }

    /// Lets the shadow hear the event the rules in charge just answered with
    /// `found`: observing logs where it would differ, suggesting leaves to
    /// the operator what only the new rules would show.
    fn compare(
        &mut self,
        found: &mut [CitationEmission],
        ended: bool,
        hear: impl FnOnce(&mut LiveCitationDetector) -> Vec<CitationEmission>,
    ) {
        let Some(shadow) = &mut self.shadow else {
            return;
        };
        let also = hear(&mut shadow.rules);
        let waits = shadow.rules.take_stand_down();
        shadow.rules.take_withdrawn();
        shadow.rules.take_unresolved();
        shadow.rules.take_plan_progress();
        shadow.shadowed.extend(also.iter().map(decision));
        if waits {
            shadow.shadowed.push("Wait".into());
        }
        for emission in found {
            let decided = decision(emission);
            if self.speech == ContextSpeech::Suggest && !shadow.shadowed.contains(&decided) {
                emission.superseded = true;
            }
            shadow.acted.push(decided);
        }
        if ended {
            let acted = std::mem::take(&mut shadow.acted);
            let shadowed = std::mem::take(&mut shadow.shadowed);
            if acted != shadowed {
                self.differences += 1;
                // References and decisions only: speech stays out of the log.
                tracing::info!(
                    target: "scripture",
                    event = "scripture.context.compared",
                    mode = ?self.speech,
                    ?acted,
                    ?shadowed,
                );
            }
        }
    }

    /// What changed about earlier requests, to send before new ones.
    fn notices(&mut self) -> Vec<DetectorEvent> {
        let mut notices = Vec::new();
        if self.live.take_stand_down() {
            self.turn = next_turn();
            notices.push(DetectorEvent::StandDown);
        }
        let withdrawn = self.live.take_withdrawn();
        if !withdrawn.is_empty() {
            notices.push(DetectorEvent::Withdrawn(withdrawn));
        }
        notices
    }
}

fn next_turn() -> u64 {
    static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The production detector.
pub struct LiveDetector {
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<DetectorEvent>,
    evidence: Option<Arc<dyn LocalEvidenceSource>>,
    plan: PlanIndexProvider,
    /// Wall-clock ms at the detector's zero, so emissions map to epoch time.
    epoch_ms: f64,
    started: tokio::time::Instant,
    cancel: watch::Sender<bool>,
    /// Wakes the timer task when work may have become due sooner.
    wake: Arc<tokio::sync::Notify>,
}

use kairo_domain::js::now_ms as now_epoch_ms;

impl LiveDetector {
    /// Spawns the ticker on the current runtime. Without `transport` the model
    /// path is off and only local detection runs.
    pub fn new(
        transport: Option<Arc<dyn ManagedDetectorTransport>>,
        config: ModelConfig,
        evidence: Option<Arc<dyn LocalEvidenceSource>>,
        plan: PlanIndexProvider,
    ) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        let (cancel, cancel_rx) = watch::channel(false);
        let detector = Arc::new(Self {
            state: Arc::new(Mutex::new(State {
                reading_cue: None,
                live: LiveCitationDetector::default(),
                speech: ContextSpeech::default(),
                shadow: None,
                differences: 0,
                context_requests: false,
                queue: ModelQueue::default(),
                fallback_mode: false,
                model_busy: false,
                destroyed: false,
                turn: next_turn(),
            })),
            events,
            evidence,
            plan,
            epoch_ms: now_epoch_ms(),
            started: tokio::time::Instant::now(),
            cancel,
            wake: Arc::new(tokio::sync::Notify::new()),
        });
        let model = transport.map(|t| {
            Arc::new(tokio::sync::Mutex::new(ManagedModelDetector::new(
                SharedTransport(t),
                config,
            )))
        });
        let weak = Arc::downgrade(&detector);
        let (wake, started) = (detector.wake.clone(), detector.started);
        tokio::spawn(async move {
            loop {
                // Registered before the work is checked, so a wake between
                // the check and the wait is not lost.
                let woken = wake.notified();
                let deadline = {
                    let Some(detector) = weak.upgrade() else {
                        return;
                    };
                    if detector.lock().destroyed {
                        return;
                    }
                    detector.tick(model.clone(), cancel_rx.clone());
                    detector.next_due_ms(model.is_some())
                };
                match deadline {
                    Some(due) => tokio::select! {
                        () = tokio::time::sleep_until(started + Duration::from_millis(due)) => {}
                        () = woken => {}
                    },
                    None => woken.await,
                }
            }
        });
        detector
    }

    /// When the timer must next run: a due chapter fallback, or queued work
    /// the model (or the regex fallback) can take.
    fn next_due_ms(&self, has_model: bool) -> Option<u64> {
        let state = self.lock();
        let queued = if !state.fallback_mode && has_model && state.model_busy {
            None
        } else {
            state.queue.next_due_ms()
        };
        match (state.live.next_due_ms(), queued) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn emit(
        &self,
        notices: Vec<DetectorEvent>,
        emissions: Vec<CitationEmission>,
        turn: u64,
        intent: ReadingIntent,
    ) {
        for notice in notices {
            let _ = self.events.send(notice);
        }
        if emissions.is_empty() {
            return;
        }
        let refs = emissions
            .iter()
            .map(|e| {
                let mut r = ScriptureReference::from_emission(e, self.epoch_ms, turn);
                if emissions.len() == 1
                    && !r.joins
                    && r.verse_end.is_none()
                    && is_confirmed(&r)
                    && r.detection_type == DetectionType::Explicit
                {
                    r.intent = intent;
                }
                r
            })
            .collect();
        let _ = self.events.send(DetectorEvent::Detection(refs));
    }

    fn tick(
        &self,
        model: Option<Arc<tokio::sync::Mutex<ManagedModelDetector<SharedTransport>>>>,
        cancel: watch::Receiver<bool>,
    ) {
        let now = self.now();
        let (due, notices, turn, work) = {
            let mut state = self.lock();
            let mut due = state.live.advance_to(now);
            state.compare(&mut due, false, |rules| rules.advance_to(now));
            if !due.is_empty() {
                state.queue.clear();
            }
            let work = if state.fallback_mode || model.is_none() {
                state.queue.take_fallback(now).map(|w| (w, true))
            } else if state.model_busy {
                None
            } else {
                state.queue.take_ready(now).map(|w| (w, false))
            };
            (due, state.notices(), state.turn, work)
        };
        self.emit(notices, due, turn, ReadingIntent::Citation);
        let Some((work, fallback)) = work else { return };
        if fallback {
            let (found, notices, turn) = {
                let mut state = self.lock();
                state.queue.complete();
                let found = state.live.run_regex_fallback(&work, self.now());
                (found, state.notices(), state.turn)
            };
            self.emit(notices, found, turn, ReadingIntent::Citation);
            return;
        }
        let Some(model) = model else { return };
        self.lock().model_busy = true;
        let state = self.state.clone();
        let events = self.events.clone();
        let epoch = self.epoch_ms;
        let started = self.started;
        let wake = self.wake.clone();
        tokio::spawn(async move {
            let mut model = model.lock().await;
            let outcome = model.run(&work, cancel).await;
            let stats = model.stats();
            drop(model);
            let now = started.elapsed().as_millis() as u64;
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            s.model_busy = false;
            s.queue.complete();
            wake.notify_one();
            let _ = events.send(DetectorEvent::Stats {
                total_calls: stats.total_calls,
                average_latency_ms: stats.average_latency_ms() as f64,
            });
            match outcome {
                ModelOutcome::Parsed(detections) => {
                    let found = s.live.publish_model_result(&work, detections, &[], now);
                    let turn = s.turn;
                    drop(s);
                    let _ = events.send(DetectorEvent::RequestSuccess);
                    if !found.is_empty() {
                        let refs = found
                            .iter()
                            .map(|e| ScriptureReference::from_emission(e, epoch, turn))
                            .collect();
                        let _ = events.send(DetectorEvent::Detection(refs));
                    }
                }
                ModelOutcome::Failed(error) => {
                    drop(s);
                    let _ = events.send(DetectorEvent::Error(error.message));
                }
                ModelOutcome::InvalidResponse => {
                    drop(s);
                    let _ = events.send(DetectorEvent::Error(
                        "AI detection returned an unreadable answer".into(),
                    ));
                }
                ModelOutcome::Cancelled => {}
            }
        });
    }

    fn process(
        &self,
        kind: TranscriptKind,
        text: &str,
        epoch: Option<f64>,
        submit_model: bool,
    ) -> (bool, Option<ModelWork>) {
        let now = self.now();
        let plan = (self.plan)();
        let evidence = self.evidence.clone();
        let (found, notices, turn, progress, work, claimed, intent) = {
            let mut state = self.lock();
            if state.destroyed {
                return (false, None);
            }
            let generation_before = state.live.generation();
            let event = TranscriptEvent {
                at_ms: now,
                kind,
                text,
                audio_epoch: epoch.map(|e| e as u64),
            };
            let hear = |rules: &mut LiveCitationDetector| match &evidence {
                Some(source) => {
                    let mut chapter =
                        |book: &str, chapter: f64| source.chapter_verses(book, chapter);
                    let mut quote = |phrase: &str| source.quote_candidates(phrase);
                    rules.process_with_evidence(
                        event,
                        LocalEvidence {
                            parallel: Some(&mut |ch, v| source.parallel_verses(ch, v)),
                            chapter: Some(&mut chapter),
                            quote: Some(&mut quote),
                            plan: plan.as_ref(),
                        },
                    )
                }
                None => rules.process_with_evidence(
                    event,
                    LocalEvidence {
                        parallel: None,
                        chapter: None,
                        quote: None,
                        plan: plan.as_ref(),
                    },
                ),
            };
            let mut found = hear(&mut state.live);
            // Warm the cache without creating reading context or a display event.
            // A revised interim can name a different chapter before the final.
            let warm = if kind == TranscriptKind::Final {
                state.live.pending_chapter()
            } else if found.is_empty()
                && text
                    .split_whitespace()
                    .any(|w| w.eq_ignore_ascii_case("chapter"))
            {
                match_explicit_scriptures(text, false)
                    .last()
                    .filter(|r| r.source_text.contains("chapter"))
                    .filter(|r| is_valid_scripture_reference(r.book, r.chapter, 1., None))
                    .map(|r| (r.book, r.chapter))
            } else {
                None
            };
            if let Some((book, chapter)) = warm {
                let _ = self.events.send(DetectorEvent::ChapterNamed(book, chapter));
            }
            state.compare(&mut found, kind == TranscriptKind::Final, hear);
            if state.live.generation() != generation_before {
                state.queue.clear();
            }
            let progress = state.live.take_plan_progress();
            let mut unresolved = state.live.take_unresolved();
            if state.context_requests
                && let Some(speech) = &mut unresolved
            {
                let mut context = state.live.model_context();
                let alike = evidence.iter().flat_map(|e| e.quote_candidates(text));
                for verse in alike {
                    let name = format!("{} {}:{}", verse.book, verse.chapter, verse.verse);
                    if !context.candidates.contains(&name) {
                        context.candidates.push(name);
                    }
                    if context.candidates.len() == 3 {
                        break;
                    }
                }
                speech.context = Some(context);
            }
            let work = unresolved.map(|transcript| ModelWork {
                transcript,
                generation: state.live.generation(),
            });
            if submit_model && let Some(work) = &work {
                state.queue.submit(work.clone());
            }
            let claimed = state.live.handled_instruction()
                || state.live.generation() != generation_before
                || state.live.next_due_ms().is_some();
            let notices = state.notices();
            // The citation parser strips the words that distinguish a reading
            // from a reference. Use the original speech before emitting it.
            let mut intent = ReadingIntent::Citation;
            if !found.is_empty() || kind == TranscriptKind::Final {
                intent = reading_intent(text);
                if !found.is_empty()
                    && state
                        .reading_cue
                        .is_some_and(|at| now.saturating_sub(at) < 12_000)
                {
                    intent = ReadingIntent::Start;
                }
                if kind == TranscriptKind::Final {
                    let incomplete = state.live.pending_chapter().is_some()
                        || text.split_whitespace().next_back().is_some_and(|last| {
                            ["from", "at", "in", "with", "reading", "read"]
                                .iter()
                                .any(|w| last.trim_end_matches([',', '.']).eq_ignore_ascii_case(w))
                        });
                    state.reading_cue =
                        if found.is_empty() && incomplete && intent == ReadingIntent::Start {
                            Some(now)
                        } else if found.is_empty() && state.live.pending_chapter().is_some() {
                            state.reading_cue
                        } else {
                            None
                        };
                }
            }
            (found, notices, state.turn, progress, work, claimed, intent)
        };
        self.wake.notify_one();
        if let Some((reference, item_id)) = progress {
            let _ = self
                .events
                .send(DetectorEvent::PlanProgress { reference, item_id });
        }
        let claimed = claimed || !found.is_empty();
        self.emit(notices, found, turn, intent);
        (claimed, work)
    }

    /// Run authoritative local paths now, leaving the managed fallback queued
    /// only after the application's general-corpus lookup has had first refusal.
    pub fn final_before_model(&self, result: &TranscriptResult) -> (bool, Option<ModelWork>) {
        self.process(
            TranscriptKind::Final,
            &result.text,
            result.audio_epoch,
            false,
        )
    }

    /// Interim citations are authoritative and bypass the debounced quote pass.
    pub fn interim_before_quote(&self, result: &InterimResult) -> bool {
        self.process(
            TranscriptKind::Interim,
            &result.text,
            result.audio_epoch,
            false,
        )
        .0
    }

    /// The corpus search recognised this verse from its words.
    pub fn note_quoted(&self, reference: &ScriptureReference) {
        let now = self.now();
        if let Some(verse) = reference.citation() {
            self.lock()
                .each(|rules| rules.note_quoted(verse.clone(), now));
        }
    }

    /// Utterances so far that the rules kept in the shadow decided otherwise.
    pub fn differences(&self) -> u64 {
        self.lock().differences
    }

    /// A final search may complete after newer local speech. Such work must
    /// never re-enter the model queue for an obsolete resolution generation.
    pub fn submit_model_work(&self, work: ModelWork) {
        let mut state = self.lock();
        if !state.destroyed && state.live.generation() == work.generation {
            state.queue.submit(work);
            self.wake.notify_one();
        }
    }
}

impl Detector for LiveDetector {
    fn on_final(&self, result: &TranscriptResult) {
        self.process(
            TranscriptKind::Final,
            &result.text,
            result.audio_epoch,
            true,
        );
    }

    fn on_interim(&self, result: &InterimResult) {
        self.process(
            TranscriptKind::Interim,
            &result.text,
            result.audio_epoch,
            true,
        );
    }

    fn release(&self, book: &str, chapter: f64, verse_start: f64) {
        let Some(book) = canonical_book(book) else {
            return;
        };
        let verse = ExplicitCitation::placed(book, chapter, verse_start, None);
        self.lock().each(|rules| rules.release(&verse));
    }

    fn set_reading_passage(&self, passage: Option<ReadingPassage>) {
        let now = self.now();
        let citation = passage.and_then(|p| {
            Some(ExplicitCitation {
                book: canonical_book(&p.book)?,
                chapter: p.chapter,
                verse_start: p.start,
                verse_end: (p.end != p.start).then_some(p.end),
                source_text: String::new(),
            })
        });
        self.lock()
            .each(|rules| rules.set_reading_passage(citation.clone(), now));
        self.wake.notify_one();
    }

    fn note_shown(&self, book: &str, chapter: f64, verse: f64, translation: &str) {
        let Some(book) = canonical_book(book) else {
            return;
        };
        let now = self.now();
        let shown = ExplicitCitation::placed(book, chapter, verse, None);
        self.lock()
            .each(|rules| rules.note_shown(&shown, Some(translation), now));
    }

    fn note_read(&self, book: &str, chapter: f64, verse: f64) {
        let Some(book) = canonical_book(book) else {
            return;
        };
        let now = self.now();
        self.lock()
            .each(|rules| rules.note_read(book, chapter, verse, now));
    }

    fn operator_took_over(&self) {
        let mut state = self.lock();
        state.reading_cue = None;
        state.each(LiveCitationDetector::operator_took_over);
        state.queue.clear();
        state.turn = next_turn();
    }

    fn turn(&self) -> u64 {
        self.lock().turn
    }

    fn handled_instruction(&self) -> bool {
        self.lock().live.handled_instruction()
    }

    fn instruction_open(&self) -> bool {
        let now = self.now();
        self.lock().live.instruction_open(now)
    }

    fn set_context(&self, speech: ContextSpeech, requests: bool) {
        let mut state = self.lock();
        if (state.speech, state.context_requests) == (speech, requests) {
            return;
        }
        (state.speech, state.context_requests) = (speech, requests);
        state.live.drop_model_work();
        state.queue.clear();
        state.turn = next_turn();
        state
            .live
            .set_context_aware(matches!(speech, ContextSpeech::Suggest | ContextSpeech::On));
        state.shadow =
            matches!(speech, ContextSpeech::Observe | ContextSpeech::Suggest).then(|| {
                let mut rules = state.live.clone();
                rules.set_context_aware(speech == ContextSpeech::Observe);
                Shadow {
                    rules,
                    acted: Vec::new(),
                    shadowed: Vec::new(),
                }
            });
    }

    fn paused_reading(&self) -> Option<PausedReading> {
        let state = self.lock();
        let memory = state.live.memory();
        if memory.newest()?.kind != ReadingKind::Aside {
            return None;
        }
        let main = memory.newest_main()?;
        Some(PausedReading {
            book: main.book.to_owned(),
            chapter: main.chapter,
            verse: main.resume_verse(),
            translation: main.translation.clone(),
        })
    }

    /// General-corpus quotes are not produced by this composition, so any
    /// reference it emitted is current.
    fn is_general_quote_current(&self, reference: &ScriptureReference) -> bool {
        reference.citation().is_some() || !reference.suggestion_only
    }

    fn set_fallback_mode(&self, on: bool) {
        self.lock().fallback_mode = on;
        self.wake.notify_one();
    }

    fn subscribe(&self) -> broadcast::Receiver<DetectorEvent> {
        self.events.subscribe()
    }

    fn destroy(&self) {
        let _ = self.cancel.send(true);
        let mut state = self.lock();
        state.destroyed = true;
        state.queue.clear();
        self.wake.notify_one();
    }
}
