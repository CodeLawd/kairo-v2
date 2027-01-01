//! Operator-only suggestions for a damaged book name in a numbered citation.
use crate::{
    citation::{ExplicitCitation, canonical_book},
    service::QuoteCandidate,
    verse_bounds::{VERSE_COUNTS, is_valid_scripture_reference},
};
use regex::Regex;
use std::sync::LazyLock;

// The final reference must consume the end of the utterance. Bare numbers
// require two adjacent readings with different spellings and identical bounds.
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:^|[ .,!?:]+)(?:(first|second|third|1st|2nd|3rd|[123]) +)?([a-z]{4,18}) +(chapter +)?([0-9]{1,3}|to|two)( *: *|,? +(?:verses? +)?)([0-9]{1,3})(?: *(?:to|through|-) *([0-9]{1,3}))?[.!?, ]*$"
).unwrap()
});

struct Call<'a> {
    ordinal: &'a str,
    name: String,
    bounds: (u32, u32, Option<u32>),
    explicit: bool,
    before: &'a str,
}

fn parse(text: &str) -> Option<Call<'_>> {
    let c = CALL.captures(text)?;
    let ordinal = match c.get(1).map(|m| m.as_str().to_ascii_lowercase()).as_deref() {
        None => "",
        Some("1" | "first" | "1st") => "1",
        Some("2" | "second" | "2nd") => "2",
        _ => "3",
    };
    let name = c[2].to_ascii_lowercase();
    if canonical_book(&name).is_some()
        || canonical_book(&format!("{ordinal} {name}")).is_some()
        || matches!(
            name.as_str(),
            "chapter" | "verse" | "verses" | "number" | "from" | "read" | "through"
        )
    {
        return None;
    }
    let chapter = c[4].parse().unwrap_or(2);
    let start = c[6].parse().ok()?;
    let end = c.get(7).and_then(|m| m.as_str().parse().ok());
    if end.is_some_and(|n| n <= start) {
        return None;
    }
    let explicit = c[5].contains(':') || c[5].trim().starts_with("verse") || c.get(3).is_some();
    Some(Call {
        ordinal,
        name,
        bounds: (chapter, start, end),
        explicit,
        before: &text[..c.get(0)?.start()],
    })
}

// Fold common consonant substitutions and vowel changes. Keep the ordinal
// separate so a sound-alike can never supply a missing "first" or "second".
fn sounds(name: &str) -> String {
    let mut key = String::new();
    let mut previous = None;
    for ch in name
        .to_ascii_lowercase()
        .replace("ph", "f")
        .replace("ge", "je")
        .replace("gi", "ji")
        .replace("tion", "shun")
        .chars()
    {
        let sound = match ch {
            'd' | 't' => 't',
            'c' | 'k' | 'q' => 'k',
            's' | 'z' => 's',
            'f' | 'v' => 'f',
            'b' | 'p' => 'p',
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h' => {
                previous = None;
                continue;
            }
            other => other,
        };
        if previous != Some(sound) {
            key.push(sound)
        }
        previous = Some(sound);
    }
    key
}

struct Book {
    canonical: &'static str,
    ordinal: &'static str,
    name: &'static str,
    key: String,
}

static BOOKS: LazyLock<Vec<Book>> = LazyLock::new(|| {
    VERSE_COUNTS
        .iter()
        .map(|&(canonical, _)| {
            let (ordinal, name) = canonical
                .split_once(' ')
                .filter(|(n, _)| n.len() == 1)
                .unwrap_or(("", canonical));
            Book {
                canonical,
                ordinal,
                name,
                key: sounds(name),
            }
        })
        .collect()
});

fn matches(book: &Book, call: &Call, key: &str, repeated: bool) -> bool {
    if call.ordinal != book.ordinal
        || call.name.len().abs_diff(book.name.len()) > 2
        || book.key.len() < 2
    {
        return false;
    }
    if key == book.key {
        return true;
    }
    // Allow one extra consonant only with independent corroboration.
    repeated
        && book.key.len() >= 3
        && key.len() == book.key.len() + 1
        && key.starts_with(&book.key[..1])
        && key.ends_with(&book.key[book.key.len() - 1..])
        && (1..key.len() - 1).any(|i| key[..i] == book.key[..i] && key[i + 1..] == book.key[i..])
}

pub(super) enum Recovery {
    Wait,
    Chapter,
    Suggest(ExplicitCitation),
}

pub(super) fn recover(spoken: &str, recent: &str) -> Option<Recovery> {
    let spoken = spoken.trim_end_matches(['.', ',', '!', '?', ' ']);
    if spoken.len() > 192
        || !(spoken.ends_with(|c: char| c.is_ascii_digit()) || spoken.ends_with(" verse"))
    {
        return None;
    }
    let prior = recent.get(recent.len().saturating_sub(192)..).unwrap_or("");
    // A partial chapter can otherwise inherit the previous book before
    // the verse arrives. Test only the word immediately before "chapter".
    if let Some((prefix, number)) = spoken.rsplit_once(" chapter ")
        && number.trim_end_matches(" verse").parse::<u32>().is_ok()
        && let Some(name) = prefix.split_whitespace().next_back()
        && name.len() >= 4
        && canonical_book(name).is_none()
    {
        let key = sounds(name);
        if key.len() >= 2 && BOOKS.iter().any(|b| b.key == key) {
            return Some(Recovery::Chapter);
        }
    }
    let joined;
    let call = if let Some(call) = parse(spoken) {
        call
    } else {
        if prior.is_empty()
            || !(spoken.starts_with(|c: char| c.is_ascii_digit()) || spoken.starts_with("verse "))
        {
            return None;
        }
        joined = format!("{prior} {spoken}");
        parse(&joined)?
    };
    let previous = if call.explicit {
        None
    } else {
        let first = parse(if call.before.is_empty() {
            prior
        } else {
            call.before
        })?;
        if first.name == call.name || first.ordinal != call.ordinal || first.bounds != call.bounds {
            return None;
        }
        Some(first)
    };
    let key = sounds(&call.name);
    let first_key = previous.as_ref().map(|p| sounds(&p.name));
    let mut candidates = BOOKS.iter().filter(|book| {
        matches(book, &call, &key, previous.is_some())
            && previous
                .as_ref()
                .zip(first_key.as_ref())
                .is_none_or(|(p, k)| matches(book, p, k, true))
    });
    let Some(candidate) = candidates.next() else {
        return (call.explicit && key.len() >= 2 && BOOKS.iter().any(|b| b.key == key))
            .then_some(Recovery::Wait);
    };
    let book = candidate.canonical;
    if candidates.next().is_some() {
        return Some(Recovery::Wait);
    }
    let (chapter, start, end) = call.bounds;
    let (chapter, verse_start, verse_end) = (chapter.into(), start.into(), end.map(f64::from));
    if !is_valid_scripture_reference(book, chapter, verse_start, verse_end) {
        return Some(Recovery::Wait);
    }
    Some(Recovery::Suggest(ExplicitCitation {
        book,
        chapter,
        verse_start,
        verse_end,
        source_text: spoken.to_owned(),
    }))
}

pub type ParallelSource<'a> = dyn FnMut(u32, u32) -> Vec<QuoteCandidate> + 'a;

#[derive(Clone)]
pub(crate) struct BookCheck {
    started: u64,
    heard: Vec<String>,
    candidates: Vec<QuoteCandidate>,
    original: Option<&'static str>,
}

// Keep the numbers independent of the book recognizer. A wrong but valid
// book can otherwise prevent the quoted text from being checked at all.
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(?:chapter\s+)?([1-9][0-9]{0,2})(?:\s*[:,.]\s*|\s+(?:and\s+)?verses?\s+)(?:verses?\s+)?([1-9][0-9]{0,2})\b"
).unwrap()
});

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn corroborates(heard: &[String], verse: &str) -> bool {
    let text = words(verse);
    // A shared phrase plus distinctive vocabulary. Repeating a common
    // expression or a single name is insufficient.
    let mut distinct = std::collections::HashSet::new();
    for word in &text {
        if word.len() >= 4
            && !matches!(
                word.as_str(),
                "that"
                    | "they"
                    | "their"
                    | "them"
                    | "this"
                    | "with"
                    | "have"
                    | "from"
                    | "said"
                    | "unto"
                    | "shall"
                    | "were"
                    | "will"
                    | "which"
                    | "when"
                    | "there"
                    | "thou"
                    | "your"
                    | "then"
                    | "also"
                    | "what"
                    | "into"
            )
            && heard.contains(word)
        {
            distinct.insert(word);
        }
    }
    // Short shared openings occur in parallel accounts of the same event.
    (distinct.len() >= 4 || distinct.iter().filter(|w| w.len() >= 5).count() >= 3)
        && text
            .windows(4)
            .any(|phrase| heard.windows(4).any(|w| w == phrase))
}

pub(crate) fn check_reading(
    pending: &mut Option<BookCheck>,
    text: &str,
    now: u64,
    asked: &[ExplicitCitation],
    lookup: &mut ParallelSource<'_>,
) -> Option<ExplicitCitation> {
    if pending.is_none() && !text.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut reading = text;
    if let Some(c) = ADDRESS.captures_iter(text).last() {
        *pending = None;
        let chapter = c[1].parse::<u32>().ok()?;
        let verse = c[2].parse::<u32>().ok()?;
        if chapter > 150 || verse > 176 {
            return None;
        }
        let original = asked
            .iter()
            .find(|r| r.chapter == chapter as f64 && r.verse_start == verse as f64)
            .map(|r| r.book);
        let mut candidates = lookup(chapter, verse);
        candidates.retain(|v| v.chapter == chapter as f64 && v.verse == verse as f64);
        if candidates.is_empty() {
            return None;
        }
        *pending = Some(BookCheck {
            started: now,
            heard: Vec::new(),
            candidates,
            original,
        });
        reading = &text[c.get(0)?.end()..];
    } else if !asked.is_empty()
        || pending
            .as_ref()
            .is_some_and(|p| now.saturating_sub(p.started) > 30_000)
    {
        *pending = None;
    }
    let check = pending.as_mut()?;
    check.heard.extend(words(reading));
    if check.heard.len() > 100 {
        *pending = None;
        return None;
    }
    if check.heard.len() < 5 {
        return None;
    }
    let mut result = None;
    for v in &check.candidates {
        if !corroborates(&check.heard, &v.text) {
            continue;
        }
        let book = canonical_book(&v.book.to_ascii_lowercase())?;
        if Some(book) == check.original
            || result
                .as_ref()
                .is_some_and(|r: &ExplicitCitation| r.book != book)
        {
            *pending = None;
            return None;
        }
        if is_valid_scripture_reference(book, v.chapter, v.verse, None) {
            result = Some(ExplicitCitation::placed(book, v.chapter, v.verse, None));
        }
    }
    if result.is_some() {
        *pending = None;
    }
    result
}
