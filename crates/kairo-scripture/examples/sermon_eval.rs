//! Scores scripture detection on timestamped sermon transcripts (plan 012).
//!
//! ```sh
//! cargo run -p kairo-scripture --example sermon_eval -- sermons/*.jsonl
//! DEEPSEEK_API_KEY=… cargo run -p kairo-scripture --example sermon_eval -- \
//!     --send-speech-to-deepseek sermons/*.jsonl
//! ```
//!
//! One JSON object a line, in time order: speech as Kairo heard it, and
//! what should have gone on screen.
//!
//! ```json
//! {"atMs":1200,"kind":"interim","text":"turn to Romans eight"}
//! {"atMs":2100,"kind":"final","text":"Turn to Romans 8:28."}
//! {"atMs":2100,"expect":"Romans 8:28","withinMs":5000}
//! ```
//!
//! `atMs` of an expectation is the first moment the speech was sufficient:
//! showing the verse earlier counts as false. Without the flag nothing leaves
//! this computer; with it, unplaced speech goes to DeepSeek, so use only
//! recordings the speaker allowed that for.
//!
//! Files without expected outcomes print a decision trace. A detection is not
//! proof of a displayed slide. Add --quotes to search the bundled Bible on
//! finals. This simulates quote resolution synchronously, without follow-along,
//! licensed packs or the live operator's screen state.

use futures_util::future::BoxFuture;
use kairo_domain::cloud::ManagedRequest;
use kairo_scripture::citation::{ExplicitCitation, canonical_book};
use kairo_scripture::live_detector::{
    CitationEmission, LiveCitationDetector, TranscriptEvent, TranscriptKind,
};
use kairo_scripture::model_detector::{
    ManagedDetectorTransport, ManagedModelDetector, ModelConfig, ModelDetection, ModelError,
    ModelOutcome, ModelQueue, ModelWork,
};
use kairo_scripture::quote::{
    fresh_speech_supports, match_global_quote, retrieval::retrieve_global_quote,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use tokio::sync::watch;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Line {
    at_ms: u64,
    kind: Option<TranscriptKind>,
    text: Option<String>,
    expect: Option<String>,
    expect_card: Option<String>,
    within_ms: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Arm {
    Before,
    Local,
    Managed,
    Context,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Before => "references only",
            Self::Local => "local instructions",
            Self::Managed => "+ DeepSeek today",
            Self::Context => "+ DeepSeek with context",
        }
    }
}

/// DeepSeek itself, as the Kairo server calls it.
struct DeepSeek {
    client: reqwest::Client,
    key: String,
    requests: AtomicU64,
    tokens: AtomicU64,
}

impl ManagedDetectorTransport for &DeepSeek {
    fn request(&self, request: ManagedRequest) -> BoxFuture<'_, Result<Value, ModelError>> {
        Box::pin(async move {
            let failed = |status, e: String| ModelError::gateway(status, e);
            self.requests.fetch_add(1, Ordering::Relaxed);
            let body = request.body.unwrap_or_default().to_string();
            let response = self
                .client
                .post("https://api.deepseek.com/chat/completions")
                .bearer_auth(&self.key)
                .header("content-type", "application/json")
                .body(body)
                .send()
                .await
                .map_err(|e| failed(None, e.to_string()))?;
            let status = response.status().as_u16();
            let text = response
                .text()
                .await
                .map_err(|e| failed(None, e.to_string()))?;
            if status >= 400 {
                return Err(failed(Some(status), text));
            }
            let answer: Value =
                serde_json::from_str(&text).map_err(|e| failed(Some(502), e.to_string()))?;
            let used = answer["usage"]["total_tokens"].as_u64().unwrap_or(0);
            self.tokens.fetch_add(used, Ordering::Relaxed);
            Ok(answer)
        })
    }
}

#[derive(Default)]
struct Score {
    expected: usize,
    correct: usize,
    false_displays: usize,
    repeats: usize,
    /// Expected verses only offered as a card.
    suggested: usize,
    false_cards: usize,
    expected_cards: usize,
    correct_cards: usize,
    late: usize,
    failed: usize,
    delays: Vec<u64>,
    ms: u64,
}

fn name(e: &CitationEmission) -> String {
    let r = &e.reference;
    let end = r
        .verse_end
        .map_or_else(String::new, |end| format!("-{end}"));
    format!("{} {}:{}{end}", r.book, r.chapter, r.verse_start)
}

fn bundled_bible() -> Connection {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/bible.db");
    Connection::open_with_flags(
        format!("file:{path}?immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .expect("open bundled Bible for quote replay")
}

#[derive(Default)]
struct QuoteWindow {
    recent: String,
    last: u64,
    cards: Vec<(u64, String)>,
}

impl QuoteWindow {
    fn search(
        &mut self,
        db: &Connection,
        rules: &mut LiveCitationDetector,
        at: u64,
        text: &str,
        labelled: bool,
    ) -> bool {
        if at.saturating_sub(self.last) > 12_000 {
            self.recent.clear();
        }
        self.last = at;
        if !self.recent.is_empty() {
            self.recent.push(' ');
        }
        self.recent.push_str(text);
        if let Some((i, ch)) = self.recent.char_indices().rev().nth(1200) {
            self.recent.drain(..i + ch.len_utf8());
        }
        let candidates = retrieve_global_quote(db, &self.recent).expect("search bundled Bible");
        let mut matches = match_global_quote(&self.recent, &candidates, None);
        if self.recent != text {
            matches.retain(|m| fresh_speech_supports(text, &m.candidate.text));
        }
        if let [one] = matches.as_slice()
            && !one.ambiguous
            && let Some(book) = canonical_book(&one.candidate.book.to_lowercase())
        {
            rules.note_quoted(
                ExplicitCitation::placed(book, one.candidate.chapter, one.candidate.verse, None),
                at,
            );
        }
        for m in &matches {
            let v = &m.candidate;
            let reference = format!("{} {}:{}", v.book, v.chapter, v.verse);
            if labelled {
                self.cards.push((at, reference));
            } else {
                println!("    {:>7}s quote card {reference}", at / 1000);
            }
        }
        !matches.is_empty()
    }
}

async fn replay(
    lines: &[Line],
    arm: Arm,
    deepseek: Option<impl ManagedDetectorTransport>,
    bible: Option<&Connection>,
    score: &mut Score,
) {
    let mut rules = LiveCitationDetector::default();
    rules.set_context_aware(arm != Arm::Before);
    let mut queue = ModelQueue::default();
    let mut quotes = QuoteWindow::default();
    let mut model = deepseek
        .filter(|_| matches!(arm, Arm::Managed | Arm::Context))
        .map(|d| ManagedModelDetector::new(d, ModelConfig::default()));
    // An answer, and when the service would have had it.
    let mut answer: Option<(u64, ModelWork, Vec<ModelDetection>)> = None;
    let mut shown: Vec<(u64, String)> = Vec::new();
    let mut cards: Vec<(u64, String)> = Vec::new();
    let labelled = lines
        .iter()
        .any(|l| l.expect.is_some() || l.expect_card.is_some());
    let mut note = |at: u64, found: Vec<CitationEmission>| {
        for e in found {
            if !labelled {
                let decision = if !e.displays() {
                    "card"
                } else if e.joins {
                    "queued"
                } else {
                    "request"
                };
                println!("    {:>7}s {decision} {}", at / 1000, name(&e));
            } else if e.displays() && !e.joins {
                shown.push((at, name(&e)));
            } else {
                cards.push((at, name(&e)));
            }
        }
    };
    let (_keep, cancel) = watch::channel(false);
    let end = lines
        .iter()
        .rev()
        .find(|l| l.kind.is_some())
        .map_or(0, |l| l.at_ms);
    // An annotation is never a clock tick. Process actual deadlines between
    // speech events, including throttled work after the last utterance.
    let mut speech = lines
        .iter()
        .filter_map(|l| Some((l.at_ms, l.kind?, l.text.as_deref()?)))
        .peekable();
    let mut now = 0;
    loop {
        let next = speech.peek().map(|l| l.0);
        let due = rules.next_due_ms();
        let response = answer.as_ref().map(|a| a.0);
        let start = model
            .as_ref()
            .and_then(|_| queue.next_due_ms())
            .map(|t| t.max(now));
        let Some(at) = [next, due, response, start].into_iter().flatten().min() else {
            break;
        };
        now = at;
        if due == Some(at) {
            queue.clear();
            note(at, rules.advance_to(at));
        } else if response == Some(at) {
            let (_, work, found) = answer.take().unwrap();
            queue.complete();
            score.late += usize::from(work.generation != rules.generation());
            note(at, rules.publish_model_result(&work, found, &[], at));
        } else if next == Some(at) {
            let (_, kind, text) = speech.next().unwrap();
            let before = rules.generation();
            let found = rules.process(TranscriptEvent {
                at_ms: at,
                kind,
                text,
                audio_epoch: Some(1),
            });
            let claimed = !found.is_empty()
                || rules.handled_instruction()
                || before != rules.generation()
                || rules.next_due_ms().is_some();
            note(at, found);
            if before != rules.generation() {
                queue.clear();
            }
            if kind == TranscriptKind::Final
                && let Some(db) = bible
            {
                if claimed {
                    quotes.recent.clear();
                } else if quotes.search(db, &mut rules, at, text, labelled) {
                    continue;
                }
            }
            if let Some(mut transcript) = rules.take_unresolved() {
                transcript.context = (arm == Arm::Context).then(|| rules.model_context());
                queue.submit(ModelWork {
                    transcript,
                    generation: rules.generation(),
                });
            }
        } else {
            let work = queue.take_ready(at).expect("due request");
            let asked = Instant::now();
            let outcome = model.as_mut().unwrap().run(&work, cancel.clone()).await;
            let due = at.saturating_add(asked.elapsed().as_millis() as u64);
            let found = match outcome {
                ModelOutcome::Parsed(found) => found,
                _ => {
                    score.failed += 1;
                    Vec::new()
                }
            };
            answer = Some((due, work, found));
        }
    }

    if !labelled {
        println!("  No expected outcomes supplied. Skipping accuracy scoring.");
        return;
    }
    cards.extend(quotes.cards);
    let mut used = vec![false; shown.len()];
    for line in lines {
        let until = line.at_ms.saturating_add(line.within_ms.unwrap_or(5_000));
        let timely = |at: u64| (line.at_ms..=until).contains(&at);
        if let Some(expected) = &line.expect_card {
            score.expected_cards += 1;
            if let Some(i) = cards
                .iter()
                .position(|(at, v)| v == expected && timely(*at))
            {
                cards.remove(i);
                score.correct_cards += 1;
            }
        }
        let Some(expect) = &line.expect else { continue };
        score.expected += 1;
        if let Some(i) =
            (0..shown.len()).find(|i| !used[*i] && shown[*i].1 == *expect && timely(shown[*i].0))
        {
            used[i] = true;
            score.correct += 1;
            score.delays.push(shown[i].0 - line.at_ms);
        } else {
            let offered = cards.iter().position(|(at, v)| v == expect && timely(*at));
            if let Some(i) = offered {
                cards.remove(i);
                score.suggested += 1;
            }
            println!(
                "    {:>7}s missed {expect}{}",
                line.at_ms / 1000,
                if offered.is_some() { " (offered)" } else { "" }
            );
        }
    }
    for (i, (at, verse)) in shown.iter().enumerate().filter(|(i, _)| !used[*i]) {
        let repeat = shown[..i].last().is_some_and(|before| before.1 == *verse);
        if repeat {
            score.repeats += 1;
        } else {
            score.false_displays += 1;
        }
        let kind = if repeat { "again" } else { "wrongly" };
        println!("    {:>7}s showed {verse} {kind}", at / 1000);
    }
    score.false_cards += cards.len();
    score.ms += end;
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (mut flags, files): (Vec<_>, Vec<_>) =
        std::env::args().skip(1).partition(|a| a.starts_with("--"));
    assert!(!files.is_empty(), "name at least one .jsonl transcript");
    let bible = flags.iter().any(|f| f == "--quotes").then(bundled_bible);
    flags.retain(|f| f != "--quotes");
    let send = match flags.as_slice() {
        [] => false,
        [flag] if flag == "--send-speech-to-deepseek" => true,
        _ => panic!("supported flags are --quotes and --send-speech-to-deepseek"),
    };
    let deepseek = send.then(|| DeepSeek {
        client: reqwest::Client::new(),
        key: std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY"),
        requests: AtomicU64::new(0),
        tokens: AtomicU64::new(0),
    });
    let sermons: Vec<(String, Vec<Line>)> = files
        .into_iter()
        .map(|file| {
            let lines: Vec<Line> = std::fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("{file}: {e}"))
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
                .map(|(n, l)| {
                    serde_json::from_str(l).unwrap_or_else(|e| panic!("{file}:{}: {e}", n + 1))
                })
                .collect();
            assert!(
                lines.is_sorted_by_key(|l| l.at_ms),
                "{file}: lines are not in time order"
            );
            (file, lines)
        })
        .collect();

    let arms = [Arm::Before, Arm::Local, Arm::Managed, Arm::Context];
    for arm in arms.iter().take(if send { 4 } else { 2 }) {
        println!("\n{}", arm.name());
        let mut score = Score::default();
        let before = deepseek.as_ref().map_or((0, 0), |d| {
            (
                d.requests.load(Ordering::Relaxed),
                d.tokens.load(Ordering::Relaxed),
            )
        });
        for (file, lines) in &sermons {
            println!("  {file}");
            replay(lines, *arm, deepseek.as_ref(), bible.as_ref(), &mut score).await;
        }
        if score.expected == 0 && score.expected_cards == 0 {
            continue;
        }
        score.delays.sort_unstable();
        let hours = score.ms.max(1) as f64 / 3_600_000.0;
        println!(
            "  {} of {} shown, {} more offered, median {} ms after the words",
            score.correct,
            score.expected,
            score.suggested,
            score.delays.get(score.delays.len() / 2).unwrap_or(&0),
        );
        println!(
            "  {} false displays ({:.1} an hour), {} repeats, {} false cards",
            score.false_displays,
            score.false_displays as f64 / hours,
            score.repeats,
            score.false_cards,
        );
        if score.expected_cards > 0 {
            println!(
                "  {} of {} expected cards offered",
                score.correct_cards, score.expected_cards
            );
        }
        if let Some(d) = deepseek
            .as_ref()
            .filter(|_| matches!(arm, Arm::Managed | Arm::Context))
        {
            println!(
                "  {:.0} requests and {:.0} tokens an hour, {} answers late, {} unusable",
                (d.requests.load(Ordering::Relaxed) - before.0) as f64 / hours,
                (d.tokens.load(Ordering::Relaxed) - before.1) as f64 / hours,
                score.late,
                score.failed,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Offline<'a>(&'a AtomicU64);

    impl ManagedDetectorTransport for Offline<'_> {
        fn request(&self, _: ManagedRequest) -> BoxFuture<'_, Result<Value, ModelError>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(serde_json::json!({"choices":[{"message":{"content":"[]"}}]})) })
        }
    }

    #[tokio::test]
    async fn synthetic_service_displays_only_requests_and_queues_held_verses() {
        let lines: Vec<Line> = include_str!("../tests/fixtures/sermon-replay/synthetic.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let mut score = Score::default();
        replay(&lines, Arm::Local, None::<&DeepSeek>, None, &mut score).await;
        assert_eq!(score.correct, score.expected);
        assert_eq!(score.correct_cards, score.expected_cards);
        assert_eq!(score.false_cards + score.false_displays + score.repeats, 0);
    }

    #[tokio::test]
    async fn the_next_verse_can_follow_a_quote_across_final_segments() {
        let lines: Vec<Line> = [
            r#"{"atMs":1000,"kind":"final","text":"What does this say? Train up a child?"}"#,
            r#"{"atMs":3000,"kind":"final","text":"In the way he should go when he's old?"}"#,
            r#"{"atMs":3000,"expectCard":"Proverbs 22:6"}"#,
            r#"{"atMs":7000,"kind":"final","text":"Next verse, verse seven."}"#,
            r#"{"atMs":7000,"expect":"Proverbs 22:7"}"#,
        ]
        .iter()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
        let mut score = Score::default();
        replay(
            &lines,
            Arm::Local,
            None::<&DeepSeek>,
            Some(&bundled_bible()),
            &mut score,
        )
        .await;
        assert_eq!(score.correct_cards, 1);
        assert_eq!(score.correct, 1);
        assert_eq!(score.false_displays, 0);
    }

    #[tokio::test]
    async fn requests_start_between_lines_and_after_the_last_line() {
        let requests = AtomicU64::default();
        let lines = [
            (2000, "Blessed are the poor in spirit"),
            (
                2100,
                "As Paul writes, nothing can separate us from the love of God",
            ),
        ]
        .map(|(at_ms, text)| Line {
            at_ms,
            text: Some(text.into()),
            kind: Some(TranscriptKind::Final),
            expect: None,
            expect_card: None,
            within_ms: None,
        });
        let mut score = Score::default();
        replay(
            &lines,
            Arm::Managed,
            Some(Offline(&requests)),
            None,
            &mut score,
        )
        .await;
        assert_eq!(requests.load(Ordering::Relaxed), 2);
        assert_eq!(score.failed, 0);
    }
}
