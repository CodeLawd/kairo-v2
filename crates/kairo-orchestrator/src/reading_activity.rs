//! Local speech cues for the passage already on screen. A cue cannot select
//! a reference. Only the existing verse matcher can establish a boundary.
use kairo_domain::scripture::live_progress::tokenize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Activity {
    #[default]
    Reading,
    Explaining,
    Repeating,
    Resuming,
}

#[derive(Default)]
pub(super) struct Listening {
    pub activity: Activity,
    /// The reader finished this verse in the same breath as an aside.
    pub held_end: bool,
    misses: u8,
}

impl Listening {
    pub fn enter(&mut self, activity: Activity) {
        if self.activity != activity {
            tracing::info!(?activity, "reading activity changed");
            self.activity = activity;
        }
        self.misses = 0;
    }

    pub fn observe(&mut self, matched: f64) {
        if matched > 0. {
            self.enter(Activity::Reading);
        } else {
            self.misses = self.misses.saturating_add(1);
            if self.misses >= 2 {
                self.enter(Activity::Explaining);
            }
        }
    }
}

pub(super) fn cue(text: &str) -> Option<Activity> {
    let lower = text.to_ascii_lowercase();
    let s = lower.trim_matches(|c: char| !c.is_alphanumeric());
    if [
        "let's read on",
        "let’s read on",
        "let us read on",
        "please let's read on",
        "read on",
        "let's continue reading",
        "let us continue reading",
        "back to our reading",
        "let's resume reading",
        "continue reading",
    ]
    .contains(&s)
    {
        return Some(Activity::Resuming);
    }
    if [
        "let me read that again",
        "read that again",
        "i repeat",
        "let me repeat",
        "let's read it again",
        "let me read it again",
    ]
    .iter()
    .any(|p| s.starts_with(p))
    {
        return Some(Activity::Repeating);
    }
    if [
        "let me explain",
        "what does that mean",
        "what does this mean",
        "notice that",
        "notice how",
        "brothers and sisters",
        "that piece of scripture",
        "what this means",
        "i want you to notice",
        "let me pause",
        "look at what",
        "i like",
        "i i like",
        "i i i like",
        "i love this",
        "did you notice",
        "in other words",
    ]
    .iter()
    .any(|p| s.starts_with(p))
    {
        return Some(Activity::Explaining);
    }
    None
}

/// A closing phrase and the start of a comment can arrive in one final.
pub(super) fn aside_after(text: &str) -> Option<&str> {
    let (prefix, tail) = text
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '!' | '?'))
        .rsplit_once(['.', '!', '?', ';'])?;
    (!prefix.is_empty() && matches!(cue(tail), Some(Activity::Explaining | Activity::Repeating)))
        .then_some(prefix)
}

/// Detect a replay of a phrase already consumed without rewinding the
/// reading cursor. A short common phrase alone is not enough.
pub(super) fn repeated(verse: &str, text: &str, through: usize) -> bool {
    if through < 3 {
        return false;
    }
    let words = tokenize(text);
    if words.len() < 3 {
        return false;
    }
    let verse = tokenize(verse);
    verse[..through.min(verse.len())]
        .windows(words.len())
        .any(|w| w == words)
}
