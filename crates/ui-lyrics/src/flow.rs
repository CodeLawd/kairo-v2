//! Where a song goes next, from what has been sung rather than only from the
//! order it is saved in. Tested without a window.

use kairo_domain::lyrics::hotkeys::auto_assign_hotkeys;
use kairo_domain::lyrics::{LyricsSectionType, LyricsSong, LyricsSongSection};

use crate::grid::{section_starts, slide_count};

/// How many sections are offered besides the next slide.
const OTHERS: usize = 3;

/// The parts of one song sung so far, in the order they were sung.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    song: String,
    /// The song's section names: a regrouped song starts over.
    shape: Vec<String>,
    parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
struct Part {
    section: usize,
    /// The slide on screen before this part, where Back returns to.
    from: Option<usize>,
}

/// One section the operator can go to with one key.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub key: Option<String>,
    pub label: String,
    pub kind: LyricsSectionType,
    pub slide: usize,
}

fn shape(song: &LyricsSong) -> Vec<String> {
    song.sections.iter().map(|s| s.label.clone()).collect()
}

/// The section slide `slide` is in.
pub fn section_of(song: &LyricsSong, slide: usize) -> Option<usize> {
    section_starts(song).iter().rposition(|&s| s <= slide)
}

/// The same words sung again: an imported song repeats its chorus as
/// sections of their own.
fn same(a: &LyricsSongSection, b: &LyricsSongSection) -> bool {
    let words = |s: &LyricsSongSection| -> Vec<String> {
        s.lines
            .iter()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty())
            .collect()
    };
    a.kind == b.kind && words(a) == words(b)
}

/// Sung between the other parts, so the song resumes from those.
fn refrain(kind: LyricsSectionType) -> bool {
    matches!(kind, LyricsSectionType::Chorus | LyricsSectionType::Tag)
}

impl Flow {
    fn fits(&self, song: &LyricsSong) -> bool {
        self.song == song.id && self.shape == shape(song)
    }

    fn sung(&self, song: &LyricsSong) -> Vec<usize> {
        if self.fits(song) {
            self.parts.iter().map(|p| p.section).collect()
        } else {
            Vec::new()
        }
    }

    /// Slide `to` went up; `from` is the slide of this song it replaced.
    pub fn went(&mut self, song: &LyricsSong, to: usize, from: Option<usize>) {
        let Some(section) = section_of(song, to) else {
            return;
        };
        if !self.fits(song) {
            *self = Self {
                song: song.id.clone(),
                shape: shape(song),
                parts: Vec::new(),
            };
        }
        if self.parts.last().is_some_and(|p| p.section == section) {
            return;
        }
        // The song starts again from the top.
        if section == 0 && !refrain(song.sections[0].kind) {
            self.parts.clear();
        }
        self.parts.push(Part { section, from });
    }

    /// Back to slide `to`: the part it leaves was not sung after all.
    pub fn went_back(&mut self, song: &LyricsSong, to: usize) {
        let section = section_of(song, to);
        if self
            .parts
            .last()
            .is_some_and(|p| Some(p.section) != section)
        {
            self.parts.pop();
        }
        self.went(song, to, None);
    }

    /// The slide after `slide`; `None` at the end of the song.
    pub fn next(&self, song: &LyricsSong, slide: usize) -> Option<usize> {
        let starts = section_starts(song);
        let here = section_of(song, slide)?;
        let end = starts
            .get(here + 1)
            .copied()
            .unwrap_or_else(|| slide_count(song));
        if slide + 1 < end {
            return Some(slide + 1);
        }
        starts.get(self.next_section(song, here)?).copied()
    }

    /// The section after `here`. Verses and bridges go on in the saved
    /// order. A chorus goes on from the last part sung before it, so after
    /// any number of repeats the song resumes where it left off.
    fn next_section(&self, song: &LyricsSong, here: usize) -> Option<usize> {
        let sections = &song.sections;
        let in_order = (here + 1 < sections.len()).then_some(here + 1);
        let leads_on = in_order.is_some_and(|n| {
            sections[n].kind == LyricsSectionType::Chorus && !same(&sections[n], &sections[here])
        });
        if !refrain(sections[here].kind) || leads_on {
            return in_order;
        }
        let sung = self.sung(song);
        let unsung = |from: usize| {
            (from..sections.len()).find(|n| {
                *n != here
                    && !sung.contains(n)
                    && (here >= from || !same(&sections[*n], &sections[here]))
            })
        };
        match sung.iter().rev().find(|&&s| !refrain(sections[s].kind)) {
            Some(last) => unsung(last + 1),
            None => in_order.or_else(|| unsung(0)),
        }
    }

    /// The slide before `slide` when this part was jumped to.
    pub fn back(&self, song: &LyricsSong, slide: usize) -> Option<usize> {
        let section = section_of(song, slide)?;
        let part = self.parts.last().filter(|_| self.fits(song))?;
        (part.section == section && section_starts(song)[section] == slide)
            .then_some(part.from)
            .flatten()
    }

    /// The likeliest other sections from `slide`: the chorus, the bridge,
    /// then what has not been sung. What is up, and what Next starts, are
    /// left out.
    pub fn others(&self, song: &LyricsSong, slide: usize) -> Vec<Choice> {
        let Some(here) = section_of(song, slide) else {
            return Vec::new();
        };
        let sections = &song.sections;
        let starts = section_starts(song);
        let sung = self.sung(song);
        let next = self.next(song, slide).and_then(|n| section_of(song, n));
        let keys = keys(song);
        let mut others: Vec<usize> = unique(song)
            .into_iter()
            .filter(|&s| {
                !same(&sections[s], &sections[here])
                    && !next.is_some_and(|n| same(&sections[s], &sections[n]))
            })
            .collect();
        others.sort_by_key(|&s| match sections[s].kind {
            LyricsSectionType::Chorus => 0,
            LyricsSectionType::Bridge => 1,
            _ if !sung.iter().any(|&p| same(&sections[p], &sections[s])) => 2,
            _ => 3,
        });
        others.truncate(OTHERS);
        others
            .into_iter()
            .map(|s| Choice {
                key: keys
                    .iter()
                    .find(|(_, section)| *section == s)
                    .map(|(key, _)| key.clone()),
                label: sections[s].label.clone(),
                kind: sections[s].kind,
                slide: starts[nearest(song, s, here)],
            })
            .collect()
    }
}

/// The song's sections without the repeats.
fn unique(song: &LyricsSong) -> Vec<usize> {
    let s = &song.sections;
    (0..s.len())
        .filter(|&i| !s[..i].iter().any(|earlier| same(earlier, &s[i])))
        .collect()
}

/// A key for each part of the song: its own, else the usual one (C for the
/// chorus, 2 for the second verse).
pub fn keys(song: &LyricsSong) -> Vec<(String, usize)> {
    let unique = unique(song);
    let sections: Vec<LyricsSongSection> =
        unique.iter().map(|&i| song.sections[i].clone()).collect();
    auto_assign_hotkeys(&sections)
        .into_iter()
        .zip(unique)
        .filter_map(|(s, i)| Some((s.hotkey.filter(|k| !k.is_empty())?, i)))
        .collect()
}

/// Which copy of a repeated section to go to from section `here`: the one up
/// now, else the next one, else the last one before.
pub fn nearest(song: &LyricsSong, section: usize, here: usize) -> usize {
    let s = &song.sections;
    let copy = |i: &usize| same(&s[*i], &s[section]);
    (here..s.len())
        .find(copy)
        .or_else(|| (0..here).rev().find(copy))
        .unwrap_or(section)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// One slide per section; the letter is its kind, and equal names are
    /// equal words.
    fn song(names: &[&str]) -> LyricsSong {
        let sections: Vec<_> = names
            .iter()
            .map(|n| {
                let kind = match &n[..1] {
                    "V" => "verse",
                    "C" => "chorus",
                    "B" => "bridge",
                    "P" => "pre-chorus",
                    _ => "tag",
                };
                json!({"type": kind, "label": n, "lines": [n]})
            })
            .collect();
        serde_json::from_value(json!({
            "id": "s", "title": "s", "artist": "", "sections": sections,
            "createdAt": 0.0, "updatedAt": 0.0,
        }))
        .unwrap()
    }

    /// Sings the slides in turn and says what Next offers after the last.
    fn after(song: &LyricsSong, slides: &[usize]) -> Option<usize> {
        let mut flow = Flow::default();
        let mut from = None;
        for &s in slides {
            flow.went(song, s, from);
            from = Some(s);
        }
        flow.next(song, *slides.last().unwrap())
    }

    #[test]
    fn a_song_sung_as_saved_goes_in_order() {
        for names in [
            &["V1", "C", "V2", "C", "B", "C"][..],
            &["V1", "P", "C", "V2", "C", "C", "T"],
            &["C", "V1", "V2"],
            &["V1", "C1", "C2", "V2"],
        ] {
            let s = song(names);
            let mut sung = vec![0];
            while let Some(n) = after(&s, &sung) {
                sung.push(n);
                assert!(sung.len() <= names.len(), "{names:?} goes round: {sung:?}");
            }
            assert_eq!(sung, (0..names.len()).collect::<Vec<_>>(), "{names:?}");
        }
    }

    #[test]
    fn after_a_repeated_chorus_the_song_resumes_where_it_left_off() {
        // The chorus saved once, between the verses.
        let s = song(&["V1", "C", "V2", "V3", "B"]);
        assert_eq!(after(&s, &[0, 1]), Some(2));
        assert_eq!(after(&s, &[0, 1, 2, 1]), Some(3));
        assert_eq!(after(&s, &[0, 1, 2, 1, 3, 1]), Some(4));
        // A verse the leader skipped is not brought back.
        assert_eq!(after(&s, &[0, 1, 3, 1]), Some(4));
        // Saved once, after the verses.
        let s = song(&["V1", "V2", "V3", "C", "B"]);
        assert_eq!(after(&s, &[0, 3]), Some(1));
        assert_eq!(after(&s, &[0, 3, 1, 3, 2, 3]), Some(4));
        // All sung: the song is over.
        let s = song(&["V1", "C", "V2"]);
        assert_eq!(after(&s, &[0, 1, 2, 1]), None);
        // An earlier copy clicked: not the same chorus again.
        let s = song(&["V1", "C", "V2", "C", "B"]);
        assert_eq!(after(&s, &[0, 1, 2, 1]), Some(4));
    }

    #[test]
    fn a_pre_chorus_leads_into_the_chorus_every_time() {
        let s = song(&["V1", "P", "C", "V2", "B"]);
        assert_eq!(after(&s, &[0, 1, 2, 3, 1]), Some(2));
        assert_eq!(after(&s, &[0, 1, 2, 3, 1, 2]), Some(4));
    }

    #[test]
    fn starting_over_or_regrouping_forgets_what_was_sung() {
        let s = song(&["V1", "C", "V2", "V3"]);
        assert_eq!(after(&s, &[0, 1, 2, 1, 3, 0, 1]), Some(2));
        let mut flow = Flow::default();
        flow.went(&s, 0, None);
        flow.went(&s, 1, Some(0));
        flow.went(&s, 2, Some(1));
        let cut = song(&["V1", "C", "V3"]);
        assert_eq!(flow.sung(&cut), [] as [usize; 0]);
        assert_eq!(flow.next(&cut, 1), Some(2));
    }

    #[test]
    fn back_returns_to_where_the_jump_came_from() {
        let s = song(&["V1", "C", "V2", "V3"]);
        let mut flow = Flow::default();
        for (to, from) in [(0, None), (1, Some(0)), (2, Some(1)), (1, Some(2))] {
            flow.went(&s, to, from);
        }
        assert_eq!(flow.back(&s, 1), Some(2));
        flow.went_back(&s, 2);
        assert_eq!(flow.sung(&s), [0, 1, 2], "the jump is undone");
        assert_eq!(flow.next(&s, 2), Some(3));
    }

    #[test]
    fn the_choices_are_the_likeliest_parts_with_their_keys() {
        let s = song(&["V1", "C", "V2", "C", "B", "V3"]);
        let mut flow = Flow::default();
        flow.went(&s, 0, None);
        flow.went(&s, 1, Some(0));
        let offered = |flow: &Flow, slide| -> Vec<(Option<String>, String, usize)> {
            flow.others(&s, slide)
                .into_iter()
                .map(|c| (c.key, c.label, c.slide))
                .collect()
        };
        let row = |k: &str, l: &str, s| (Some(k.to_owned()), l.to_owned(), s);
        // Next is verse 2; the chorus is up.
        assert_eq!(
            offered(&flow, 1),
            [row("B", "B", 4), row("3", "V3", 5), row("1", "V1", 0)]
        );
        flow.went(&s, 5, Some(1));
        // From verse 3 the chorus is its nearest copy.
        assert_eq!(offered(&flow, 5)[0], row("C", "C", 3));
        assert_eq!(nearest(&s, 1, 2), 3);
        assert_eq!(nearest(&s, 1, 1), 1);
    }
}
