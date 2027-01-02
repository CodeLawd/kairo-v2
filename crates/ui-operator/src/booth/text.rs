//! Pure helpers the booth views share: transcript highlighting, card states,
//! verse labels, timer text and key names. Ported from
//! `Operator.tsx`, `ProgramPanels.tsx` and `OperatorToolbar.tsx`.

use std::collections::HashSet;

use kairo_domain::program::format_clock;
use kairo_domain::scripture::{PlanMatch, ScriptureSuggestion, ScriptureVerse, SuggestionSource};

/// `TRIGGER_PHRASES`: words that usually lead into a reading.
pub const TRIGGER_PHRASES: [&str; 7] = [
    "turn your bibles to",
    "turn to",
    "let's read",
    "the scripture says",
    "the bible says",
    "it is written",
    "as it says in",
];

const NUMBER_WORDS: [&str; 28] = [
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
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
];

/// Character ranges of the references said in `lower`: "first john chapter
/// three verses one to four", "romans 5:8", "verse nine". The whole of it is
/// marked, so the eye finds the reference and not the word "chapter".
fn spoken_references(lower: &[char]) -> Vec<std::ops::Range<usize>> {
    let mut words: Vec<(std::ops::Range<usize>, String, bool)> = Vec::new();
    let mut at = 0;
    while at < lower.len() {
        if lower[at].is_whitespace() {
            at += 1;
            continue;
        }
        let end = (at..lower.len())
            .find(|&i| lower[i].is_whitespace())
            .unwrap_or(lower.len());
        let trimmed = (at..end)
            .rev()
            .find(|&i| lower[i].is_alphanumeric())
            .map_or(at, |i| i + 1);
        let word = lower[at..trimmed].iter().collect();
        words.push((at..trimmed, word, trimmed < end));
        at = end;
    }
    let number = |i: usize| {
        words.get(i).is_some_and(|(_, w, _)| {
            w.starts_with(|c: char| c.is_ascii_digit())
                || w.split('-').all(|part| NUMBER_WORDS.contains(&part))
        })
    };
    // The book's name, with "first" or "2" before it.
    let book = |i: usize| {
        let Some(name) = i.checked_sub(1).filter(|&b| {
            let (_, word, stop) = &words[b];
            !stop
                && ![
                    "the", "this", "that", "a", "next", "in", "and", "of", "to", "from", "at",
                ]
                .contains(&word.as_str())
                && word.chars().all(char::is_alphabetic)
        }) else {
            return i;
        };
        match name.checked_sub(1) {
            Some(n)
                if ["first", "second", "third", "1", "2", "3"].contains(&words[n].1.as_str()) =>
            {
                n
            }
            _ => name,
        }
    };
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = words[i].1.as_str();
        let start = match word {
            "chapter" | "chapters" if number(i + 1) => book(i),
            // "Isaiah forty verse thirty one" names the chapter by number alone.
            "verse" | "verses" if number(i + 1) => {
                let mut chapter = i;
                while chapter > 0 && number(chapter - 1) && !words[chapter - 1].2 {
                    chapter -= 1;
                }
                if chapter < i { book(chapter) } else { i }
            }
            _ if word.contains(':') && number(i) => book(i),
            _ => {
                i += 1;
                continue;
            }
        };
        let mut last = i;
        while !words[last].2 {
            let next = last + 1;
            let joins = words.get(next).is_some_and(|(_, w, stop)| {
                !stop && ["verse", "verses", "and", "to", "through"].contains(&w.as_str())
            });
            if number(next) {
                last = next;
            } else if joins && number(next + 1) {
                last = next + 1;
            } else {
                break;
            }
        }
        out.push(words[start].0.start..words[last].0.end);
        i = last + 1;
    }
    out
}

/// The transcript keeps its last 50 segments.
pub const MAX_SEGMENTS: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub id: String,
    pub trigger_text: String,
    pub reference: String,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextRun {
    Plain(String),
    Trigger(String),
    Scripture { text: String, reference: String },
}

#[derive(Clone, PartialEq)]
enum Style {
    Trigger,
    Scripture(String),
}

/// `buildRuns`: trigger phrases in bold teal, matched quotes tinted with
/// their reference. Works on characters, as the source did on UTF-16 units.
pub fn build_runs(text: &str, highlights: &[Highlight]) -> Vec<TextRun> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    // Lower-casing can change the length (rare letters); fall back to plain.
    if lower.len() != chars.len() {
        return vec![TextRun::Plain(text.into())];
    }
    let mut styles: Vec<Option<Style>> = vec![None; chars.len()];
    let find = |needle: &[char], from: usize| -> Option<usize> {
        if needle.is_empty() || needle.len() > lower.len() {
            return None;
        }
        (from..=lower.len() - needle.len()).find(|&i| lower[i..i + needle.len()] == *needle)
    };
    for phrase in TRIGGER_PHRASES {
        let needle: Vec<char> = phrase.chars().collect();
        let mut pos = 0;
        while let Some(at) = find(&needle, pos) {
            for style in styles.iter_mut().skip(at).take(needle.len()) {
                if style.is_none() {
                    *style = Some(Style::Trigger);
                }
            }
            pos = at + needle.len();
        }
    }
    for range in spoken_references(&lower) {
        styles[range].fill(Some(Style::Trigger));
    }
    for highlight in highlights {
        let needle: Vec<char> = highlight.trigger_text.to_lowercase().chars().collect();
        if let Some(at) = find(&needle, 0) {
            for style in styles.iter_mut().skip(at).take(needle.len()) {
                *style = Some(Style::Scripture(highlight.reference.clone()));
            }
        }
    }
    let mut runs = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let style = styles[i].clone();
        let mut j = i + 1;
        while j < chars.len() && styles[j] == style {
            j += 1;
        }
        let piece: String = chars[i..j].iter().collect();
        runs.push(match style {
            None => TextRun::Plain(piece),
            Some(Style::Trigger) => TextRun::Trigger(piece),
            Some(Style::Scripture(reference)) => TextRun::Scripture {
                text: piece,
                reference,
            },
        });
        i = j;
    }
    runs
}

/// A quote card's text with the words the speaker said marked, so an
/// operator sees why it matched. Long verses start a few words before the
/// match, behind an ellipsis, so a two-line card still shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct QuoteMatch {
    pub text: String,
    /// Byte ranges of `text` the speaker said.
    pub spans: Vec<std::ops::Range<usize>>,
}

/// Characters of verse text a card shows before the match must come into view.
const QUOTE_LEAD_CHARS: usize = 70;
/// Words kept before the match when the verse is trimmed.
const QUOTE_LEAD_WORDS: usize = 5;

fn quote_word(word: &str) -> String {
    let mut w: String = word
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    // "waters" and "water", "sayings" and "saying".
    if w.chars().count() > 3 && w.ends_with('s') {
        w.pop();
    }
    w
}

pub fn quote_match(verse: &str, spoken: &str) -> Option<QuoteMatch> {
    let words: Vec<(usize, usize, String)> = verse
        .split_whitespace()
        .map(|w| {
            let start = w.as_ptr() as usize - verse.as_ptr() as usize;
            (start, start + w.len(), quote_word(w))
        })
        .collect();
    let heard: Vec<String> = spoken.split_whitespace().map(quote_word).collect();
    let pairs: HashSet<(&str, &str)> = heard
        .windows(2)
        .filter(|p| !p[0].is_empty() && !p[1].is_empty())
        .map(|p| (p[0].as_str(), p[1].as_str()))
        .collect();
    let paired = |i: usize, j: usize| pairs.contains(&(words[i].2.as_str(), words[j].2.as_str()));
    let mut hit: Vec<bool> = (0..words.len())
        .map(|i| (i + 1 < words.len() && paired(i, i + 1)) || (i > 0 && paired(i - 1, i)))
        .collect();
    // Speakers drop articles: "drink waters" still says "drink the waters".
    for i in 0..words.len().saturating_sub(2) {
        if matches!(words[i + 1].2.as_str(), "the" | "a" | "an") && paired(i, i + 2) {
            hit[i..=i + 2].iter_mut().for_each(|h| *h = true);
        }
    }
    // Runs of two or more said words, with at least one that carries meaning.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if !hit[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < words.len() && hit[i] {
            i += 1;
        }
        let meaningful = words[start..i].iter().any(|w| w.2.chars().count() >= 4);
        if i - start >= 2 && meaningful {
            runs.push((start, i - 1));
        }
    }
    let first = runs.first()?.0;
    let (offset, prefix) = if words[first].0 > QUOTE_LEAD_CHARS && first > QUOTE_LEAD_WORDS {
        (words[first - QUOTE_LEAD_WORDS].0, "\u{2026} ")
    } else {
        (0, "")
    };
    let shift = |at: usize| at - offset + prefix.len();
    Some(QuoteMatch {
        text: format!("{prefix}{}", &verse[offset..]),
        spans: runs
            .iter()
            .map(|&(a, b)| shift(words[a].0)..shift(words[b].1))
            .collect(),
    })
}

/// `DetectionState`: the one state a detected verse shows, strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DetectionState {
    Live,
    Reading,
    Next,
}

pub fn detection_state(live: bool, reading: bool, up_next: bool) -> Option<DetectionState> {
    if live {
        Some(DetectionState::Live)
    } else if reading {
        Some(DetectionState::Reading)
    } else if up_next {
        Some(DetectionState::Next)
    } else {
        None
    }
}

/// `detectionSource`: where the verse came from.
pub fn detection_source(suggestion: &ScriptureSuggestion) -> Option<&'static str> {
    match suggestion.plan_match {
        Some(PlanMatch::Quote) => Some("Sermon · matched"),
        Some(_) => Some("From sermon"),
        None if suggestion.preloaded_next == Some(true) => Some("Preloaded"),
        None => None,
    }
}

/// `${book} ${chapter}:${verse}`.
pub fn verse_reference(verse: &ScriptureVerse) -> String {
    format!(
        "{} {}:{}",
        verse.book,
        number(verse.chapter),
        number(verse.verse)
    )
}

/// A whole number without `.0`, as JavaScript prints it.
pub fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.is_finite() {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// A verse chip's label in a queued passage: a step across a chapter keeps
/// its chapter, so "2:1" never reads as "1".
pub fn queue_chip_label(verse: &ScriptureVerse, first: Option<&ScriptureVerse>) -> String {
    if first.is_some_and(|first| first.chapter != verse.chapter) {
        format!("{}:{}", number(verse.chapter), number(verse.verse))
    } else {
        number(verse.verse)
    }
}

/// The same for a detected passage, read from the card's reference.
pub fn detected_chip_label(reference: &str, first_reference: Option<&str>) -> String {
    let tail = |r: &str| r.rsplit(' ').next().unwrap_or("").to_owned();
    let own = tail(reference);
    let mut parts = own.splitn(2, ':');
    let chapter = parts.next().unwrap_or("");
    let verse = parts.next().unwrap_or("");
    let first_chapter = first_reference
        .map(tail)
        .and_then(|t| t.split(':').next().map(str::to_owned));
    if !chapter.is_empty() && first_chapter.as_deref() != Some(chapter) {
        format!("{chapter}:{verse}")
    } else {
        verse.to_owned()
    }
}

/// `projectedIds`: on screen means this verse in this translation. The
/// wording decides; when no wording matches, the reference alone does.
pub fn projected_ids(
    projection: Option<&(String, String)>,
    suggestions: &[ScriptureSuggestion],
) -> HashSet<String> {
    let Some((reference, text)) = projection else {
        return HashSet::new();
    };
    // The program reports `John 3:16 (NKJV)` when the translation shows on
    // screen; the row holds `John 3:16`.
    let key = |r: &str| -> String {
        let r = r.trim();
        match r.rfind(" (") {
            Some(i) if r.ends_with(')') => r[..i].trim().to_owned(),
            _ => r.to_owned(),
        }
    };
    let live = key(reference);
    let same_reference: Vec<_> = suggestions
        .iter()
        .filter(|item| key(&item.reference) == live)
        .collect();
    let same_wording: Vec<_> = same_reference
        .iter()
        .filter(|item| {
            item.verses
                .first()
                .is_some_and(|verse| !verse.text.is_empty() && text.contains(&verse.text))
        })
        .copied()
        .collect();
    let chosen = if same_wording.is_empty() {
        same_reference
    } else {
        same_wording
    };
    chosen.into_iter().map(|item| item.id.clone()).collect()
}

/// `currentSlide` split into reference and text, or "Projected".
pub fn split_slide(slide: &str) -> (String, String) {
    // `/^(.*?\d+:\d+)\s*[\r\n]+([\s\S]+)$/`
    if let Some(line_break) = slide.find(['\r', '\n']) {
        let head = slide[..line_break].trim_end();
        let rest = slide[line_break..].trim_start_matches(['\r', '\n']);
        let ends_with_ref = head.rsplit_once(':').is_some_and(|(left, right)| {
            !right.is_empty()
                && right.bytes().all(|b| b.is_ascii_digit())
                && left.bytes().last().is_some_and(|b| b.is_ascii_digit())
        });
        if ends_with_ref && !rest.is_empty() {
            return (head.to_owned(), rest.to_owned());
        }
    }
    ("Projected".into(), slide.to_owned())
}

/// `pad2`.
pub fn pad2(value: i64) -> String {
    format!("{value:02}")
}

/// `formatTimerPadded`: `300` → `00:05:00`.
pub fn format_timer_padded(seconds: f64) -> String {
    let sign = if seconds < 0.0 { "-" } else { "" };
    let total = seconds.trunc().abs() as i64;
    format!(
        "{sign}{}:{}:{}",
        pad2(total / 3600),
        pad2((total % 3600) / 60),
        pad2(total % 60)
    )
}

/// `parseDuration`: `5:00`, `1:02:03` → seconds; `None` when not a time.
pub fn parse_duration(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').map(str::trim).collect();
    if parts.is_empty()
        || parts.len() > 3
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(parts.iter().fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().unwrap_or(0.0)
    }))
}

/// `formatTimeOfDay`: `17:00` → `5:00 PM`.
pub fn format_time_of_day(target: &str) -> String {
    let mut parts = target.split(':').map(|p| p.parse::<u32>().unwrap_or(0));
    let hours = parts.next().unwrap_or(0).min(23);
    let minutes = parts.next().unwrap_or(0).min(59);
    let time = chrono::NaiveTime::from_hms_opt(hours, minutes, 0).unwrap_or_default();
    format_clock(time)
}

/// `TimeOfDayField`'s write: a 12-hour reading stored back as `HH:MM`.
pub fn time_of_day(hour12: u32, minute: u32, pm: bool) -> String {
    let h24 = (hour12 % 12) + if pm { 12 } else { 0 };
    format!("{h24:02}:{minute:02}")
}

/// `TimeOfDayField`'s read: (hour 1–12, minute, pm).
pub fn read_time_of_day(value: &str) -> (u32, u32, bool) {
    let mut parts = value.split(':').map(|p| p.parse::<u32>().unwrap_or(0));
    let hours = parts.next().unwrap_or(0);
    let minutes = parts.next().unwrap_or(0);
    let hour12 = if hours % 12 == 0 { 12 } else { hours % 12 };
    (hour12, minutes, hours >= 12)
}

/// `displayPlanTitle`: `sunday_morning-notes` → `sunday morning notes`.
pub fn display_plan_title(title: &str) -> String {
    title
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `hexOr`.
pub fn hex_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    let ok = value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if ok { value } else { fallback }
}

/// A suggestion the operator made (queue, preload, sermon list, search).
pub fn manual_suggestion(
    id: String,
    reference: String,
    verses: Vec<ScriptureVerse>,
    translation: String,
) -> ScriptureSuggestion {
    ScriptureSuggestion {
        cache_source: None,
        quote_corpus_version: None,
        quote_evidence: None,
        quote_revision: None,
        retracted: None,
        provisional: None,
        suggestion_only: None,
        ambiguous: None,
        id,
        trigger_text: reference.clone(),
        reference,
        verses,
        translation,
        confidence: 1.0,
        source: SuggestionSource::Manual,
        passage_id: None,
        passage_reference: None,
        passage_index: None,
        passage_length: None,
        correlation_id: None,
        preloaded_next: None,
        plan_id: None,
        plan_item_id: None,
        plan_match: None,
        requested_translation: None,
        extra: Default::default(),
    }
}

/// Electron prefixes main-process errors; the operator only needs the message.
pub fn strip_ipc_prefix(message: &str) -> String {
    let prefix = "Error invoking remote method '";
    if let Some(rest) = message.strip_prefix(prefix)
        && let Some((_, tail)) = rest.split_once("': ")
    {
        return tail.strip_prefix("Error: ").unwrap_or(tail).to_owned();
    }
    message.to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_quote_marks_what_was_said_and_brings_it_into_view() {
        let verse = "Do not listen to Hezekiah; for thus says the king of Assyria: Make peace with me by a present and come out to me; and every one of you eat from his own vine and every one from his own fig tree, and every one of you drink the waters of his own cistern;";
        let m = quote_match(
            verse,
            "and drink waters from your own cistern and running water",
        )
        .unwrap();
        assert!(m.text.starts_with('\u{2026}'), "{}", m.text);
        let said: Vec<&str> = m.spans.iter().map(|r| &m.text[r.clone()]).collect();
        assert_eq!(said, ["drink the waters", "own cistern;"]);
    }

    #[test]
    fn a_short_verse_is_not_trimmed_and_noise_is_not_marked() {
        let verse = "Drink water from your own cistern, And running water from your own well.";
        let m = quote_match(verse, "drink water from your own cistern").unwrap();
        assert_eq!(m.text, verse);
        assert_eq!(
            &m.text[m.spans[0].clone()],
            "Drink water from your own cistern,"
        );
        assert_eq!(quote_match(verse, "of the and to"), None);
    }

    use super::*;

    fn verse(chapter: f64, n: f64) -> ScriptureVerse {
        ScriptureVerse {
            book: "John".into(),
            chapter,
            verse: n,
            text: format!("text {n}"),
            extra: Default::default(),
        }
    }

    #[test]
    fn runs_mark_triggers_and_quotes() {
        let highlight = Highlight {
            id: "s".into(),
            trigger_text: "God so loved".into(),
            reference: "John 3:16".into(),
            confidence: 0.9,
        };
        let runs = build_runs("Turn to John, for God so loved the world", &[highlight]);
        assert_eq!(runs[0], TextRun::Trigger("Turn to".into()));
        assert_eq!(runs[1], TextRun::Plain(" John, for ".into()));
        assert_eq!(
            runs[2],
            TextRun::Scripture {
                text: "God so loved".into(),
                reference: "John 3:16".into()
            }
        );
        assert_eq!(runs[3], TextRun::Plain(" the world".into()));
        assert!(build_runs("", &[]).is_empty());
    }

    #[test]
    fn a_spoken_reference_is_marked_whole() {
        let marked = |text: &str| -> Vec<String> {
            build_runs(text, &[])
                .into_iter()
                .filter_map(|run| match run {
                    TextRun::Trigger(t) => Some(t),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            marked("This morning it is John chapter three verse sixteen."),
            ["John chapter three verse sixteen"]
        );
        assert_eq!(
            marked("In First John chapter 4, verses eight and nine. And two more"),
            ["First John chapter 4", "verses eight and nine"]
        );
        assert_eq!(marked("See Romans 5:8 for that"), ["Romans 5:8"]);
        assert_eq!(
            marked("And Isaiah forty verse thirty one says"),
            ["Isaiah forty verse thirty one"]
        );
        assert_eq!(marked("The next chapter of our lives, a verse"), [""; 0]);
    }

    #[test]
    fn states_and_sources() {
        assert_eq!(
            detection_state(true, true, true),
            Some(DetectionState::Live)
        );
        assert_eq!(
            detection_state(false, true, true),
            Some(DetectionState::Reading)
        );
        assert_eq!(
            detection_state(false, false, true),
            Some(DetectionState::Next)
        );
        assert_eq!(detection_state(false, false, false), None);
        let mut s = manual_suggestion("a".into(), "John 1:1".into(), vec![], "KJV".into());
        assert_eq!(detection_source(&s), None);
        s.preloaded_next = Some(true);
        assert_eq!(detection_source(&s), Some("Preloaded"));
        s.plan_match = Some(PlanMatch::Reference);
        assert_eq!(detection_source(&s), Some("From sermon"));
        s.plan_match = Some(PlanMatch::Quote);
        assert_eq!(detection_source(&s), Some("Sermon · matched"));
    }

    #[test]
    fn chip_labels_keep_a_changed_chapter() {
        assert_eq!(
            queue_chip_label(&verse(1.0, 2.0), Some(&verse(1.0, 1.0))),
            "2"
        );
        assert_eq!(
            queue_chip_label(&verse(2.0, 1.0), Some(&verse(1.0, 51.0))),
            "2:1"
        );
        assert_eq!(detected_chip_label("John 1:5", Some("John 1:4")), "5");
        assert_eq!(detected_chip_label("John 2:1", Some("John 1:51")), "2:1");
        assert_eq!(detected_chip_label("1 John 2:1", Some("1 John 2:1")), "1");
    }

    #[test]
    fn projection_prefers_wording() {
        let mut kjv = manual_suggestion(
            "k".into(),
            "John 1:1".into(),
            vec![verse(1.0, 1.0)],
            "KJV".into(),
        );
        kjv.verses[0].text = "In the beginning was the Word".into();
        let mut niv = kjv.clone();
        niv.id = "n".into();
        niv.verses[0].text = "In the beginning was the Word, NIV".into();
        let projection = (
            "John 1:1".to_owned(),
            "In the beginning was the Word".to_owned(),
        );
        let ids = projected_ids(Some(&projection), &[kjv.clone(), niv.clone()]);
        assert_eq!(ids, HashSet::from(["k".to_owned()]));
        // Reformatted text: the reference decides.
        let projection = ("John 1:1".to_owned(), "IN THE BEGINNING".to_owned());
        assert_eq!(
            projected_ids(Some(&projection), &[kjv.clone(), niv]).len(),
            2
        );
        assert!(projected_ids(None, &[]).is_empty());
        // The screen shows the translation after the reference.
        let projection = (
            "John 1:1 (KJV)".to_owned(),
            "In the beginning was the Word".to_owned(),
        );
        assert_eq!(
            projected_ids(Some(&projection), &[kjv]),
            HashSet::from(["k".to_owned()])
        );
    }

    #[test]
    fn slides_split_on_a_reference_line() {
        assert_eq!(
            split_slide("John 3:16\nFor God so loved"),
            ("John 3:16".into(), "For God so loved".into())
        );
        assert_eq!(
            split_slide("Amazing grace\nhow sweet"),
            ("Projected".into(), "Amazing grace\nhow sweet".into())
        );
    }

    #[test]
    fn timer_text() {
        assert_eq!(format_timer_padded(300.0), "00:05:00");
        assert_eq!(format_timer_padded(-61.5), "-00:01:01");
        assert_eq!(format_timer_padded(3723.0), "01:02:03");
        assert_eq!(parse_duration("5:00"), Some(300.0));
        assert_eq!(parse_duration("1:02:03"), Some(3723.0));
        assert_eq!(parse_duration(" 90 "), Some(90.0));
        assert_eq!(parse_duration("1:2:3:4"), None);
        assert_eq!(parse_duration("a:00"), None);
        assert_eq!(parse_duration(""), None);
        assert_eq!(parse_duration("1234"), None);
        assert_eq!(format_time_of_day("17:00"), "5:00 PM");
        assert_eq!(time_of_day(12, 5, false), "00:05");
        assert_eq!(time_of_day(12, 0, true), "12:00");
        assert_eq!(time_of_day(5, 30, true), "17:30");
        assert_eq!(read_time_of_day("00:05"), (12, 5, false));
        assert_eq!(read_time_of_day("17:30"), (5, 30, true));
    }

    #[test]
    fn small_text_helpers() {
        assert_eq!(
            display_plan_title("sunday_morning--notes "),
            "sunday morning notes"
        );
        assert_eq!(hex_or("#a0B1c2", "#fff"), "#a0B1c2");
        assert_eq!(hex_or("red", "#ffffff"), "#ffffff");
        assert_eq!(
            strip_ipc_prefix(
                "Error invoking remote method 'scripture:retranslate': Error: NIV isn't available"
            ),
            "NIV isn't available"
        );
        assert_eq!(strip_ipc_prefix("plain"), "plain");
        assert_eq!(number(3.0), "3");
    }
}
