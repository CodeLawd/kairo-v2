//! OpenSong: one XML file per song (`<song><title>…<lyrics>…`), usually with
//! no extension, under `OpenSong/Songs` and its folders. Lyrics mark
//! sections `[V1]`, `[C]`; lines starting `.` are chords, `;` comments,
//! a digit numbers a verse line, `||` splits a slide and `|` a line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::parts::{Draft, Section, split_tag, tag_name};
use crate::{Error, Library, Song, files_under};

pub fn library_in(folder: &Path) -> Option<PathBuf> {
    [
        folder.join("Songs"),
        folder.join("OpenSong").join("Songs"),
        folder.to_path_buf(),
    ]
    .into_iter()
    .find(|dir| dir.is_dir() && !songs_in(dir).is_empty())
}

fn songs_in(dir: &Path) -> Vec<PathBuf> {
    files_under(dir, &|p| looks_like_song(p))
}

/// A file that starts like an OpenSong song, whatever its name.
fn looks_like_song(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 512];
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let n = file.read(&mut head).unwrap_or(0);
    let head = String::from_utf8_lossy(&head[..n]);
    head.contains("<song") && !head.contains("<song version=")
}

pub fn read(dir: &Path) -> Result<Library, Error> {
    let mut library = Library::default();
    for file in songs_in(dir) {
        let song = std::fs::read_to_string(&file)
            .ok()
            .and_then(|xml| parse(&xml));
        match song {
            Some(song) => library.songs.push(Song {
                path: format!(
                    "opensong:{}",
                    file.strip_prefix(dir).unwrap_or(&file).display()
                ),
                song,
            }),
            None => library.unreadable += 1,
        }
    }
    Ok(library)
}

pub(crate) fn parse(xml: &str) -> Option<kairo_domain::lyrics::propresenter::ProPresenterSong> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("song") {
        return None;
    }
    let field = |name: &str| {
        root.children()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let sections = sections(&field("lyrics"));
    let order = field("presentation")
        .split_whitespace()
        .map(|t| {
            let (tag, number) = split_tag(t);
            format!("{tag}{number}")
        })
        .collect();
    Draft {
        title: field("title"),
        author: field("author"),
        copyright: field("copyright"),
        ccli: field("ccli"),
        sections,
        order,
    }
    .build()
}

/// The lyrics' sections in the order first seen. Numbered lines under one
/// header (`1 …`, `2 …`) become verses 1, 2 of that header's kind.
fn sections(lyrics: &str) -> Vec<Section> {
    let mut found: Vec<String> = Vec::new();
    let mut lines: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut tag, mut number) = ("v".to_owned(), "1".to_owned());
    for raw in lyrics.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty()
            || line.starts_with(';')
            || line.starts_with('.')
            || line.starts_with("---")
            || line.starts_with("-!!")
        {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            let header = header.split(']').next().unwrap_or_default();
            (tag, number) = split_tag(header);
            continue;
        }
        let (mut words, mut this) = (line, number.clone());
        if let Some(first) = line.chars().next().filter(char::is_ascii_digit) {
            this = first.to_string();
            words = &line[1..];
        }
        let words = words
            .replace('_', "")
            .replace("||", "\n\u{0}\n")
            .replace('|', "\n");
        let id = format!("{tag}{this}");
        if !found.contains(&id) {
            found.push(id.clone());
        }
        lines.entry(id).or_default().push(words.trim().to_owned());
    }
    found
        .into_iter()
        .map(|id| {
            let (tag, number) = split_tag(&id);
            let text = lines.remove(&id).unwrap_or_default().join("\n");
            Section {
                name: tag_name(&tag, &number),
                slides: text.split('\u{0}').map(|s| s.trim().to_owned()).collect(),
                id,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_order_and_details() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><song><title>Grace</title>\
            <author>John Newton</author><copyright>Public Domain</copyright><ccli>22025</ccli>\
            <presentation>V1 C V2 C</presentation><lyrics>[V]\n.G   C\n1 Amazing grace|how sweet\n\
            2 Twas grace||that taught\n;note\n[C]\n My chains are gone</lyrics></song>";
        let song = parse(xml).unwrap();
        assert_eq!(song.title, "Grace");
        assert_eq!(song.artist, "John Newton");
        assert_eq!(song.ccli_number.as_deref(), Some("22025"));
        assert_eq!(
            song.text,
            "[Verse 1]\nAmazing grace\nhow sweet\n\n[Chorus]\nMy chains are gone\n\n\
             [Verse 2]\nTwas grace\n\nthat taught\n\n[Chorus]\nMy chains are gone"
        );
    }

    #[test]
    fn openlp_song_xml_is_not_opensong() {
        assert!(parse("<song version=\"1.0\"><lyrics/></song>").is_none());
    }
}
