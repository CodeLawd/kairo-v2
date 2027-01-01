//! What a preacher wants done with a verse, clause by clause: show it, hold
//! it, come to it later, or only mention it.
//!
//! Pure text. [`crate::live_detector`] places the references and keeps what
//! is held or deferred.

use std::sync::LazyLock;

use regex::Regex;

use crate::citation::{canonical_book, normalize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeechAction {
    #[default]
    Display,
    /// "Don't put it up yet": waits for "put it up now".
    Hold,
    /// "We'll come to it later": remembered for an explicit return.
    Defer,
    /// "We read it last week".
    Mention,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    Plain,
    /// Asks for what it names ("give me", "turn to").
    Show,
    /// Tells the operator not to show what it names, or what comes next.
    Hold,
    /// Holds or defers the verse just asked for, without naming it.
    StandDown(SpeechAction),
    Defer,
    Mention,
    /// "Put it up now": the held verse.
    Release,
    /// Live speech that may still turn into a deferral or a mention.
    Wait,
}

pub(crate) struct Clause<'a> {
    pub text: &'a str,
    pub intent: Intent,
}

const NOT: &str = r"(?:let['’]?s\s+not|let\s+us\s+not|don['’]?t|do\s+not|shouldn['’]?t|won['’]?t|will\s+not|not\s+going\s+to)";
const WE: &str = r"(?:we|i)(?:['’]ll|\s+will|\s+shall|['’]re\s+going\s+to|['’]m\s+going\s+to|\s+are\s+going\s+to|\s+am\s+going\s+to|\s+gonna)";
const LEAD: &str =
    r"^(?:(?:okay|ok|alright|all\s+right|so|and|but|now|then|right|please|well|no|just)[,\s]+)*";
const IT: &str =
    r"(?:it|that|this|that\s+one|this\s+one|(?:the|that|this)\s+(?:verse|scripture|passage|one))";
const ENDING: &str = r"(?:[,\s]+(?:back|up|there|on\s+the\s+screens?|for\s+(?:us|me|now)|now|yet|first|please))*[,\s]*$";

macro_rules! rule {
    ($name:ident, $($pattern:tt)+) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!("(?i){}", format!($($pattern)+))).expect("valid speech rule")
        });
    };
}

// One cheap look: most speech holds none of these words.
rule!(
    TRIGGER,
    r"\b(?:not|don['’]?t|shouldn['’]?t|won['’]?t|['’]ll|will|shall|gonna|going\s+to|hold|wait|never\s+mind|forget|put|show|bring|pull|display|throw|last|yesterday|other\s+day)\b|['’]ll\b"
);
rule!(SENTENCE, r"[.!?;…]+\s+");
rule!(
    BOUNDARY,
    r"(?:^|[,\s])({NOT}|not\s+yet|hold\s+(?:it|that|on)|wait|give\s+(?:me|us)|show\s+(?:me|us)|put\s+up|put\s+(?:it|that)\s+up|let['’]?s|let\s+us|turn\s+to|go\s+to|take\s+(?:me|us)\s+to|today|this\s+morning)\b"
);
rule!(STATEMENT_SUBJECT, r"\b(?:i|we|they|you|he|she|it)\s+$");
rule!(
    AFTER_NOT,
    r"(?:{NOT}|never)(?:\s+(?:you|yet|even|please|just|to|want|need|have|let['’]?s))*[,\s]*$"
);
rule!(
    HOLD,
    r"\b{NOT}\s+(?:(?:you|yet|even|please|just|(?:want|need)\s+(?:you\s+)?to|have\s+to)\s+)*(?:put|show|display|bring|pull|project|give|throw|post|go|turn|open|read|move|flash)\b(.*)$"
);
// "Don't put" heard up to its verb, or only its first word.
rule!(
    HOLD_OPENING,
    r"{LEAD}(?:let['’]?s\s+not|don['’]?t|do\s+not)[,\s]*$"
);
rule!(HOLD_NAMED, r"{LEAD}hold\s+(?:on\s+to\s+|onto\s+)?(.*)$");
rule!(
    FILLER,
    r"^(?:\s*\b(?:me|us|them|up|out|back|the|that|this|last|verses?|chapters?|scriptures?|passage|book|gospel|epistle|letter|of|on|to|from|screens?|any|yet|now|reference)\b)*[,\s]*"
);
rule!(NUMBERED, r"\b(?:verses?|chapter)\s+\S");
rule!(PRONOUN, r"^\s*(?:(?:me|us|up)\s+)?{IT}(?:\s+out)?{ENDING}");
// "it on the screen yet, Romans 12:1": the pronoun, then what it stands for.
rule!(
    PRONOUN_THEN,
    r"^\s*(?:(?:me|us|up)\s+)?{IT}(?:\s+out)?(?:[,\s]+(?:back|up|there|on\s+the\s+screens?|for\s+(?:us|me|now)|now|yet|first|please))*[,\s]+(.+)$"
);
rule!(
    STAND_DOWN,
    r"{LEAD}(?:hold\s+(?:on|it|{IT})|not\s+yet|wait(?:\s+a\s+(?:minute|second|moment))?|never\s+mind|forget\s+{IT}){ENDING}"
);
rule!(
    RELEASE,
    r"{LEAD}(?:(?:you\s+can|go\s+ahead\s+and)\s+)?(?:now\s+)?(?:(?:put|bring|pull|throw)\s+{IT}(?:\s+back)?\s+(?:up|on\s+the\s+screens?)|(?:show|display)\s+(?:(?:me|us)\s+)?{IT}){ENDING}"
);
rule!(
    COMING_TO,
    r"\b{WE}\s+(?:\w+\s+)?(?:come|get|return)\s+(?:back\s+)?to\b"
);
rule!(
    AFTER_WILL,
    r"\b{WE}(?:\s+(?:now|also|still|then|later))?\s+$"
);
rule!(WILL, r"\b{WE}\b");
rule!(
    LATER,
    r"\b(?:later|in\s+a\s+(?:moment|minute|while|bit|few\s+minutes)|next\s+(?:week|sunday|time)|tomorrow|shortly|another\s+(?:day|time)|before\s+we\s+(?:close|finish|end))\b"
);
rule!(BACK_TO_IT, r"\b{WE}\b.*\b(?:to|at|on)\s+{IT}\b");
// Verbs that mostly put a verse off. "We will read", "look at" and "turn to"
// mostly ask for it now, so live speech does not wait on those.
// shortcut: "we will read John 3:16 … later" can show before its final, wait on those verbs too if services show it happening
rule!(
    PUTTING_OFF,
    r"\b{WE}\s+(?:\w+\s+)?(?:come|get|talk|see|touch|visit)\b"
);
// "We read in Romans" quotes it now; "we read Romans … last week" does not.
rule!(
    WE_READ_IN,
    r"\b(?:we|i)\s+(?:\w+\s+)?read\s+(?:in|from|that)\b"
);
rule!(
    WE_READ,
    r"\b(?:we|i)\s+(?:\w+\s+)?(?:read|saw|looked|studied|talked|spoke|preached|considered|shared|treated)\b"
);
rule!(
    PAST,
    r"\b(?:last\s+(?:week|sunday|month|year|time|service)|yesterday|the\s+other\s+day)\b"
);
rule!(
    SHOW,
    r"{LEAD}(?:give|show|put|display|bring|pull|let['’]?s|let\s+us|turn|go\s+to|open|take\s+(?:me|us))\b"
);

/// "Don't", and nothing more yet.
pub(crate) fn is_bare_dont(text: &str) -> bool {
    HOLD_OPENING.is_match(text)
}

fn starts_with_book(text: &str) -> bool {
    let text = normalize(text);
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(3)
        .collect();
    (1..=words.len()).any(|n| canonical_book(&words[..n].join(" ")).is_some())
}

fn intent(text: &str, interim: bool) -> Intent {
    if RELEASE.is_match(text) {
        return Intent::Release;
    }
    if STAND_DOWN.is_match(text) {
        return Intent::StandDown(SpeechAction::Hold);
    }
    if HOLD_OPENING.is_match(text) {
        return Intent::Hold;
    }
    if let Some(held) = HOLD.captures(text) {
        let object = &held[1];
        if PRONOUN.is_match(object) {
            return Intent::StandDown(SpeechAction::Hold);
        }
        let named = FILLER.replace(object, "");
        // "Do not show partiality" is the verse's own words.
        if named.is_empty()
            || starts_with_book(&named)
            || PRONOUN_THEN
                .captures(object)
                .is_some_and(|c| starts_with_book(&c[1]))
            || NUMBERED.is_match(object)
            || named.starts_with(|c: char| c.is_ascii_digit())
        {
            return Intent::Hold;
        }
    }
    if let Some(held) = HOLD_NAMED.captures(text)
        && starts_with_book(&held[1])
    {
        return Intent::Hold;
    }
    let later = LATER.is_match(text) && WILL.is_match(text);
    let coming = COMING_TO.is_match(text);
    if (later || coming) && BACK_TO_IT.is_match(text) {
        return Intent::StandDown(SpeechAction::Defer);
    }
    if later || coming {
        return Intent::Defer;
    }
    let read_before = WE_READ.is_match(text) && !WILL.is_match(text);
    if read_before && PAST.is_match(text) {
        return Intent::Mention;
    }
    if interim && ((read_before && !WE_READ_IN.is_match(text)) || PUTTING_OFF.is_match(text)) {
        return Intent::Wait;
    }
    if SHOW.is_match(text) {
        Intent::Show
    } else {
        Intent::Plain
    }
}

/// The clauses of an utterance, or `None` when it holds no instruction about
/// showing a verse, which is nearly always.
pub(crate) fn clauses(text: &str, interim: bool) -> Option<Vec<Clause<'_>>> {
    // "We read Romans 8" may still end in "last week".
    if !TRIGGER.is_match(text) && !(interim && WE_READ.is_match(text)) {
        return None;
    }
    let found = split(text, interim);
    found
        .iter()
        .any(|c| !matches!(c.intent, Intent::Plain | Intent::Show))
        .then_some(found)
}

/// [`clauses`] whatever they ask for.
pub(crate) fn split(text: &str, interim: bool) -> Vec<Clause<'_>> {
    let mut cuts = vec![0];
    for stop in SENTENCE.find_iter(text) {
        // "Romans. 8. 28." is one citation.
        if !text[stop.end()..].starts_with(|c: char| c.is_ascii_digit()) {
            cuts.push(stop.end());
        }
    }
    for start in BOUNDARY.captures_iter(text).filter_map(|c| c.get(1)) {
        let prefix = &text[..start.start()];
        // "They don't." ends a statement. Splitting before "don't"
        // would turn it into a standalone hold for the next utterance.
        if STATEMENT_SUBJECT.is_match(prefix)
            && HOLD_OPENING.is_match(text[start.start()..].trim_end_matches(['.', '!', '?']))
        {
            continue;
        }
        if !AFTER_NOT.is_match(prefix) && !AFTER_WILL.is_match(prefix) {
            cuts.push(start.start());
        }
    }
    cuts.push(text.len());
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|cut| text[cut[0]..cut[1]].trim())
        .map(|text| text.trim_end_matches(['.', '!', '?', ';', '…']))
        .filter(|text| !text.is_empty())
        .map(|text| Clause {
            text,
            intent: intent(text, interim),
        })
        .collect::<Vec<_>>()
        .into_iter()
        .scan(false, |held, mut clause| {
            // "Don't put it up yet. John 3:16": the "it" is the next citation.
            if std::mem::take(held)
                && clause.intent == Intent::Plain
                && starts_with_book(clause.text)
            {
                clause.intent = Intent::Hold;
            }
            *held = clause.intent == Intent::StandDown(SpeechAction::Hold);
            Some(clause)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intents(text: &str) -> Vec<Intent> {
        split(text, false).into_iter().map(|c| c.intent).collect()
    }

    #[test]
    fn instructions_are_told_from_the_verses_own_words() {
        use Intent::*;
        let hold = StandDown(SpeechAction::Hold);
        for (text, expected) in [
            ("Don't put John three sixteen up yet.", vec![Hold]),
            ("Please don’t show John 3:16", vec![Plain, Hold]),
            ("Do not show the last verse of Romans 8", vec![Hold]),
            ("Don't put", vec![Hold]),
            ("Don't", vec![Hold]),
            ("Don't put that up yet.", vec![hold]),
            ("Hold on.", vec![hold]),
            ("Not yet, please.", vec![hold]),
            ("John 3:16, but not yet.", vec![Plain, hold]),
            ("Don't show John, give me Mark 4:38.", vec![Hold, Show]),
            ("Don't show John give me Mark 4:38", vec![Hold, Show]),
            ("Put it up now.", vec![Release]),
            ("Okay, put that up.", vec![Plain, Release]),
            ("We'll come to Romans 8:28 later.", vec![Defer]),
            ("Later we will look at Romans 8:28", vec![Defer]),
            (
                "We'll come back to that in a minute",
                vec![StandDown(SpeechAction::Defer)],
            ),
            ("We read John 3:16 last week", vec![Mention]),
            (
                "Last week we looked at John 3:16 and today Romans 8:28",
                vec![Mention, Plain],
            ),
            ("Do not be afraid.", vec![Plain]),
            ("Do not show partiality.", vec![Plain]),
            ("Do not give what is holy to the dogs.", vec![Plain]),
            ("Hold fast that which is good.", vec![Plain]),
            ("Wait on the Lord.", vec![Plain]),
            ("Put on the whole armour of God.", vec![Show]),
            ("Turn to John 3:16", vec![Show]),
        ] {
            assert_eq!(intents(text), expected, "{text}");
        }
    }

    #[test]
    fn plain_speech_costs_one_look() {
        for text in [
            "Turn with me to John 3:16",
            "Do not be afraid, little flock.",
            "He will wipe away every tear.",
        ] {
            assert!(clauses(text, false).is_none(), "{text}");
        }
    }
}
