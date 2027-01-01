//! Deterministic citation handling on an injected millisecond clock.

use std::sync::LazyLock;

use kairo_domain::{
    js::{is_whitespace, string_to_number},
    scripture::{
        plan::{DEFAULT_MIN_COVERAGE, SermonPlanIndex, match_plan_quote},
        spoken_translations::find_spoken_translations,
    },
};
use regex::Regex;

use crate::{
    citation::{
        ExplicitCitation, bare_book, canonical_book, corrupted_normalized, match_normalized,
        named_citation, normalize, opening_correction,
    },
    model_detector::{DetectionType, ModelContext, ModelDetection, ModelWork},
    quote_recovery::{
        ChapterVerseTokens, match_chapter_quote, recover_damaged_quote, tokenize_chapter,
    },
    scripture_signal::sounds_like_scripture,
    service::QuoteCandidate,
    speech_intent::{self, Clause, Intent},
    verse_bounds::is_valid_scripture_reference,
};

macro_rules! rule {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| {
            let pattern = $pattern.replace(
                r"\s",
                r"(?u:[\x09-\x0D\x20\u{00A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}])",
            );
            Regex::new(&format!("(?-u:{pattern})")).expect("valid live citation rule")
        });
    };
}

rule!(VERSE_WORD, r"\bverses?\b");
rule!(
    VERSE_SIGNAL,
    r"\bverses?\b|:\s*\d+|\b\d+(?:\s|,)+\d+(?:\s*(?:-|to|thru|through|and)\s*\d+)?\b"
);
rule!(
    VERSE_FIRST,
    r"\bverses?\s+(\d+(?:\s*(?:-|to|through|thru|and)\s*\d+)?)\s+(?:of|in|from)\s+(?:the\s+)?chapter\s+(\d+)\b"
);
rule!(CHAPTER, r"\bchapter\s+\d+\b");
rule!(VERSE, r"\bverses?\s+\d+\b");
rule!(RANGE_LEAD, r"^(?:to|through|thru|and|-)\s*");
rule!(CONTINUATION, r"^(?:to|through|thru|and|-)\s*\d+\b");
// "and 10" or "and then I'll read 9", once a whole range was cited.
rule!(
    ADDED_VERSE,
    r"(?i)^(?:and|also|plus)\s+(?:then\s+)?(?:(?:i(?u:['’])ll|i\s+will|we(?u:['’])ll|we\s+will|let(?u:['’])s)\s+(?:read|do)\s+)?(?:verses?\s+)?(\d+)\b"
);
rule!(NUMBER_PAIR, r"^\d{1,3}\s*[:,]\s*\d{1,3}\b");
rule!(
    CORRECTED_TAIL,
    r"(?i)\b(?:sorry|i mean|rather|correction|make that)\b(?u:.*)\d+[.,!? ]*$"
);
rule!(VERSE_TAIL, r"\bverses? +\d+(?: +\d+|,? +verse)?[.,!? ]*$");
rule!(
    REPORTED_CALL,
    r"\b(?:said|says|written|reads?) +(?:in|from) +$"
);
rule!(NUMBER_FIRST, r"^\d+\b");
rule!(
    BARE_FRAGMENT,
    r"^\d+(?:\s*(?:-|to|thru|through|and|,)\s*\d+|\s+\d+)*[.,;!?]?(?:\s+(?:it reads|it says|says|and i quote)\b(?u:.*))?$"
);
rule!(
    RANGE,
    r"^(?:(?u:.*?)\bverses?\s+)?(\d+)(?:(?:\s*(?:-|to|thru|through|and)\s*|\s+)(\d+))?\b"
);
rule!(
    LIST,
    r"^(?:(?u:.*?)\bverses?\s+)?(\d+(?:(?:,\s*(?:and\s+)?|\s+and\s+)\d+)+)"
);
rule!(DIGITS, r"\d+");
// "…with me to second" ended the last phrase; "Chronicles chapter 8" begins this one.
rule!(
    BOOK_ORDINAL,
    r"(?i)\b(first|second|third|1st|2nd|3rd|[123])[.,]?$"
);
rule!(
    NUMBERED_BOOK,
    r"(?i)^(?:samuel|kings|chronicles|corinthians|thessalonians|timothy|peter)\b"
);
rule!(
    REPEAT_VERSE,
    r"^(?:please +)?(?:(?:show|give|read|put up)(?: +(?:me|us))? +)?verses? +(?:number +)?[0-9]+(?: +to +[0-9]+)? +again[.!?, ]*$"
);
rule!(
    RANGE_STEP,
    r"^(?:(?:now|let me(?: start from)?)[, ]+)?verses? +(?:number +)?[0-9]+(?: +to +[0-9]+)?[.!?, ]*$"
);
rule!(
    DIRECT_RETURN,
    r"^(?:look(?: at)?|show(?: me| us)?|give(?: me| us)?|read|let me(?: start from)?) +verses? +[0-9]+(?: +to +[0-9]+)?[.,!? ]*$"
);
rule!(
    NAMED_REQUEST,
    r"\b(?:give (?:me|us)|show|put up|bring up|look at|go to|turn to|open to|read|display)\b"
);
rule!(
    CALL_LEAD,
    r"^(?:(?:okay|ok|so|and|now|then|please|again|alright)[, ]+)*$"
);
rule!(NEXT_VERSE, r"\b(?:next|following)\s+verse\b");
rule!(
    TO_END,
    r"\bverses?\s+(\d+)\s+((?:to|through|until)\s+the\s+end(?:\s+of\s+(?:the|this)\s+chapter)?)[,.!?;]*$"
);
rule!(RANGE_PENDING, r"\b(?:and|to|through|thru)\s*[,.;]?\s*$");
rule!(DISAMBIGUATED, r"\bverses?\b|:|-|\b(?:to|thru|through)\b");
rule!(CHAPTER_WORD, r"\bchapter\b");
rule!(CITATION_END, r"^\s*(?:[.,;:!?]|$)");
rule!(
    CITATION_LEAD,
    r"\b(?:in|to|into|from|read|open|turn|at|of|see)\s+(?:the\s+(?:book|gospel|epistle|letter)\s+of\s+)?$"
);
rule!(
    RESUME,
    r"\b(?:continue|continuing|carry\s+on|keep\s+going|go\s+on|go\s+back|going\s+back|come\s+back|coming\s+back|back\s+(?:to|in)|return(?:ing)?\s+to|pick\s+(?:it\s+|that\s+)?up|resume|where\s+we\s+(?:stopped|left\s+off)|our\s+(?:reading|text))\b"
);
rule!(
    READING_HINT,
    r"\b(?:where\s+we\s+(?:left\s+off|stopped)|our\s+(?:reading|text|passage)|the\s+(?:gospel|epistle|letter|passage|text|reading|chapter))\b"
);
rule!(
    INTRODUCED,
    r"\b(?:turn|turning|let's\s+read|let\s+us\s+read|we\s+are\s+reading|we're\s+reading|read(?:ing)?\s+(?:from|in)|our\s+(?:text|reading|scripture)|open\s+(?:your\s+bibles?\s+)?to)\b"
);
rule!(
    BOOK_LEAD,
    r"\b(?:back\s+(?:in|to)|return(?:ing)?\s+to|in|to)\s+(?:the\s+(?:book|gospel|epistle|letter)\s+of\s+)?((?:[1-3]\s)?[a-z]+(?:\s+of\s+solomon)?)\b"
);
// Whole phrases, so narration ("let's continue in prayer") stays narration.
// "Pick it from seven", once a chapter was named.
rule!(
    FROM_NUMBER,
    r"^(?:(?:so|and|now|okay|then|please)(?:,|\s)+)*(?:(?:let's|let\s+us|we'll)\s+)?(?:pick|take|start|begin|read|continue)(?:\s+(?:it|that|reading))?(?:\s+up)?\s+from\s+(\d+(?:\s*(?:-|to|through|thru|and)\s*\d+)?)[.,!?]*$"
);
rule!(
    LAST_VERSE,
    r"\b(?:the\s+)?last\s+verse\s+(?:of|in)\s+(?:(?:the|this|that)\s+chapter\b|(?:the\s+book\s+of\s+)?((?:[1-3]\s)?[a-z]+(?:\s+of\s+solomon)?)\b(?:\s+(?:chapter\s+)?(\d+)\b)?)"
);
rule!(
    CHAPTER_AND_VERSE,
    r"^(?:chapter\s+)?(\d+)(?:\s*:\s*|\s*,?\s+(?:verse\s+)?)(\d+)[.,!?]*$"
);
const LEAD: &str = r"^(?:(?:okay|ok|alright|all\s+right|so|and|now|then|right|please|well)\s+)*(?:(?:let's|let\s+us|we'll|we\s+will|we're\s+going\s+to|we\s+are\s+going\s+to)\s+)?";
/// "Let's go to the verse I mentioned": the deferred one.
static DEFERRED_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"{LEAD}(?:(?:go|come|turn|get|look|return)\s+(?:back\s+)?(?:to|at)|read)\s+(?:the|that)\s+(?:verse|scripture|passage|one)\s+(?:i|we)\s+(?:said|mentioned|promised|talked\s+about|spoke\s+about)(?:\s+.*)?$"
    ))
    .expect("valid resume rule")
});
static RESUME_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"{LEAD}(?:(?:(?:continue|carry\s+on|keep\s+going|go\s+on|pick\s+up|resume|get\s+back\s+to|go\s+back\s+to|come\s+back\s+to|return\s+to|back\s+to)(?:\s+(?:with|in|on))?\s+(?:our|the|that)\s+(?:reading|text|passage|scripture))|(?:(?:continue|carry\s+on|pick\s+(?:it\s+|things\s+)?up|go\s+back|start)\s+(?:from\s+)?where\s+we\s+(?:left\s+off|stopped))|(?:(?:go|come|get)\s+)?back\s+to\s+where\s+we\s+(?:left\s+off|stopped|were)|(?:continue|resume)\s+reading)(?:\s+please)?$"
    ))
    .expect("valid resume rule")
});
static RESUME_BOOK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"{LEAD}(?:(?:go|turn|get|come|going|coming)\s+)?(?:back\s+(?:to|in(?:to)?)|return(?:ing)?\s+to)\s+(?:where\s+we\s+(?:left\s+off|stopped|were)\s+in\s+)?(?:the\s+(?:book|gospel|epistle|letter)\s+of\s+)?(.+?)(?:\s+please)?$"
    ))
    .expect("valid resume rule")
});

pub use crate::reading_memory::ReadingKind;
use crate::reading_memory::{Reading, ReadingMemory};
pub use crate::speech_intent::SpeechAction;

/// How long a fragment waits for the rest of its request.
const FRAGMENT_MS: u64 = 12_000;
/// Adjacent finals can echo the same citation at a transcript boundary.
const CITATION_ECHO_MS: u64 = 3_000;
/// How long after a verse is quoted "the next verse" can mean the one after it.
const QUOTED_MS: u64 = 30_000;
/// How long "put it up now" can still mean the verse held back.
const HELD_MS: u64 = 120_000;

/// How long a passage read aloud keeps its words from counting as a quote.
const READ_ALOUD_MS: u64 = 15 * 60_000;
pub use kairo_domain::scripture_trace::{ScriptureResolver, TranscriptSource as TranscriptKind};

#[derive(Clone, Copy, Debug)]
pub struct TranscriptEvent<'a> {
    pub at_ms: u64,
    pub kind: TranscriptKind,
    pub text: &'a str,
    pub audio_epoch: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CitationEmission {
    /// Names this request, so a later revision can withdraw it.
    pub id: u64,
    pub action: SpeechAction,
    pub reference: ExplicitCitation,
    pub translations: Vec<String>,
    pub resolver: ScriptureResolver,
    pub confidence: f64,
    pub detection_type: DetectionType,
    pub superseded: bool,
    /// Another reading fitted a resume as well: wait for the operator.
    pub ambiguous: bool,
    /// Named in a list after another verse ("16, 17 and 18", "and then 9"):
    /// it waits its turn behind that one.
    pub joins: bool,
    pub source: TranscriptKind,
    pub received_at_ms: u64,
    pub emitted_at_ms: u64,
}

impl CitationEmission {
    /// A reference heard in full by the local rules.
    fn heard(reference: ExplicitCitation, source: TranscriptKind, now: u64) -> Self {
        Self {
            id: 0,
            action: SpeechAction::Display,
            reference,
            translations: Vec::new(),
            resolver: ScriptureResolver::Explicit,
            confidence: 0.9,
            detection_type: DetectionType::Explicit,
            superseded: false,
            ambiguous: false,
            joins: false,
            source,
            received_at_ms: now,
            emitted_at_ms: now,
        }
    }

    /// A request to show the verse, not a suggestion or a note about it.
    pub fn displays(&self) -> bool {
        self.action == SpeechAction::Display
            && self.detection_type != DetectionType::Partial
            && !self.superseded
    }
}

/// A verse kept back, or to come to later.
#[derive(Clone)]
struct Kept {
    id: u64,
    reference: ExplicitCitation,
    translations: Vec<String>,
    at: u64,
}

impl Kept {
    fn of(emission: &CitationEmission, at: u64) -> Self {
        Self {
            id: emission.id,
            reference: emission.reference.clone(),
            translations: emission.translations.clone(),
            at,
        }
    }
}

/// Where a verse or a resume without its chapter was placed.
struct Recalled {
    reference: ExplicitCitation,
    ambiguous: bool,
    /// The translation a resumed reading was in.
    translation: Option<String>,
}

#[derive(Clone)]
struct Context {
    book: &'static str,
    chapter: f64,
    updated: u64,
    awaiting_verse: bool,
    verse_start: Option<f64>,
    awaiting_range_end: bool,
    /// The last citation was a whole range (or a verse added after one), so
    /// "and 10" adds a verse instead of ending a range.
    range_closed: bool,
    quote_text: String,
    quote_verses: Option<Vec<ChapterVerseTokens>>,
}

impl Context {
    /// Book and chapter just heard, waiting for a verse.
    fn at(book: &'static str, chapter: f64, now: u64) -> Self {
        Self {
            book,
            chapter,
            updated: now,
            awaiting_verse: true,
            verse_start: None,
            awaiting_range_end: false,
            range_closed: false,
            quote_text: String::new(),
            quote_verses: None,
        }
    }
}

#[derive(Clone)]
struct Cached {
    reference: ExplicitCitation,
    translations: Vec<String>,
    expires: u64,
    released: bool,
    /// Waits behind another verse, so naming it alone asks for it now.
    queued: bool,
}

type ChapterSource<'a> = dyn FnMut(&str, f64) -> Vec<QuoteCandidate> + 'a;
type QuoteSource<'a> = dyn FnMut(&str) -> Vec<QuoteCandidate> + 'a;

/// Local data made available by the scripture service for one transcript event.
#[derive(Default)]
pub struct LocalEvidence<'a> {
    pub parallel: Option<&'a mut crate::book_recovery::ParallelSource<'a>>,
    pub chapter: Option<&'a mut ChapterSource<'a>>,
    pub quote: Option<&'a mut QuoteSource<'a>>,
    pub plan: Option<&'a SermonPlanIndex>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnresolvedTranscript {
    pub text: String,
    pub received_at_ms: u64,
    /// A resume no rule placed; `text` lists the service's readings.
    pub resume: bool,
    /// Sends a version 2 request, with what the speech may refer to.
    pub context: Option<ModelContext>,
}

#[derive(Clone)]
pub struct LiveCitationDetector {
    context: Option<Context>,
    pending_book: Option<(&'static str, u64)>,
    passage: Option<(&'static str, Option<f64>)>,
    fallback: Option<CitationEmission>,
    cache: Vec<Cached>,
    cache_window_ms: u64,
    last: Option<CitationEmission>,
    book_check: Option<crate::book_recovery::BookCheck>,
    recent_finals: String,
    recent_at: u64,
    last_interim: String,
    spoken_translations: Vec<String>,
    /// Distinguish the first event from a provider that omits epochs.
    audio_epoch: Option<Option<u64>>,
    recovery_text: String,
    recovery_at: u64,
    plan_text: String,
    plan_at: u64,
    unresolved: Option<UnresolvedTranscript>,
    plan_progress: Option<(String, String)>,
    generation: u64,
    memory: ReadingMemory,
    /// The utterance being processed introduced its passage as a reading.
    introduced: bool,
    /// Off: no instructions, corrections or withdrawals, only references.
    context_aware: bool,
    handled_instruction: bool,
    next_id: u64,
    held: Option<Kept>,
    /// Kept for an explicit return only.
    deferred: Option<Kept>,
    /// The verse last recognised from its words, and when.
    quoted: Option<(ExplicitCitation, u64)>,
    /// "Don't put…" broke off here: the verse it names is still to come.
    unfinished_hold: Option<u64>,
    /// It broke off before even its verb.
    only_dont: bool,
    /// References of the utterance being spoken, until its final confirms
    /// them, and whether each began a reading.
    tentative: Vec<(u64, ExplicitCitation, bool)>,
    /// Every reference asked for by the event being processed.
    asked: Vec<ExplicitCitation>,
    /// The last request of an earlier utterance: what "sorry, 17" corrects.
    correctable: Option<u64>,
    /// The operator put something else up since the last request.
    moved_on: bool,
    withdrawn: Vec<u64>,
    stand_down: bool,
}

impl Default for LiveCitationDetector {
    fn default() -> Self {
        Self::new(5 * 60_000)
    }
}

impl LiveCitationDetector {
    pub fn new(cache_window_ms: u64) -> Self {
        Self {
            context: None,
            pending_book: None,
            passage: None,
            fallback: None,
            cache: Vec::new(),
            cache_window_ms,
            last: None,
            book_check: None,
            recent_finals: String::new(),
            recent_at: 0,
            last_interim: String::new(),
            spoken_translations: Vec::new(),
            audio_epoch: None,
            recovery_text: String::new(),
            recovery_at: 0,
            plan_text: String::new(),
            plan_at: 0,
            unresolved: None,
            plan_progress: None,
            generation: 0,
            memory: ReadingMemory::default(),
            introduced: false,
            context_aware: true,
            handled_instruction: false,
            next_id: 0,
            held: None,
            deferred: None,
            quoted: None,
            unfinished_hold: None,
            only_dont: false,
            tentative: Vec::new(),
            asked: Vec::new(),
            correctable: None,
            moved_on: false,
            withdrawn: Vec::new(),
            stand_down: false,
        }
    }

    /// Shares the local dedup cache and reading suppression with the async model.
    /// Newer local citations leave delayed model results eligible for review only.
    pub fn publish_model_result(
        &mut self,
        work: &ModelWork,
        detections: Vec<ModelDetection>,
        quote_evidence: &[QuoteCandidate],
        now: u64,
    ) -> Vec<CitationEmission> {
        let superseded = work.generation != self.generation;
        let mut out = Vec::new();
        for detection in detections {
            if let Some(action) = detection.action {
                self.publish_understood(work, detection, action, now, &mut out);
                continue;
            }
            let reference = detection.reference;
            // A resume may only land in a passage this service has read.
            let credible = if work.transcript.resume {
                !superseded
                    && out.is_empty()
                    && self
                        .memory
                        .readings()
                        .iter()
                        .any(|r| r.book == reference.book && r.chapter == reference.chapter)
            } else {
                match detection.detection_type {
                    DetectionType::Explicit => {
                        VERSE_SIGNAL.is_match(&reference.source_text.to_ascii_lowercase())
                    }
                    DetectionType::Partial => {
                        !superseded
                            && VERSE_SIGNAL.is_match(&reference.source_text.to_ascii_lowercase())
                    }
                    DetectionType::Quote => quote_evidence.iter().any(|quote| {
                        quote.book == reference.book
                            && quote.chapter == reference.chapter
                            && (reference.verse_start
                                ..=reference.verse_end.unwrap_or(reference.verse_start))
                                .contains(&quote.verse)
                    }),
                    DetectionType::Paraphrase => false,
                }
            };
            if credible {
                self.publish_as(
                    CitationEmission {
                        resolver: ScriptureResolver::Ai,
                        confidence: detection.confidence,
                        detection_type: detection.detection_type,
                        superseded,
                        received_at_ms: work.transcript.received_at_ms,
                        ..CitationEmission::heard(reference, TranscriptKind::Final, now)
                    },
                    &mut out,
                    work.transcript.resume,
                );
            }
        }
        out
    }

    /// A version 2 answer. A late one is dropped, and only a reference whose
    /// numbers were spoken, or that returns to a reading, may go up without
    /// the operator.
    fn publish_understood(
        &mut self,
        work: &ModelWork,
        detection: ModelDetection,
        action: SpeechAction,
        now: u64,
        out: &mut Vec<CitationEmission>,
    ) {
        let reference = detection.reference;
        // What a resume adds for version 1 was not spoken.
        let speech = work.transcript.text.split("\n\n").next().unwrap_or("");
        let (words, speech) = (plain_words(&reference.source_text), plain_words(speech));
        if work.generation != self.generation || words.trim().is_empty() || !speech.contains(&words)
        {
            return;
        }
        // A recalled chapter is only evidence for a relative verse request.
        // Ordinary numbers and a different spoken book must not inherit it.
        let resume = work.transcript.resume
            && reference.verse_end.is_none()
            && self
                .memory
                .of_chapter(reference.book, reference.chapter)
                .is_some_and(|reading| reading.resume_verse() == reference.verse_start);
        let citations = match_normalized(&normalize(&reference.source_text), false);
        let explicit = citations.iter().any(|r| {
            same_chapter(r, &reference)
                && r.verse_start == reference.verse_start
                && r.verse_end == reference.verse_end
                && VERSE_SIGNAL.is_match(&r.source_text)
        });
        let relative = citations.is_empty()
            && self
                .memory
                .newest()
                .is_some_and(|r| r.book == reference.book && r.chapter == reference.chapter)
            && words.contains(&format!(" verse {} ", reference.verse_start))
            && reference.verse_end.is_none()
            && speech
                .split_whitespace()
                .filter(|w| w.parse::<u32>().is_ok())
                .count()
                == 1
            && !speech
                .split_whitespace()
                .filter_map(canonical_book)
                .any(|book| book != reference.book);
        let on_purpose = explicit || relative || (resume && citations.is_empty());
        let trusted = detection.detection_type == DetectionType::Explicit && on_purpose;
        self.publish_as(
            CitationEmission {
                action,
                resolver: ScriptureResolver::Ai,
                confidence: detection.confidence,
                detection_type: detection.detection_type,
                superseded: !trusted,
                received_at_ms: work.transcript.received_at_ms,
                ..CitationEmission::heard(reference, TranscriptKind::Final, now)
            },
            out,
            // Explicitly named verses are not echoes of the current reading.
            on_purpose,
        );
    }

    /// What the next words may lean on, as references only.
    pub fn model_context(&self) -> ModelContext {
        let name = |r: &ExplicitCitation| {
            let end = r
                .verse_end
                .map_or_else(String::new, |end| format!("-{end}"));
            format!("{} {}:{}{end}", r.book, r.chapter, r.verse_start)
        };
        let mut readings = self.memory.readings().iter().map(|r| {
            format!(
                "{} {}:{}-{}, at verse {}",
                r.book, r.chapter, r.start, r.end, r.last_shown
            )
        });
        ModelContext {
            active: readings.next(),
            recent: readings.take(5).collect(),
            pending: if let Some(held) = &self.held {
                Some(format!("held back: {}", name(&held.reference)))
            } else if let Some(context) = self.context.as_ref().filter(|c| c.awaiting_verse) {
                Some(format!(
                    "naming {} {}, verse not heard",
                    context.book, context.chapter
                ))
            } else if let Some((book, _)) = self.pending_book {
                Some(format!("naming {book}, chapter not heard"))
            } else {
                self.deferred
                    .as_ref()
                    .map(|later| format!("put off: {}", name(&later.reference)))
            },
            candidates: Vec::new(),
        }
    }

    /// Answers to speech sent before now are late.
    pub fn drop_model_work(&mut self) {
        self.supersede_model();
        self.unresolved = None;
    }

    pub fn run_regex_fallback(&mut self, work: &ModelWork, now: u64) -> Vec<CitationEmission> {
        if work.generation != self.generation {
            return Vec::new();
        }
        let mut out = Vec::new();
        for reference in match_normalized(&normalize(&work.transcript.text), false) {
            self.publish(
                CitationEmission {
                    received_at_ms: work.transcript.received_at_ms,
                    ..CitationEmission::heard(reference, TranscriptKind::Final, now)
                },
                &mut out,
            );
        }
        out
    }

    pub fn take_unresolved(&mut self) -> Option<UnresolvedTranscript> {
        self.unresolved.take()
    }

    pub fn take_plan_progress(&mut self) -> Option<(String, String)> {
        self.plan_progress.take()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The passage on screen joins the readings, so reading it aloud is not
    /// taken for a quote. Clearing the screen leaves it remembered.
    pub fn set_reading_passage(&mut self, passage: Option<ExplicitCitation>, at_ms: u64) {
        if let Some(passage) = passage {
            self.memory.cite(&passage, false, at_ms);
        }
    }

    /// The service's readings, newest first.
    pub fn memory(&self) -> &ReadingMemory {
        &self.memory
    }

    /// This verse went on screen.
    pub fn note_shown(
        &mut self,
        reference: &ExplicitCitation,
        translation: Option<&str>,
        at_ms: u64,
    ) {
        // Reading on in the same chapter leaves a held verse waiting.
        if self
            .memory
            .newest()
            .is_none_or(|r| r.book != reference.book || r.chapter != reference.chapter)
        {
            self.held = None;
        }
        if self
            .last
            .as_ref()
            .is_some_and(|last| overlaps(&last.reference, reference))
        {
            self.moved_on = false;
        }
        self.tentative.retain(|(_, r, _)| !overlaps(r, reference));
        for cached in &mut self.cache {
            cached.queued &= !overlaps(&cached.reference, reference);
        }
        self.memory.shown(reference, translation, at_ms);
    }

    /// The preacher quoted this verse, shown or not.
    pub fn note_quoted(&mut self, verse: ExplicitCitation, at_ms: u64) {
        self.quoted = Some((verse, at_ms));
    }

    /// The operator put something up or cleared the screen: whatever was
    /// still on its way gives way to it.
    pub fn operator_took_over(&mut self) {
        self.book_check = None;
        self.supersede_model();
        self.forget_instructions();
        self.fallback = None;
        self.moved_on = true;
    }

    fn forget_instructions(&mut self) {
        self.held = None;
        self.unfinished_hold = None;
        self.tentative.clear();
    }

    pub fn set_context_aware(&mut self, on: bool) {
        if self.context_aware != on {
            self.context_aware = on;
            self.forget_instructions();
            self.deferred = None;
        }
    }

    /// The last transcript was an instruction, even if it emitted no card.
    pub fn handled_instruction(&self) -> bool {
        self.handled_instruction
    }

    /// "Don't put…" is waiting for the rest, so what follows is not a command.
    pub fn instruction_open(&self, now: u64) -> bool {
        self.unfinished_hold
            .is_some_and(|at| now.saturating_sub(at) <= FRAGMENT_MS)
    }

    /// Requests a correction, a revised final or a release took back.
    pub fn take_withdrawn(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.withdrawn)
    }

    /// The preacher asked to wait: nothing pending may go up.
    pub fn take_stand_down(&mut self) -> bool {
        std::mem::take(&mut self.stand_down)
    }

    /// Follow-along heard this verse read to its end.
    pub fn note_read(&mut self, book: &'static str, chapter: f64, verse: f64, at_ms: u64) {
        self.memory.read(book, chapter, verse, at_ms);
    }

    fn supersede_model(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.plan_text.clear();
        self.plan_at = 0;
    }

    fn settle(&mut self) {
        self.recovery_text.clear();
        self.recent_finals.clear();
    }

    pub fn release(&mut self, reference: &ExplicitCitation) {
        for cached in &mut self.cache {
            if overlaps(&cached.reference, reference) {
                cached.released = true;
            }
        }
    }

    /// A chapter named without its verse yet. Safe to warm, never to display.
    pub fn pending_chapter(&self) -> Option<(&'static str, f64)> {
        self.fallback
            .as_ref()
            .map(|c| (c.reference.book, c.reference.chapter))
    }

    /// When the pending chapter fallback is due, if one is waiting.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.fallback.as_ref().map(|pending| pending.emitted_at_ms)
    }

    /// Fires a due chapter fallback at its scheduled time.
    pub fn advance_to(&mut self, now: u64) -> Vec<CitationEmission> {
        let mut out = Vec::new();
        if self
            .fallback
            .as_ref()
            .is_some_and(|pending| pending.emitted_at_ms <= now)
        {
            let pending = self.fallback.take().expect("due fallback");
            self.supersede_model();
            self.publish(pending, &mut out);
        }
        out
    }

    pub fn process(&mut self, event: TranscriptEvent<'_>) -> Vec<CitationEmission> {
        self.process_with_evidence(event, LocalEvidence::default())
    }

    pub fn process_with_evidence(
        &mut self,
        event: TranscriptEvent<'_>,
        mut evidence: LocalEvidence<'_>,
    ) -> Vec<CitationEmission> {
        let last_word = event.kind == TranscriptKind::Final;
        self.asked.clear();
        let parallel = evidence.parallel.take();
        let mut out = self.resolve(event, evidence);
        if last_word {
            self.settle_tentative();
            self.correctable = self.last.as_ref().map(|last| last.id);
            if self.handled_instruction || !self.context_aware || parallel.is_none() {
                self.book_check = None;
            } else if let Some(lookup) = parallel
                && let Some(reference) = crate::book_recovery::check_reading(
                    &mut self.book_check,
                    event.text,
                    event.at_ms,
                    &self.asked,
                    lookup,
                )
                && !self
                    .last
                    .as_ref()
                    .is_some_and(|last| contains(&last.reference, &reference))
            {
                // An alternative is for the operator only. Never publish it
                // into the display cache, reading memory or follow-up context.
                self.next_id += 1;
                out.push(CitationEmission {
                    id: self.next_id,
                    detection_type: DetectionType::Partial,
                    resolver: ScriptureResolver::QuotationLocal,
                    ambiguous: true,
                    confidence: 0.5,
                    ..CitationEmission::heard(reference, event.kind, event.at_ms)
                });
            }
        }
        out
    }

    /// The final replaces what live speech sounded like: references it does
    /// not repeat are taken back, unless they already went up.
    fn settle_tentative(&mut self) {
        for (id, reference, began) in std::mem::take(&mut self.tentative) {
            if !self.context_aware || self.asked.iter().any(|r| overlaps(r, &reference)) {
                continue;
            }
            self.withdrawn.push(id);
            self.forget_heard(&reference);
            if began && !self.asked.iter().any(|r| same_chapter(r, &reference)) {
                self.memory.forget(reference.book, reference.chapter);
            }
            if self.last.as_ref().is_some_and(|last| last.id == id) {
                self.last = None;
            }
        }
    }

    fn resolve(
        &mut self,
        event: TranscriptEvent<'_>,
        mut evidence: LocalEvidence<'_>,
    ) -> Vec<CitationEmission> {
        let now = event.at_ms;
        self.unresolved = None;
        self.plan_progress = None;
        if self
            .audio_epoch
            .replace(event.audio_epoch)
            .is_some_and(|previous| previous != event.audio_epoch)
        {
            self.book_check = None;
            // Retire the old connection before its chapter timer can fire.
            self.supersede_model();
            self.settle_tentative();
            self.moved_on = true;
            self.correctable = None;
            self.stand_down = true;
            self.recovery_text.clear();
            self.recent_finals.clear();
            self.recent_at = 0;
            self.last_interim.clear();
            // A reconnect: half-heard speech is gone, readings stay.
            self.context = None;
            self.pending_book = None;
            self.passage = None;
            self.fallback = None;
            self.unfinished_hold = None;
        }
        let mut out = self.advance_to(now);
        let interim = event.kind == TranscriptKind::Interim;
        self.spoken_translations = find_spoken_translations(event.text);
        if interim && self.last_interim == event.text {
            return out;
        }
        if interim {
            event.text.clone_into(&mut self.last_interim);
        } else {
            self.last_interim.clear();
        }
        let translations = self.spoken_translations.clone();
        let broken_off = BOOK_ORDINAL
            .captures(&self.recent_finals)
            .filter(|_| self.context_aware && now.saturating_sub(self.recent_at) <= FRAGMENT_MS)
            .filter(|_| NUMBERED_BOOK.is_match(event.text))
            .map(|ordinal| format!("{} {}", &ordinal[1], event.text));
        let spoken = normalize(broken_off.as_deref().unwrap_or(event.text));
        let mut spoken = spoken.trim_matches(is_whitespace);
        self.introduced = INTRODUCED.is_match(spoken);
        self.expire(now);
        self.handled_instruction =
            self.context_aware && self.instruct(event.text, event.kind, now, &mut out);
        if self.handled_instruction {
            return out;
        }
        self.spoken_translations.clone_from(&translations);
        let mut corrects = None;
        if self.context_aware
            && !interim
            && let Some(rest) = opening_correction(spoken).or_else(|| {
                // Normalisation removes the stop before "verse". Require it
                // in the original so "no verse" alone isn't a correction.
                let (no, _) = event.text.split_once(['.', ','])?;
                (no.trim().eq_ignore_ascii_case("no") && spoken.starts_with("no verse "))
                    .then(|| &spoken[3..])
            })
        {
            let recent = self.last.as_ref().is_some_and(|last| {
                !self.moved_on && now.saturating_sub(last.emitted_at_ms) <= FRAGMENT_MS
            });
            if recent {
                corrects = self.correctable;
                spoken = rest;
            }
        }
        if self.context_aware
            && let Some(recovery) = crate::book_recovery::recover(
                spoken,
                if now.saturating_sub(self.recent_at) <= FRAGMENT_MS {
                    &self.recent_finals
                } else {
                    ""
                },
            )
            && !named_citation(spoken)
        {
            if interim {
                return out;
            }
            self.fallback = None;
            self.supersede_model();
            self.settle();
            let crate::book_recovery::Recovery::Suggest(reference) = recovery else {
                if matches!(recovery, crate::book_recovery::Recovery::Chapter) {
                    self.recent_at = now;
                    self.recent_finals.push_str(
                        spoken
                            .trim_end_matches(['.', ',', '!', '?', ' '])
                            .trim_end_matches(" verse"),
                    );
                }
                return out;
            };
            // Keep guesses out of the display cache and reading memory. An
            // explicit confirmation must still be able to display immediately.
            self.next_id += 1;
            out.push(CitationEmission {
                id: self.next_id,
                detection_type: DetectionType::Partial,
                ambiguous: true,
                confidence: 0.5,
                translations,
                ..CitationEmission::heard(reference, event.kind, now)
            });
            return out;
        }
        // The recognizer may end a sentence on the book name. Require both
        // numbers in the next final so an unrelated count cannot start a reading.
        let joined;
        if self.context_aware
            && !interim
            && NUMBER_PAIR.is_match(spoken)
            && now.saturating_sub(self.recent_at) <= FRAGMENT_MS
            && let Some(book) = last_book(&self.recent_finals)
        {
            joined = format!("{} {spoken}", book.to_ascii_lowercase());
            spoken = &joined;
        }
        let completed = self.complete(spoken, corrects.is_some(), evidence.chapter.as_deref_mut());
        let spoken = completed.as_deref().unwrap_or(spoken);
        let certainty = if self.stray_next(spoken) && self.after_quoted(spoken, now).is_none() {
            DetectionType::Partial
        } else {
            DetectionType::Explicit
        };
        let repeat = self.context_aware
            && !interim
            && (REPEAT_VERSE.is_match(spoken) || DIRECT_RETURN.is_match(spoken));
        let step = self.context_aware && !interim && RANGE_STEP.is_match(spoken);
        let requested_again = |detector: &Self, request: &ExplicitCitation| {
            repeat
                || (step
                    && detector.quoted.as_ref().is_some_and(|(quote, at)| {
                        now.saturating_sub(*at) <= FRAGMENT_MS
                            && same_chapter(quote, request)
                            && quote.verse_start == request.verse_start
                            && detector.last.as_ref().is_some_and(|last| {
                                same_chapter(&last.reference, request)
                                    && now.saturating_sub(last.emitted_at_ms) > 120_000
                            })
                    }))
                || (step
                    && detector.last.as_ref().is_some_and(|last| {
                        same_chapter(&last.reference, request)
                            && last.reference.verse_start != request.verse_start
                    })
                    && detector.cache.iter().any(|old| {
                        old.expires >= now
                            && old.reference.verse_end.is_some()
                            && contains(&old.reference, request)
                    }))
        };
        let recalled = self.recall(spoken, now);
        let emit = |reference| CitationEmission::heard(reference, event.kind, now);
        if let Some(Recalled {
            reference,
            ambiguous,
            translation,
        }) = recalled
        {
            // Interim speech may still be naming the verse ("verse 6…5").
            if !interim {
                self.supersede_model();
                let resume = RESUME.is_match(spoken) || requested_again(self, &reference);
                // A bare mention of a verse heard before ("as verse 62 says")
                // stays deduplicated; only resume wording asks for it again.
                self.publish_as(
                    CitationEmission {
                        resolver: ScriptureResolver::Reading,
                        ambiguous,
                        detection_type: certainty,
                        translations: self.resumed_in(translation),
                        ..emit(reference)
                    },
                    &mut out,
                    resume,
                );
                self.settle();
            }
            return out;
        }
        // Normalization removes correction cues. Check the original utterance
        // before promoting a trailing number that ASR can still revise.
        if self.context_aware
            && interim
            && (VERSE_TAIL.is_match(spoken) || CORRECTED_TAIL.is_match(event.text))
            && named_citation(spoken)
        {
            return out;
        }
        let (references, added) = self.analyze(spoken, now, interim);
        if !references.is_empty() {
            self.supersede_model();
            // Live speech put up a verse the final does not name ("33:30" on
            // the way to "33:35"): what it does name goes up again.
            if self.context_aware
                && !interim
                && let Some(last) = &self.last
                && last.source == TranscriptKind::Interim
                && Some(last.id) != self.correctable
                && !references.iter().any(|r| overlaps(r, &last.reference))
            {
                for reference in &references {
                    self.forget_heard(reference);
                }
            }
            if let Some(corrected) = corrects {
                self.withdrawn.push(corrected);
                if let Some(last) = self.last.take() {
                    self.forget_heard(&last.reference);
                }
            }
            // A fresh named call can return to a cached passage. An interim
            // and its final still describe one call, even across a long pause.
            let named = self.context_aware && !interim && named_citation(spoken);
            for mut emission in listed(references, added && corrects.is_none(), event.kind, now) {
                emission.detection_type = certainty;
                let resume = emission.displays()
                    && !emission.joins
                    && (requested_again(self, &emission.reference)
                        || (named && self.return_to_named(&emission.reference, spoken, now)));
                self.publish_as(emission, &mut out, resume);
            }
            if !interim {
                self.settle();
            }
            return out;
        }
        if interim {
            return out;
        }

        if !translations.is_empty()
            && let Some(last) = &self.last
            && !self.moved_on
            && now.saturating_sub(last.emitted_at_ms) <= 120_000
        {
            let mut reference = last.reference.clone();
            reference.source_text = utf16_prefix(event.text, 150);
            let before = out.len();
            let mut follow_up = emit(reference);
            follow_up.received_at_ms = last.received_at_ms;
            follow_up.source = last.source;
            follow_up.resolver = last.resolver;
            follow_up.confidence = last.confidence;
            follow_up.detection_type = last.detection_type;
            follow_up.translations.clone_from(&translations);
            self.publish(follow_up, &mut out);
            if out.len() != before {
                self.settle();
                return out;
            }
        }
        if now.saturating_sub(self.recent_at) > 12_000 {
            self.recent_finals.clear();
        }
        self.recent_at = now;
        self.recent_finals.push(' ');
        self.recent_finals.push_str(event.text);
        self.recent_finals = utf16_suffix(self.recent_finals.trim_matches(is_whitespace), 1_200);

        if let Some(source) = evidence.chapter
            && let Some((reference, confidence)) = self.chapter_quote(event.text, source)
        {
            let mut quote = emit(reference);
            quote.resolver = ScriptureResolver::QuotationLocal;
            quote.detection_type = DetectionType::Quote;
            quote.confidence = confidence;
            self.supersede_model();
            self.publish(quote, &mut out);
            self.settle();
            return out;
        }

        if bare_book(spoken).is_some() {
            return out;
        }
        let remembered = self.with_remembered_book(spoken);
        let incomplete = match_normalized(&remembered, false);
        if let Some(chapter) = incomplete.last()
            && !incomplete
                .iter()
                .any(|r| VERSE_SIGNAL.is_match(&r.source_text))
        {
            if citation_shaped(&remembered, &chapter.source_text) {
                let mut pending = emit(chapter.clone());
                pending.emitted_at_ms = now.saturating_add(5_000);
                // A chapter alone is no request for its first verse.
                if self.context_aware {
                    pending.detection_type = DetectionType::Partial;
                }
                self.fallback = Some(pending);
            }
            return out;
        }
        if let Some(index) = evidence.plan
            && let Some((reference, confidence)) = self.plan_quote(event.text, now, index)
        {
            let mut quote = emit(reference);
            quote.resolver = ScriptureResolver::SermonPlan;
            quote.detection_type = DetectionType::Quote;
            quote.confidence = confidence;
            let before = out.len();
            self.publish(quote, &mut out);
            self.plan_text.clear();
            self.plan_at = 0;
            if out.len() != before {
                self.supersede_model();
                self.settle();
                return out;
            }
        }

        if now.saturating_sub(self.recovery_at) > 12_000 {
            self.recovery_text.clear();
        }
        if corrupted_normalized(spoken) {
            self.recovery_text = event.text.to_owned();
            self.recovery_at = now;
        } else if !self.recovery_text.is_empty() {
            self.recovery_text.push(' ');
            self.recovery_text.push_str(event.text);
            self.recovery_text = utf16_suffix(&self.recovery_text, 1_200);
        }

        if !self.recovery_text.is_empty() {
            if let Some(search) = evidence.quote
                && let Some(found) = recover_damaged_quote(&self.recovery_text, search)
                && let Some(book) = canonical_book(&found.book.to_ascii_lowercase())
            {
                let mut quote = emit(ExplicitCitation {
                    book,
                    chapter: found.chapter,
                    verse_start: found.verse_start,
                    verse_end: found.verse_end,
                    source_text: utf16_prefix(&self.recovery_text, 150),
                });
                quote.resolver = ScriptureResolver::QuotationLocal;
                quote.detection_type = DetectionType::Quote;
                self.supersede_model();
                self.publish(quote, &mut out);
                self.settle();
            } else {
                let citations = window_citations(&self.recovery_text);
                if citations.is_empty() {
                    self.unresolved = Some(UnresolvedTranscript {
                        text: self.recovery_text.clone(),
                        received_at_ms: now,
                        resume: false,
                        context: None,
                    });
                } else {
                    self.supersede_model();
                    // Electron's analyze() resolves this window before
                    // requesting a model. It leaves the recovery window in place.
                    for emission in listed(citations, false, event.kind, now) {
                        self.publish(emission, &mut out);
                    }
                }
            }
            return out;
        }

        let matches = window_citations(&self.recent_finals);
        if !matches.is_empty() {
            self.supersede_model();
            self.settle();
            for emission in listed(matches, false, event.kind, now) {
                self.publish(emission, &mut out);
            }
        } else if let Some(text) = self.resume_request(spoken, event.text) {
            self.unresolved = Some(UnresolvedTranscript {
                text,
                received_at_ms: now,
                resume: true,
                context: None,
            });
        } else if sounds_like_scripture(&self.recent_finals) {
            self.unresolved = Some(UnresolvedTranscript {
                text: self.recent_finals.clone(),
                received_at_ms: now,
                resume: false,
                context: None,
            });
        }
        out
    }

    /// A resume naming no verse or book the rules know ("where we left off
    /// in the Gospel"), put to the model with the service's readings.
    fn resume_request(&self, spoken: &str, text: &str) -> Option<String> {
        if self.memory.newest().is_none()
            || !RESUME.is_match(spoken)
            || !READING_HINT.is_match(spoken)
        {
            return None;
        }
        let readings = self
            .memory
            .readings()
            .iter()
            .map(|r| {
                format!(
                    "{} {}:{}-{} ({}, resume at verse {})",
                    r.book,
                    r.chapter,
                    r.start,
                    r.end,
                    if r.kind == ReadingKind::Main {
                        "main reading"
                    } else {
                        "aside"
                    },
                    r.resume_verse()
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        Some(format!(
            "{text}\n\nThe preacher is returning to a passage read earlier in this service. \
             Passages read so far, newest first: {readings}. Answer with the one verse to \
             resume at, from these passages only."
        ))
    }

    fn chapter_quote(
        &mut self,
        text: &str,
        source: &mut ChapterSource<'_>,
    ) -> Option<(ExplicitCitation, f64)> {
        let context = self.context.as_mut()?;
        if !context.awaiting_verse
            || context.verse_start.is_some()
            || text.trim_matches(is_whitespace).is_empty()
        {
            return None;
        }
        context.quote_text.push(' ');
        context.quote_text.push_str(text);
        context.quote_text = utf16_suffix(&context.quote_text, 600);
        let candidates = context.quote_verses.get_or_insert_with(|| {
            let verses = source(context.book, context.chapter);
            tokenize_chapter(verses.iter().filter_map(|verse| {
                is_valid_scripture_reference(context.book, context.chapter, verse.verse, None)
                    .then_some((verse.verse as u32, verse.text.as_str()))
            }))
        });
        let (verse, confidence) = match_chapter_quote(&context.quote_text, candidates)?;
        let reference = ExplicitCitation {
            book: context.book,
            chapter: context.chapter,
            verse_start: verse.into(),
            verse_end: None,
            source_text: utf16_prefix(text, 150),
        };
        self.context = None;
        Some((reference, confidence))
    }

    fn plan_quote(
        &mut self,
        text: &str,
        now: u64,
        index: &SermonPlanIndex,
    ) -> Option<(ExplicitCitation, f64)> {
        if text.trim_matches(is_whitespace).is_empty() {
            return None;
        }
        if now.saturating_sub(self.plan_at) > 60_000 {
            self.plan_text.clear();
        }
        self.plan_at = now;
        self.plan_text.push(' ');
        self.plan_text.push_str(text);
        self.plan_text = utf16_suffix(self.plan_text.trim_matches(is_whitespace), 600);
        let matched = match_plan_quote(Some(index), &self.plan_text, DEFAULT_MIN_COVERAGE)?;
        self.plan_progress = Some((matched.entry.reference, matched.entry.plan_item_id));
        let verse = matched.entry.verse;
        let book = canonical_book(&verse.book.to_ascii_lowercase())?;
        Some((
            ExplicitCitation {
                book,
                chapter: verse.chapter,
                verse_start: verse.verse,
                verse_end: None,
                source_text: utf16_prefix(text, 150),
            },
            matched.coverage.min(0.95),
        ))
    }

    fn with_remembered_book(&self, text: &str) -> String {
        if named_citation(text) {
            return text.to_owned();
        }
        let Some(book) = self
            .pending_book
            .map(|(book, _)| book)
            .or_else(|| self.passage.map(|(book, _)| book))
            .or_else(|| self.context.as_ref().map(|c| c.book))
        else {
            return text.to_owned();
        };
        if let Some(verse) = VERSE_FIRST.captures(text) {
            return format!("{book} chapter {} verse {}", &verse[2], &verse[1]);
        }
        if let Some(chapter) = CHAPTER.find(text) {
            return if VERSE_WORD.is_match(&text[..chapter.start()]) {
                text.to_owned()
            } else {
                format!("{book} {}", &text[chapter.start()..])
            };
        }
        let chapter = self
            .passage
            .and_then(|(_, chapter)| chapter)
            .or_else(|| self.context.as_ref().map(|c| c.chapter));
        if let Some(verse) = VERSE.find(text)
            && let Some(chapter) = chapter
        {
            return format!("{book} chapter {chapter} {}", &text[verse.start()..]);
        }
        text.to_owned()
    }

    /// A resumed reading keeps its translation unless another was named.
    fn resumed_in(&self, translation: Option<String>) -> Vec<String> {
        if self.spoken_translations.is_empty() {
            translation.into_iter().collect()
        } else {
            Vec::new()
        }
    }

    /// Speech that leaves something for context to fill in, written out:
    /// "the last verse of Romans 8", "pick it from 7", a corrected "4 12".
    fn complete(
        &self,
        spoken: &str,
        correction: bool,
        source: Option<&mut ChapterSource<'_>>,
    ) -> Option<String> {
        let last_in = |book: &str, chapter: f64| {
            let limit = crate::verse_bounds::chapter_limit(book, chapter)?;
            Some(
                source
                    .and_then(|get| {
                        get(book, chapter)
                            .iter()
                            .map(|v| v.verse)
                            .filter(|v| is_valid_scripture_reference(book, chapter, *v, None))
                            .reduce(f64::max)
                    })
                    .unwrap_or(f64::from(limit)),
            )
        };
        if self.context_aware
            && spoken.contains("end")
            && let Some(found) = TO_END.captures(spoken)
        {
            let named = self.with_remembered_book(spoken);
            let r = match_normalized(&named, false).pop()?;
            let last = last_in(r.book, r.chapter)?;
            if r.verse_start == string_to_number(&found[1]) && last > r.verse_start {
                return Some(format!(
                    "{} to {last}",
                    spoken[..found.get(2)?.start()].trim_end()
                ));
            }
            return None;
        }
        if let Some(found) = LAST_VERSE.captures(spoken) {
            let (book, chapter) = match (found.get(1), found.get(2)) {
                (Some(book), Some(chapter)) => (
                    canonical_book(book.as_str())?,
                    string_to_number(chapter.as_str()),
                ),
                // Only a book of one chapter needs no chapter.
                (Some(book), None) => {
                    let book = canonical_book(book.as_str())?;
                    if is_valid_scripture_reference(book, 2.0, 1.0, None) {
                        return None;
                    }
                    (book, 1.0)
                }
                _ => self
                    .context
                    .as_ref()
                    .map(|c| (c.book, c.chapter))
                    .or_else(|| self.memory.newest().map(|r| (r.book, r.chapter)))?,
            };
            let last = last_in(book, chapter)?;
            let whole = found.get(0)?;
            return Some(format!(
                "{}{} {chapter} verse {last}{}",
                &spoken[..whole.start()],
                book.to_ascii_lowercase(),
                &spoken[whole.end()..]
            ));
        }
        let context = self.context.as_ref()?;
        if correction && let Some(both) = CHAPTER_AND_VERSE.captures(spoken) {
            return Some(format!(
                "{} {}:{}",
                context.book.to_ascii_lowercase(),
                &both[1],
                &both[2]
            ));
        }
        if context.verse_start.is_none()
            && let Some(from) = FROM_NUMBER.captures(spoken)
        {
            return Some(format!("verse {}", &from[1]));
        }
        None
    }

    /// The verses one clause names, placed as the same words would be alone.
    fn place(&mut self, clause: &str, source: TranscriptKind, now: u64) -> Vec<CitationEmission> {
        self.spoken_translations = find_spoken_translations(clause);
        let interim = source == TranscriptKind::Interim;
        let spoken = normalize(clause);
        let spoken = spoken.trim_matches(is_whitespace);
        let completed = self.complete(spoken, false, None);
        let mut spoken = completed.as_deref().unwrap_or(spoken);
        // "Don't show John", then "three sixteen".
        let joined;
        if self.unfinished_hold.is_some()
            && let Some((book, _)) = self.pending_book
            && NUMBER_FIRST.is_match(spoken)
        {
            joined = format!("{} {spoken}", book.to_ascii_lowercase());
            spoken = &joined;
        }
        let mut found: Vec<_> = if let Some(recalled) = self.recall(spoken, now) {
            if interim {
                return Vec::new();
            }
            if RESUME.is_match(spoken) {
                self.forget_heard(&recalled.reference);
            }
            vec![CitationEmission {
                resolver: ScriptureResolver::Reading,
                ambiguous: recalled.ambiguous,
                translations: self.resumed_in(recalled.translation),
                ..CitationEmission::heard(recalled.reference, source, now)
            }]
        } else {
            let (references, added) = self.analyze(spoken, now, interim);
            listed(references, added, source, now)
        };
        for emission in &mut found {
            for translation in &self.spoken_translations {
                if !emission.translations.contains(translation) {
                    emission.translations.push(translation.clone());
                }
            }
        }
        found
    }

    /// Lets a verse asked for on purpose through the dedup again.
    fn return_to_named(&self, request: &ExplicitCitation, spoken: &str, now: u64) -> bool {
        let Some(cached) = self
            .cache
            .iter()
            .find(|entry| entry.expires >= now && contains(&entry.reference, request))
        else {
            return false;
        };
        if self.asked.iter().any(|r| overlaps(r, request))
            || self.tentative.iter().any(|(_, r, _)| overlaps(r, request))
        {
            return false;
        }
        // The parser inserts a colon when it splits merged chapter/verse digits.
        let Some((lead, tail)) = spoken.split_once(&request.source_text).or_else(|| {
            request
                .source_text
                .contains(':')
                .then(|| spoken.split_once(&request.source_text.replace(':', "")))
                .flatten()
        }) else {
            return false;
        };
        if RESUME.is_match(lead)
            || NAMED_REQUEST.is_match(lead)
            || tail.trim_matches([' ', '.', ',', '!', '?']) == "again"
        {
            return true;
        }
        // A standalone call or list is different from commentary about a verse.
        // A fresh citation at the end of a clause can narrow a previous
        // reading to a different starting verse within that passage.
        let narrowed = cached.reference.verse_start != request.verse_start
            && tail.trim_matches([' ', '.', ',', '!', '?']).is_empty()
            && !lead.trim_end().ends_with("not");
        let returning = REPORTED_CALL.is_match(lead)
            && self
                .last
                .as_ref()
                .is_some_and(|last| !overlaps(&last.reference, request));
        let called = returning
            || narrowed
            || CALL_LEAD.is_match(lead)
            || !self.spoken_translations.is_empty()
            || !self.asked.is_empty();
        called
            && (self.moved_on
                || self.last.as_ref().is_some_and(|last| {
                    !overlaps(&last.reference, request)
                        || now.saturating_sub(last.emitted_at_ms) > CITATION_ECHO_MS
                }))
    }

    fn forget_heard(&mut self, reference: &ExplicitCitation) {
        self.cache
            .retain(|entry| !overlaps(&entry.reference, reference));
    }

    /// [`place`](Self::place) without moving the reading there: a verse held,
    /// deferred or mentioned is not where the preacher is.
    fn place_aside(
        &mut self,
        clause: &str,
        source: TranscriptKind,
        now: u64,
    ) -> Vec<CitationEmission> {
        let before = (
            self.context.clone(),
            self.pending_book,
            self.passage,
            self.fallback.clone(),
        );
        let found = self.place(clause, source, now);
        (self.context, self.pending_book, self.passage, self.fallback) = before;
        found
    }

    /// Handles an utterance that tells the operator what to do with a verse.
    /// `false`: it does not, and is read as any other speech.
    fn instruct(
        &mut self,
        text: &str,
        source: TranscriptKind,
        now: u64,
        out: &mut Vec<CitationEmission>,
    ) -> bool {
        let interim = source == TranscriptKind::Interim;
        let mut holding = self.instruction_open(now);
        // "Don't", then "put John 3:16 up yet".
        let rejoined;
        let mut text = text;
        if holding && self.only_dont {
            rejoined = format!("don't {text}");
            text = &rejoined;
        }
        let clauses = match speech_intent::clauses(text, interim) {
            Some(clauses) => clauses,
            None if holding => speech_intent::split(text, interim),
            None => return false,
        };
        let before = (
            self.context.clone(),
            self.pending_book,
            self.passage,
            self.fallback.clone(),
        );
        // Set when live speech broke off, so the final hears it afresh.
        let unfinished_before = self.unfinished_hold;
        let mut asked: Vec<CitationEmission> = Vec::new();
        let mut acted = false;
        let mut only_dont = false;
        for Clause { text, intent } in clauses {
            match intent {
                Intent::Plain | Intent::Show => {
                    if intent == Intent::Show {
                        holding = false;
                        self.unfinished_hold = None;
                    }
                    let found = if holding {
                        let pending = (self.pending_book, self.passage);
                        let found = self.place(text, source, now);
                        // Still naming it: "John … three … sixteen".
                        acted |= !found.is_empty() || (self.pending_book, self.passage) != pending;
                        found
                    } else {
                        self.place(text, source, now)
                    };
                    let action = if holding && !found.is_empty() {
                        holding = false;
                        self.unfinished_hold = None;
                        SpeechAction::Hold
                    } else {
                        SpeechAction::Display
                    };
                    asked.extend(found.into_iter().map(|e| CitationEmission { action, ..e }));
                }
                Intent::Hold => {
                    acted = true;
                    let found = self.place_aside(text, source, now);
                    if found.is_empty() {
                        if !interim && let Some(old) = self.held.take() {
                            self.withdrawn.push(old.id);
                        }
                        // Keep what it named so far for the rest.
                        self.place(text, source, now);
                        if let Some(book) = last_book(text) {
                            self.context = None;
                            self.pending_book = Some((book, now));
                        }
                        holding = true;
                        self.unfinished_hold = Some(now);
                        only_dont = speech_intent::is_bare_dont(text);
                    } else {
                        holding = false;
                        self.unfinished_hold = None;
                    }
                    asked.extend(found.into_iter().map(|e| CitationEmission {
                        action: SpeechAction::Hold,
                        ..e
                    }));
                }
                Intent::StandDown(action) => {
                    acted = true;
                    if let Some(last) = asked.last_mut() {
                        last.action = action;
                    } else if !interim {
                        self.stand_down = true;
                        let recent = self.last.as_ref().filter(|last| {
                            !self.moved_on && now.saturating_sub(last.emitted_at_ms) <= FRAGMENT_MS
                        });
                        if let Some(last) = recent {
                            let kept = Some(Kept::of(last, now));
                            if action == SpeechAction::Hold {
                                self.held = kept;
                            } else {
                                self.deferred = kept;
                            }
                        }
                    }
                }
                Intent::Defer | Intent::Mention | Intent::Wait => {
                    let found = self.place_aside(text, source, now);
                    // "We'll go back to Luke later" is not a resume now.
                    acted |= !found.is_empty()
                        || (intent == Intent::Defer && RESUME.is_match(&text.to_lowercase()));
                    let action = if intent == Intent::Mention {
                        SpeechAction::Mention
                    } else {
                        SpeechAction::Defer
                    };
                    asked.extend(found.into_iter().map(|e| CitationEmission { action, ..e }));
                }
                Intent::Release => {
                    acted = true;
                    if let Some(i) = asked.iter().rposition(|e| e.action == SpeechAction::Hold) {
                        self.forget_heard(&asked[i].reference);
                        asked[i].action = SpeechAction::Display;
                    } else if !interim
                        && let Some(held) = self.held.take()
                        && now.saturating_sub(held.at) <= HELD_MS
                    {
                        self.withdrawn.push(held.id);
                        self.forget_heard(&held.reference);
                        asked.push(CitationEmission {
                            translations: held.translations,
                            ..CitationEmission::heard(held.reference, source, now)
                        });
                    }
                }
            }
        }
        if interim {
            self.unfinished_hold = unfinished_before;
        } else {
            self.only_dont = only_dont;
        }
        if !acted {
            (self.context, self.pending_book, self.passage, self.fallback) = before;
            return false;
        }
        self.fallback = None;
        self.spoken_translations.clear();
        if interim {
            asked.retain(|e| e.action == SpeechAction::Display);
            if asked.is_empty() {
                // Nothing is settled yet: the final places it again.
                (self.context, self.pending_book, self.passage, _) = before;
                return true;
            }
        }
        self.supersede_model();
        if !interim {
            self.settle();
        }
        let several = asked
            .iter()
            .filter(|e| e.action == SpeechAction::Hold)
            .count()
            > 1;
        for emission in asked {
            if emission.action == SpeechAction::Display {
                self.publish(emission, out);
            } else {
                self.keep(emission, several, now, out);
            }
        }
        true
    }

    /// Queues a verse for the operator without asking for it on screen.
    fn keep(
        &mut self,
        mut emission: CitationEmission,
        several: bool,
        now: u64,
        out: &mut Vec<CitationEmission>,
    ) {
        let reference = &emission.reference;
        if let Some(last) = &self.last
            && emission.action == SpeechAction::Hold
            && overlaps(&last.reference, reference)
        {
            // It may be counting down already.
            self.stand_down = true;
        }
        let slot = match emission.action {
            SpeechAction::Hold => &mut self.held,
            SpeechAction::Defer => &mut self.deferred,
            _ => &mut None,
        };
        if !several
            && let Some(kept) = slot
            && kept.reference.book == reference.book
            && contains(&kept.reference, reference)
        {
            kept.at = now;
            return;
        }
        self.next_id += 1;
        emission.id = self.next_id;
        // "Put it up now" must mean one verse.
        if let Some(old) = slot.take() {
            self.withdrawn.push(old.id);
        }
        *slot = (!several).then(|| Kept::of(&emission, now));
        out.push(emission);
    }

    /// A verse or a resume resolved against the service's readings, when the
    /// words leave out the chapter and no citation was just heard.
    fn recall(&mut self, spoken: &str, now: u64) -> Option<Recalled> {
        if let Some(reference) = self.after_quoted(spoken, now) {
            self.fallback = None;
            self.pending_book = None;
            self.passage = Some((reference.book, Some(reference.chapter)));
            self.context = Some(Context {
                verse_start: Some(reference.verse_start),
                ..Context::at(reference.book, reference.chapter, now)
            });
            return Some(Recalled {
                reference,
                ambiguous: false,
                translation: None,
            });
        }
        if (self.memory.newest().is_none() && self.deferred.is_none())
            || named_citation(spoken)
            || CHAPTER_WORD.is_match(spoken)
        {
            return None;
        }
        let resumed = |reading: &Reading| {
            RESUME
                .is_match(spoken)
                .then(|| reading.translation.clone())
                .flatten()
        };
        let (reading, start, end, ambiguous) = if let Some(verse) = VERSE.find(spoken) {
            let range = RANGE.captures(&spoken[verse.start()..])?;
            let start = string_to_number(&range[1]);
            let end = range
                .get(2)
                .map(|m| string_to_number(m.as_str()))
                .filter(|end| *end > start);
            let resume = RESUME.is_match(spoken);
            let named = BOOK_LEAD
                .captures_iter(spoken)
                .find_map(|c| canonical_book(&c[1]))
                .or_else(|| self.pending_book.map(|(book, _)| book));
            // "John 3 … verse 16" is the citation just heard. Right after an
            // aside, "continue from verse 20" goes back to the main reading.
            let fresh = self.context.as_ref().is_some_and(|c| {
                !resume
                        // Just named, and waiting for its verse.
                        || c.verse_start.is_none()
                        || self.memory.carries(c.book, c.chapter, start)
            });
            let (reading, ambiguous) = if let Some(book) = named {
                (self.memory.of_book(book, Some(start))?, false)
            } else if fresh {
                return None;
            } else if resume {
                self.memory.main_with(start)?
            } else {
                self.memory.current_with(start)?
            };
            (
                (reading.book, reading.chapter, resumed(reading)),
                start,
                end,
                ambiguous,
            )
        } else {
            let phrase: String = spoken
                .chars()
                .filter(|c| !matches!(c, '.' | '!' | '?' | ','))
                .collect();
            let phrase = phrase.trim_matches(is_whitespace);
            let deferred = |book: Option<&str>| {
                self.deferred
                    .as_ref()
                    .filter(|d| book.is_none_or(|book| d.reference.book == book))
                    .map(|d| {
                        let r = &d.reference;
                        (
                            (r.book, r.chapter, d.translations.first().cloned()),
                            r.verse_start,
                            r.verse_end,
                            false,
                        )
                    })
            };
            let place = |reading: &Reading| {
                // "Back to where we stopped" is the verse left on screen;
                // "continue" is the one after it, once read.
                let verse = if phrase.contains("back to where we") {
                    reading.last_shown
                } else {
                    reading.resume_verse()
                };
                (
                    (reading.book, reading.chapter, resumed(reading)),
                    verse,
                    None,
                    false,
                )
            };
            if DEFERRED_ONLY.is_match(phrase) {
                deferred(None)?
            } else if RESUME_ONLY.is_match(phrase) {
                place(self.memory.newest_main()?)
            } else {
                let book = RESUME_BOOK
                    .captures(phrase)
                    .and_then(|c| canonical_book(&c[1]))?;
                match self.memory.of_book(book, None) {
                    Some(reading) => place(reading),
                    None => deferred(Some(book))?,
                }
            }
        };
        let (book, chapter, translation) = reading;
        let reference = ExplicitCitation::placed(book, chapter, start, end);
        if !is_valid_scripture_reference(reference.book, reference.chapter, start, end) {
            return None;
        }
        self.fallback = None;
        self.pending_book = None;
        self.passage = Some((reference.book, Some(reference.chapter)));
        self.context = Some(Context {
            verse_start: Some(start),
            awaiting_range_end: RANGE_PENDING.is_match(spoken),
            ..Context::at(reference.book, reference.chapter, now)
        });
        Some(Recalled {
            reference,
            ambiguous,
            translation,
        })
    }

    /// "Next verse, verse 7", right after verse 6 was quoted: the number has
    /// to agree, since a quote was never named.
    fn after_quoted(&self, spoken: &str, now: u64) -> Option<ExplicitCitation> {
        let (quoted, at) = self.quoted.as_ref()?;
        if !self.context_aware
            || now.saturating_sub(*at) > QUOTED_MS
            || self.memory.newest().is_some_and(|r| r.touched_at > *at)
            || named_citation(spoken)
        {
            return None;
        }
        let number = next_verse_number(spoken)?;
        let next = ExplicitCitation::placed(quoted.book, quoted.chapter, number, None);
        (number == quoted.verse_end.unwrap_or(quoted.verse_start) + 1.0
            && is_valid_scripture_reference(next.book, next.chapter, number, None))
        .then_some(next)
    }

    /// "Next verse, verse 7", when 7 does not follow the passage being read:
    /// he means another one, so the operator decides.
    fn stray_next(&self, spoken: &str) -> bool {
        self.context_aware
            && !named_citation(spoken)
            && next_verse_number(spoken).is_some_and(|number| {
                self.memory.newest().is_some_and(|r| {
                    ![Some(r.last_shown), r.last_read, Some(r.end)].contains(&Some(number - 1.0))
                })
            })
    }

    fn expire(&mut self, now: u64) {
        if let Some(old) = self
            .held
            .take_if(|held| now.saturating_sub(held.at) > HELD_MS)
        {
            self.withdrawn.push(old.id);
        }
        if self
            .context
            .as_ref()
            .is_some_and(|c| now.saturating_sub(c.updated) > FRAGMENT_MS)
        {
            self.context = None;
        }
        if self
            .pending_book
            .is_some_and(|(_, at)| now.saturating_sub(at) > FRAGMENT_MS)
        {
            self.pending_book = None;
        }
    }

    /// The verses named, and whether they add to the one before: "and then
    /// 9", or a bare "18" after "verse 16".
    fn analyze(&mut self, spoken: &str, now: u64, interim: bool) -> (Vec<ExplicitCitation>, bool) {
        if let Some(book) = bare_book(spoken) {
            self.fallback = None;
            self.pending_book = Some((book, now));
            self.passage = Some((book, None));
            self.context = None;
            return (Vec::new(), false);
        }
        let text = self.with_remembered_book(spoken);
        let direct = match_normalized(&text, !interim);
        if corrupted_normalized(&text) || (direct.is_empty() && named_citation(&text)) {
            self.fallback = None;
            self.context = None;
            self.pending_book = None;
            self.passage = None;
        }
        let verse_word = VERSE_WORD.is_match(&text);
        if let Some(last) = direct.last() {
            self.passage = Some((last.book, Some(last.chapter)));
            self.pending_book = None;
            self.context = Some(Context {
                awaiting_verse: verse_word || !VERSE_SIGNAL.is_match(&last.source_text),
                ..Context::at(last.book, last.chapter, now)
            });
        } else if let Some(context) = &mut self.context
            && verse_word
        {
            context.awaiting_verse = true;
            context.updated = now;
        }

        let added = direct.is_empty()
            && self
                .context
                .as_ref()
                .is_some_and(|c| c.verse_start.is_some())
            && (!verse_word || ADDED_VERSE.is_match(&text));
        let mut references = if direct.is_empty() {
            self.context
                .as_mut()
                .filter(|context| context.awaiting_verse)
                .map_or_else(Vec::new, |context| fragments(context, &text, now, interim))
        } else {
            direct
                .into_iter()
                .filter(|r| VERSE_SIGNAL.is_match(&r.source_text) && (!interim || !ambiguous(r)))
                .collect()
        };
        references.retain(|r| {
            is_valid_scripture_reference(r.book, r.chapter, r.verse_start, r.verse_end)
                && !(interim && self.half_heard(r, &text, now))
        });
        if let Some(last) = references.last()
            && let Some(context) = &mut self.context
        {
            let added = context.range_closed && ADDED_VERSE.is_match(&text);
            context.range_closed = last.verse_end.is_some() || added;
            context.verse_start = Some(last.verse_start);
            context.awaiting_range_end = RANGE_PENDING.is_match(&text);
            // A complete chapter cannot be extended by a bare number in commentary.
            context.awaiting_verse = last.verse_end.is_none()
                || last.verse_end
                    != crate::verse_bounds::chapter_limit(last.book, last.chapter).map(f64::from);
        }
        (references, added)
    }

    /// "Numbers 33, thirty…" may become thirty-five: not a reason to leave
    /// the verse of that chapter just asked for.
    fn half_heard(&self, reference: &ExplicitCitation, text: &str, now: u64) -> bool {
        let verse = reference.verse_start;
        self.context_aware
            && reference.verse_end.is_none()
            && verse >= 20.0
            && verse % 10.0 == 0.0
            && text
                .trim_end_matches(|c: char| !c.is_ascii_digit())
                .ends_with(&verse.to_string())
            && self.last.as_ref().is_some_and(|last| {
                same_chapter(&last.reference, reference)
                    && !overlaps(&last.reference, reference)
                    && now.saturating_sub(last.emitted_at_ms) <= FRAGMENT_MS
            })
    }

    fn publish(&mut self, emission: CitationEmission, out: &mut Vec<CitationEmission>) {
        self.publish_as(emission, out, false);
    }

    /// `resume`: a model answer to a resume, which lands in a passage read
    /// earlier on purpose, so reading suppression does not apply.
    fn publish_as(
        &mut self,
        mut emission: CitationEmission,
        out: &mut Vec<CitationEmission>,
        resume: bool,
    ) {
        self.fallback = None;
        let now = emission.emitted_at_ms;
        self.asked.push(emission.reference.clone());
        self.cache.retain(|entry| now <= entry.expires);
        let reference = &emission.reference;
        if !is_valid_scripture_reference(
            reference.book,
            reference.chapter,
            reference.verse_start,
            reference.verse_end,
        ) || (!resume
            && matches!(
                emission.resolver,
                ScriptureResolver::QuotationLocal | ScriptureResolver::Ai
            )
            && self.memory.covers(reference, now, READ_ALOUD_MS))
        {
            return;
        }
        if resume {
            let reference = reference.clone();
            self.forget_heard(&reference);
        }
        let reference = &emission.reference;
        let spoken = if emission.resolver == ScriptureResolver::Ai {
            &[][..]
        } else {
            self.spoken_translations.as_slice()
        };
        for translation in find_spoken_translations(&reference.source_text)
            .into_iter()
            .chain(spoken.iter().cloned())
        {
            if !emission.translations.contains(&translation) {
                emission.translations.push(translation);
            }
        }
        let mut cursor = 0;
        while cursor < self.cache.len() {
            let entry = &mut self.cache[cursor];
            // "To the end" can be followed by a more precise stopping point.
            // A partial number or an incidental verse mention must not shrink it.
            if self.context_aware
                && emission.source == TranscriptKind::Final
                && emission.resolver == ScriptureResolver::Explicit
                && emission.displays()
                && reference.verse_end.is_some()
                && reference.verse_start == entry.reference.verse_start
                && reference.verse_end < entry.reference.verse_end
                && same_chapter(&entry.reference, reference)
                && entry.reference.verse_end
                    == crate::verse_bounds::chapter_limit(reference.book, reference.chapter)
                        .map(f64::from)
            {
                self.cache.remove(cursor);
                continue;
            }
            if entry.queued && !emission.joins && overlaps(&entry.reference, reference) {
                self.cache.remove(cursor);
                continue;
            }
            if entry.released && emission.resolver != ScriptureResolver::Ai {
                if overlaps(&entry.reference, reference) {
                    self.cache.remove(cursor);
                    continue;
                }
            } else if contains(&entry.reference, reference) {
                emission
                    .translations
                    .retain(|translation| !entry.translations.contains(translation));
                if emission.translations.is_empty() {
                    return;
                }
                entry
                    .translations
                    .extend(emission.translations.iter().cloned());
            } else if contains(reference, &entry.reference) {
                self.cache.remove(cursor);
                continue;
            }
            cursor += 1;
        }
        if !self.cache.iter().any(|entry| {
            same_chapter(&entry.reference, reference)
                && entry.reference.verse_start == reference.verse_start
                && entry.reference.verse_end == reference.verse_end
        }) {
            self.cache.push(Cached {
                reference: reference.clone(),
                translations: emission.translations.clone(),
                expires: now.saturating_add(self.cache_window_ms),
                // A suggestion never swallows the request that follows it.
                released: !emission.displays(),
                queued: emission.joins,
            });
        }
        self.next_id += 1;
        emission.id = self.next_id;
        if emission.displays() {
            if matches!(
                emission.resolver,
                ScriptureResolver::Explicit | ScriptureResolver::Reading
            ) {
                self.confirm(&emission);
            }
            self.last = Some(emission.clone());
            self.moved_on = false;
        }
        out.push(emission);
    }

    /// A passage asked for by name or by resume is where the service is now.
    fn confirm(&mut self, emission: &CitationEmission) {
        let reference = &emission.reference;
        let deferred = self.deferred.take_if(|d| overlaps(&d.reference, reference));
        // Any other passage ends the wait of the one held back; its own card
        // gives way to this one.
        let held = self
            .held
            .take()
            .filter(|h| overlaps(&h.reference, reference));
        self.withdrawn
            .extend(deferred.into_iter().chain(held).map(|kept| kept.id));
        if emission.source == TranscriptKind::Interim {
            let began = self
                .memory
                .of_chapter(reference.book, reference.chapter)
                .is_none();
            self.tentative.push((emission.id, reference.clone(), began));
        }
        self.memory
            .cite(reference, self.introduced, emission.emitted_at_ms);
    }
}

/// Words only, lower case, numbers as digits, a space around each.
fn plain_words(text: &str) -> String {
    let mut plain = String::from(" ");
    for word in normalize(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        plain.push_str(&word.to_lowercase());
        plain.push(' ');
    }
    plain
}

/// The book an instruction broke off at: "don't show John".
fn last_book(text: &str) -> Option<&'static str> {
    let text = normalize(text);
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    (1..=words.len().min(3))
        .rev()
        .find_map(|n| canonical_book(&words[words.len() - n..].join(" ")))
}

fn fragments(context: &mut Context, text: &str, now: u64, interim: bool) -> Vec<ExplicitCitation> {
    // "Verses 3 to 5, and then 9 and 10": 9 and 10 are verses of their own,
    // not a new end for the range.
    if context.range_closed
        && let Some(added) = ADDED_VERSE.captures(text)
    {
        context.updated = now;
        let verse = string_to_number(&added[1]);
        return vec![ExplicitCitation::placed(
            context.book,
            context.chapter,
            verse,
            None,
        )];
    }
    let continuation = context.verse_start.filter(|_| {
        CONTINUATION.is_match(text) || (context.awaiting_range_end && NUMBER_FIRST.is_match(text))
    });
    let range_text = continuation.map_or_else(
        || text.to_owned(),
        |start| format!("{start} to {}", RANGE_LEAD.replace(text, "")),
    );
    let verse_word = VERSE_WORD.is_match(text);
    if !BARE_FRAGMENT.is_match(&range_text) && !VERSE_WORD.is_match(&range_text) {
        return Vec::new();
    }
    let Some(range) = RANGE.captures(&range_text) else {
        return Vec::new();
    };
    let verse_start = string_to_number(&range[1]);
    let verse_end = range.get(2).map(|m| string_to_number(m.as_str()));
    if interim && verse_end.is_none() && !verse_word {
        return Vec::new();
    }
    context.updated = now;
    let reference = ExplicitCitation::placed(context.book, context.chapter, verse_start, verse_end);
    if let Some(list) = LIST.captures(text) {
        let numbers: Vec<_> = DIGITS
            .find_iter(&list[1])
            .map(|m| string_to_number(m.as_str()))
            .collect();
        if numbers.len() > 2 || numbers[1] != numbers[0] + 1.0 {
            return numbers
                .into_iter()
                .map(|verse_start| ExplicitCitation {
                    verse_start,
                    verse_end: None,
                    ..reference.clone()
                })
                .collect();
        }
    }
    vec![reference]
}

/// The 7 of "next verse, verse 7".
fn next_verse_number(spoken: &str) -> Option<f64> {
    let rest = &spoken[NEXT_VERSE.find(spoken)?.end()..];
    let verse = VERSE.find(rest)?;
    Some(string_to_number(DIGITS.find(verse.as_str())?.as_str()))
}

/// Verses named together: each later one of the same chapter waits behind the
/// one before it. `added`: the first waits behind an earlier request too.
fn listed(
    references: Vec<ExplicitCitation>,
    added: bool,
    source: TranscriptKind,
    now: u64,
) -> Vec<CitationEmission> {
    let mut before: Option<(&str, f64, f64)> = None;
    references
        .into_iter()
        .map(|r| {
            let place = (r.book, r.chapter, r.verse_start);
            let joins = before.map_or(added, |b| (b.0, b.1) == (place.0, place.1) && b.2 < place.2);
            before = Some(place);
            CitationEmission {
                joins,
                ..CitationEmission::heard(r, source, now)
            }
        })
        .collect()
}

fn window_citations(text: &str) -> Vec<ExplicitCitation> {
    let mut citations = match_normalized(&normalize(text), true);
    citations.retain(|reference| VERSE_SIGNAL.is_match(&reference.source_text));
    citations
}

fn citation_shaped(text: &str, source: &str) -> bool {
    CHAPTER_WORD.is_match(source)
        || text.rfind(source).is_some_and(|at| {
            CITATION_END.is_match(&text[at + source.len()..]) || CITATION_LEAD.is_match(&text[..at])
        })
}

fn ambiguous(reference: &ExplicitCitation) -> bool {
    if reference.chapter != reference.verse_start
        || reference.verse_end.is_some()
        || DISAMBIGUATED.is_match(&reference.source_text)
    {
        return false;
    }
    let mut numbers = DIGITS.find_iter(&reference.source_text);
    match (numbers.next(), numbers.next(), numbers.next()) {
        (Some(first), Some(second), None) => {
            string_to_number(first.as_str()) == string_to_number(second.as_str())
        }
        _ => false,
    }
}

fn same_chapter(a: &ExplicitCitation, b: &ExplicitCitation) -> bool {
    a.book == b.book && a.chapter == b.chapter
}

fn contains(a: &ExplicitCitation, b: &ExplicitCitation) -> bool {
    same_chapter(a, b)
        && a.verse_start <= b.verse_start
        && a.verse_end.unwrap_or(a.verse_start) >= b.verse_end.unwrap_or(b.verse_start)
}

fn overlaps(a: &ExplicitCitation, b: &ExplicitCitation) -> bool {
    same_chapter(a, b)
        && a.verse_start <= b.verse_end.unwrap_or(b.verse_start)
        && b.verse_start <= a.verse_end.unwrap_or(a.verse_start)
}

pub(crate) fn utf16_prefix(text: &str, limit: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().take(limit).collect::<Vec<_>>())
}

fn utf16_suffix(text: &str, limit: usize) -> String {
    let text: Vec<_> = text.encode_utf16().collect();
    String::from_utf16_lossy(&text[text.len().saturating_sub(limit)..])
}
