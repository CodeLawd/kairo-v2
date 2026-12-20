//! OpenLP: songs live in `<data>/songs/songs.sqlite`. `songs.lyrics` holds
//! `<song version="1.0"><lyrics><verse type="v" label="1">…</verse>`; the
//! verse order is `v1 c1 v2`. Inside a verse `[---]` splits slides, `{b}`
//! style tags and `[C]` chords are dropped.

use std::path::{Path, PathBuf};

use crate::parts::{Draft, Section, split_tag, tag_name};
use crate::{Error, Library, Song, sqlite_copy};

/// OpenLP's data folders: `~/Library/Application Support/openlp/Data` on a
/// Mac, `%APPDATA%\openlp\data` on Windows, `~/.local/share/openlp` on Linux.
pub fn folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(data) = dirs::data_dir() {
        out.push(data.join("openlp").join("Data"));
        out.push(data.join("openlp").join("data"));
        out.push(data.join("openlp"));
    }
    if let Some(roaming) = dirs::config_dir() {
        out.push(roaming.join("openlp").join("data"));
    }
    out
}

pub fn library_in(folder: &Path) -> Option<PathBuf> {
    [
        folder.to_path_buf(),
        folder.join("songs"),
        folder.join("Data").join("songs"),
        folder.join("data").join("songs"),
    ]
    .into_iter()
    .filter(|dir| dir.is_dir())
    .find_map(|dir| {
        let named = dir.join("songs.sqlite");
        if named.is_file() {
            return Some(named);
        }
        // Older installs name the file differently; any SQLite there with a
        // songs table will do.
        std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "sqlite") && has_songs_table(p))
    })
}

fn has_songs_table(file: &Path) -> bool {
    rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='songs'",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .is_ok_and(|n| n > 0)
}

pub fn read(file: &Path) -> Result<Library, Error> {
    let dir = tempfile::tempdir()?;
    let db = sqlite_copy(file, &dir)?;
    let mut library = Library::default();
    let mut statement = db.prepare(
        "SELECT id, title, lyrics, COALESCE(verse_order, ''), COALESCE(copyright, ''), \
         COALESCE(ccli_number, '') FROM songs ORDER BY title COLLATE NOCASE",
    )?;
    let rows: Vec<(i64, String, String, String, String, String)> = statement
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                r.get(3)?,
                r.get(4)?,
                r.get::<_, rusqlite::types::Value>(5).map(|v| match v {
                    rusqlite::types::Value::Integer(n) => n.to_string(),
                    rusqlite::types::Value::Text(t) => t,
                    _ => String::new(),
                })?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut authors = db.prepare(
        "SELECT a.display_name FROM authors a JOIN authors_songs x ON x.author_id = a.id \
         WHERE x.song_id = ?1",
    );
    for (id, title, lyrics, order, copyright, ccli) in rows {
        let author = match authors.as_mut() {
            Ok(statement) => statement
                .query_map([id], |r| r.get::<_, String>(0))
                .map(|names| names.flatten().collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        let Some(sections) = verses(&lyrics) else {
            library.unreadable += 1;
            continue;
        };
        let song = Draft {
            title,
            author,
            copyright,
            ccli,
            sections,
            order: order.split_whitespace().map(token_id).collect(),
        }
        .build();
        match song {
            Some(song) => library.songs.push(Song {
                path: format!("openlp:{id}"),
                song,
            }),
            None => library.unreadable += 1,
        }
    }
    Ok(library)
}

fn token_id(token: &str) -> String {
    let (tag, number) = split_tag(token);
    format!("{tag}{number}")
}

/// The verses of OpenLP's song XML, or `None` when it is not that XML.
pub(crate) fn verses(xml: &str) -> Option<Vec<Section>> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let sections = doc
        .descendants()
        .filter(|n| n.has_tag_name("verse"))
        .map(|verse| {
            let (tag, _) = split_tag(verse.attribute("type").unwrap_or("v"));
            let number = verse.attribute("label").unwrap_or("1");
            let number = if number.trim().is_empty() {
                "1"
            } else {
                number.trim()
            };
            let words: String = verse
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            Section {
                id: format!("{tag}{number}"),
                name: tag_name(&tag, number),
                slides: slides(&words),
            }
        })
        .collect();
    Some(sections)
}

/// One verse's text into slides: `[---]` and page breaks split; style tags
/// and chords go.
fn slides(words: &str) -> Vec<String> {
    let clean = strip_marks(&words.replace("[--}{--]", "[---]"));
    clean.split("[---]").map(|s| s.trim().to_owned()).collect()
}

fn strip_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // `{b}`, `{/b}`, `{br}`.
            '{' => {
                let rest: String = chars.clone().take_while(|&c| c != '}').collect();
                let n = rest.chars().count();
                if chars.clone().nth(n) == Some('}')
                    && rest
                        .trim_start_matches('/')
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    for _ in 0..=n {
                        chars.next();
                    }
                    if rest == "br" {
                        out.push('\n');
                    }
                } else {
                    out.push(c);
                }
            }
            // `[C]` chords, but not the `[---]` slide split.
            '[' if chars.peek() != Some(&'-') => {
                let rest: String = chars.clone().take_while(|&c| c != ']').collect();
                if chars.clone().nth(rest.chars().count()) == Some(']') && !rest.contains('\n') {
                    for _ in 0..=rest.chars().count() {
                        chars.next();
                    }
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verses_split_slides_and_drop_marks() {
        let xml = "<?xml version='1.0' encoding='UTF-8'?>\n<song version=\"1.0\"><lyrics>\
            <verse type=\"v\" label=\"1\"><![CDATA[Amazing {b}grace{/b}\nhow [G]sweet[---]That saved]]></verse>\
            <verse type=\"c\" label=\"1\"><![CDATA[Chorus line]]></verse></lyrics></song>";
        let verses = verses(xml).unwrap();
        assert_eq!(verses.len(), 2);
        assert_eq!(verses[0].id, "v1");
        assert_eq!(verses[0].name, "Verse 1");
        assert_eq!(
            verses[0].slides,
            vec!["Amazing grace\nhow sweet", "That saved"]
        );
        assert_eq!(verses[1].name, "Chorus");
    }
}
