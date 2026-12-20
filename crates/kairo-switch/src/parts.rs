//! The pieces every reader shares: a song made of named sections, each with
//! its slides, turned into the same song a ProPresenter import makes.

use kairo_domain::lyrics::propresenter::{ProPresenterSong, SongParts, build_song};

/// One section of a song as another app stores it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    /// Unique within the song; what [`Draft::order`] refers to.
    pub id: String,
    /// "Verse 1", "Chorus". Empty for an unnamed section.
    pub name: String,
    /// The section's slides, each its lines joined by `\n`.
    pub slides: Vec<String>,
}

/// A song before it becomes Kairo's.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub title: String,
    pub author: String,
    /// Free text, kept as written.
    pub copyright: String,
    pub ccli: String,
    pub sections: Vec<Section>,
    /// Section ids in the order they are sung; empty sings each once.
    pub order: Vec<String>,
}

impl Draft {
    /// The song, or `None` when it has no words.
    pub fn build(self) -> Option<ProPresenterSong> {
        let mut cues = Vec::new();
        let groups = self
            .sections
            .iter()
            .map(|section| {
                let ids = section
                    .slides
                    .iter()
                    .enumerate()
                    .filter(|(_, words)| !words.trim().is_empty())
                    .map(|(i, words)| {
                        let id = format!("{}#{i}", section.id);
                        cues.push((id.clone(), tidy(words)));
                        id
                    })
                    .collect();
                (section.id.clone(), section.name.clone(), ids)
            })
            .collect();
        let number = self
            .ccli
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        build_song(SongParts {
            name: self.title.trim().to_owned(),
            groups,
            order: self.order,
            cues,
            author: self.author.trim().to_owned(),
            copyright_year: 0,
            song_title: self.title.trim().to_owned(),
            // Without a year the copyright line is this text as written.
            publisher: self.copyright.trim().to_owned(),
            song_number: number,
        })
        .ok()
    }
}

/// Trims each line and drops blank ones inside a slide, so a slide never
/// splits in two where the other app kept it whole.
fn tidy(words: &str) -> String {
    words
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The section name for a verse type letter and number, as OpenLP and
/// OpenSong tag them: `v1` is "Verse 1", `c` is "Chorus".
pub fn tag_name(tag: &str, number: &str) -> String {
    let kind = match tag.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('c') => "Chorus",
        Some('b') => "Bridge",
        Some('p') => "Pre-Chorus",
        Some('i') => "Intro",
        Some('e') => "Ending",
        Some('t') => "Tag",
        Some('o') => "Other",
        _ => "Verse",
    };
    let number = number.trim();
    if kind == "Verse" || (!number.is_empty() && number != "1") {
        format!("{kind} {}", if number.is_empty() { "1" } else { number })
    } else {
        kind.to_owned()
    }
}

/// Splits `v1`, `C2a`, `b` into a lowercase tag letter and number ("1" when
/// none). A trailing part letter is dropped.
pub fn split_tag(token: &str) -> (String, String) {
    let token = token.trim().to_lowercase();
    let letters: String = token.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let digits: String = token[letters.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let tag = letters
        .chars()
        .next()
        .map(String::from)
        .unwrap_or_else(|| "v".into());
    (
        tag,
        if digits.is_empty() {
            "1".into()
        } else {
            digits
        },
    )
}

/// Section names that mark a presentation as a song.
const SUNG: [&str; 9] = [
    "verse", "chorus", "bridge", "refrain", "tag", "intro", "outro", "ending", "vamp",
];

pub fn sounds_sung(name: &str) -> bool {
    let name = name.to_lowercase();
    SUNG.iter().any(|s| name.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_name_sections() {
        assert_eq!(tag_name("v", "1"), "Verse 1");
        assert_eq!(tag_name("c", "1"), "Chorus");
        assert_eq!(tag_name("c", "2"), "Chorus 2");
        assert_eq!(tag_name("p", ""), "Pre-Chorus");
        assert_eq!(split_tag("V2"), ("v".into(), "2".into()));
        assert_eq!(split_tag("c"), ("c".into(), "1".into()));
        assert_eq!(split_tag("b1a"), ("b".into(), "1".into()));
        assert_eq!(split_tag("3"), ("v".into(), "3".into()));
    }

    #[test]
    fn a_draft_follows_its_order_and_keeps_slides() {
        let song = Draft {
            title: "Grace".into(),
            author: "Ann".into(),
            copyright: "© 2020 Somebody".into(),
            ccli: "CCLI 1234".into(),
            sections: vec![
                Section {
                    id: "v1".into(),
                    name: "Verse 1".into(),
                    slides: vec!["a\nb".into(), "c".into()],
                },
                Section {
                    id: "c1".into(),
                    name: "Chorus".into(),
                    slides: vec!["d".into()],
                },
            ],
            order: vec!["v1".into(), "c1".into(), "c1".into()],
        }
        .build()
        .unwrap();
        assert_eq!(song.title, "Grace");
        assert_eq!(song.artist, "Ann");
        assert_eq!(song.copyright.as_deref(), Some("© 2020 Somebody"));
        assert_eq!(song.ccli_number.as_deref(), Some("1234"));
        assert_eq!(
            song.text,
            "[Verse 1]\na\nb\n\nc\n\n[Chorus]\nd\n\n[Chorus]\nd"
        );
    }

    #[test]
    fn a_draft_without_words_is_no_song() {
        assert!(Draft::default().build().is_none());
    }
}
