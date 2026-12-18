//! The hymnal shipped with the app: the 1,200 hymns of "Sacred Songs and
//! Solos" (Marshall, Morgan & Scott), converted from a 1921 printing.

use kairo_domain::lyrics::{
    HYMNAL_NAME, LyricsSong, LyricsSongSection, LyricsSource, slides::apply_import_slide_breaks,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Hymn {
    number: u32,
    title: String,
    sections: Vec<LyricsSongSection>,
}

/// Every hymn as a song. Ids are fixed, so adding the book twice finds the
/// hymns already there; the artist line carries the number, for search.
pub(crate) fn hymns(now: f64) -> Vec<LyricsSong> {
    let hymns: Vec<Hymn> =
        serde_json::from_str(include_str!("../assets/sacred-songs-and-solos.json"))
            .expect("the shipped hymnal is valid");
    hymns
        .into_iter()
        .map(|hymn| LyricsSong {
            id: format!("sankey-{:04}", hymn.number),
            title: hymn.title,
            artist: format!("{HYMNAL_NAME} {}", hymn.number),
            copyright: None,
            ccli_number: None,
            is_favorite: None,
            source: Some(LyricsSource::Text),
            sections: hymn
                .sections
                .into_iter()
                .map(|mut section| {
                    section.lines = apply_import_slide_breaks(&section.lines, None);
                    section
                })
                .collect(),
            created_at: now,
            updated_at: now,
            extra: Default::default(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_hymnal_is_whole() {
        let hymns = hymns(1.0);
        assert_eq!(hymns.len(), 1200);
        for (i, hymn) in hymns.iter().enumerate() {
            assert_eq!(hymn.id, format!("sankey-{:04}", i + 1));
            assert!(!hymn.title.is_empty(), "{}", hymn.id);
            assert!(!hymn.sections.is_empty(), "{}", hymn.id);
            for section in &hymn.sections {
                assert!(section.lines.iter().any(|l| !l.is_empty()), "{}", hymn.id);
            }
        }
        // Two lines to a slide, as every import breaks them.
        assert_eq!(hymns[893].title, "Amazing grace! how sweet the sound");
        assert_eq!(hymns[893].sections[0].lines[2], "");
    }
}
