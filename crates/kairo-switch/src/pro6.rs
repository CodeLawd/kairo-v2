//! ProPresenter 6: one `.pro6` XML document per presentation, usually in
//! `Documents/ProPresenter6`. Slides sit in `RVSlideGrouping` groups (named
//! "Verse 1", "Chorus"); each text box keeps its words as base64 RTF in an
//! `NSString` named `RTFData`.

use std::path::{Path, PathBuf};

use base64::Engine;
use kairo_domain::lyrics::rtf::rtf_to_plain_text;
use kairo_propresenter::sounds_sung;

use crate::parts::{Draft, Section};
use crate::{Error, Library, Song, files_under};

fn is_pro6(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pro6"))
}

pub fn library_in(folder: &Path) -> Option<PathBuf> {
    [folder.join("ProPresenter6"), folder.to_path_buf()]
        .into_iter()
        .find(|dir| dir.is_dir() && !files_under(dir, &is_pro6).is_empty())
}

pub fn read(dir: &Path) -> Result<Library, Error> {
    let mut library = Library::default();
    for file in files_under(dir, &is_pro6) {
        let Some(xml) = std::fs::read_to_string(&file).ok() else {
            library.unreadable += 1;
            continue;
        };
        match parse(&xml, &file) {
            Parsed::Song(song) => library.songs.push(Song {
                path: format!("pro6:{}", file.strip_prefix(dir).unwrap_or(&file).display()),
                song,
            }),
            Parsed::NotASong => library.other_presentations += 1,
            Parsed::Unreadable => library.unreadable += 1,
        }
    }
    Ok(library)
}

pub(crate) enum Parsed {
    Song(kairo_domain::lyrics::propresenter::ProPresenterSong),
    NotASong,
    Unreadable,
}

/// The words of one slide: every text box's RTF, as plain text.
fn slide_words(slide: roxmltree::Node) -> String {
    slide
        .descendants()
        .filter(|n| n.has_tag_name("RVTextElement"))
        .filter_map(|element| {
            // PP6 keeps RTF in a child NSString; PP5 kept it in an attribute.
            let encoded = element
                .children()
                .find(|n| {
                    n.has_tag_name("NSString") && n.attribute("rvXMLIvarName") == Some("RTFData")
                })
                .and_then(|n| n.text())
                .or_else(|| element.attribute("RTFData"))?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded.split_whitespace().collect::<String>())
                .ok()?;
            let text = rtf_to_plain_text(&String::from_utf8_lossy(&bytes));
            (!text.trim().is_empty()).then_some(text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn parse(xml: &str, file: &Path) -> Parsed {
    let Ok(doc) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')) else {
        return Parsed::Unreadable;
    };
    let root = doc.root_element();
    let attr = |name: &str| root.attribute(name).unwrap_or_default().trim().to_owned();
    let sections: Vec<Section> = root
        .descendants()
        .filter(|n| n.has_tag_name("RVSlideGrouping"))
        .enumerate()
        .map(|(i, group)| Section {
            id: group
                .attribute("uuid")
                .map_or_else(|| format!("g{i}"), str::to_owned),
            name: group
                .attribute("name")
                .unwrap_or_default()
                .trim()
                .to_owned(),
            slides: group
                .descendants()
                .filter(|n| n.has_tag_name("RVDisplaySlide"))
                .map(slide_words)
                .collect(),
        })
        .collect();
    let number = attr("CCLISongNumber");
    let author = ["CCLIAuthor", "author", "artist", "CCLIArtistCredits"]
        .into_iter()
        .map(attr)
        .find(|a| !a.is_empty())
        .unwrap_or_default();
    let sung = number.chars().any(|c| c.is_ascii_digit() && c != '0')
        || !author.is_empty()
        || sections.iter().any(|s| sounds_sung(&s.name));
    if !sung {
        return Parsed::NotASong;
    }
    let title = Some(attr("CCLISongTitle"))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            file.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let year = attr("CCLICopyrightYear");
    let publisher = attr("CCLIPublisher");
    let copyright = match (year.is_empty(), publisher.is_empty()) {
        (false, false) => format!("© {year} {publisher}"),
        (false, true) => format!("© {year}"),
        (true, false) => publisher,
        (true, true) => String::new(),
    };
    // The arrangement the document plays, when it names one.
    let order = root
        .descendants()
        .filter(|n| n.has_tag_name("RVSongArrangement"))
        .find(|a| {
            let chosen = attr("selectedArrangementID");
            !chosen.is_empty() && a.attribute("uuid") == Some(chosen.as_str())
        })
        .map(|a| {
            a.descendants()
                .filter(|n| n.has_tag_name("NSString"))
                .filter_map(|n| n.text())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    match (Draft {
        title,
        author,
        copyright,
        ccli: number,
        sections,
        order,
    })
    .build()
    {
        Some(song) => Parsed::Song(song),
        None => Parsed::NotASong,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rtf(words: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(format!(
            "{{\\rtf1\\ansi\\ansicpg1252{{\\fonttbl\\f0\\fswiss Helvetica;}}\\f0 {}}}",
            words.replace('\n', "\\\n")
        ))
    }

    #[test]
    fn reads_groups_slides_and_ccli() {
        let xml = format!(
            "<?xml version=\"1.0\"?><RVPresentationDocument versionNumber=\"600\" \
             CCLISongTitle=\"Grace\" CCLIAuthor=\"John Newton\" CCLISongNumber=\"22025\" \
             CCLICopyrightYear=\"1779\" CCLIPublisher=\"Public Domain\"><array rvXMLIvarName=\"groups\">\
             <RVSlideGrouping name=\"Verse 1\" uuid=\"A\"><array rvXMLIvarName=\"slides\">\
             <RVDisplaySlide><array rvXMLIvarName=\"displayElements\"><RVTextElement>\
             <NSString rvXMLIvarName=\"RTFData\">{}</NSString></RVTextElement></array></RVDisplaySlide>\
             </array></RVSlideGrouping><RVSlideGrouping name=\"Chorus\" uuid=\"B\"><array rvXMLIvarName=\"slides\">\
             <RVDisplaySlide><array rvXMLIvarName=\"displayElements\"><RVTextElement>\
             <NSString rvXMLIvarName=\"RTFData\">{}</NSString></RVTextElement></array></RVDisplaySlide>\
             </array></RVSlideGrouping></array></RVPresentationDocument>",
            rtf("Amazing grace\nhow sweet"),
            rtf("My chains are gone")
        );
        let Parsed::Song(song) = parse(&xml, Path::new("Grace.pro6")) else {
            panic!("a song");
        };
        assert_eq!(song.title, "Grace");
        assert_eq!(song.artist, "John Newton");
        assert_eq!(song.copyright.as_deref(), Some("© 1779 Public Domain"));
        assert_eq!(song.ccli_number.as_deref(), Some("22025"));
        assert_eq!(
            song.text,
            "[Verse 1]\nAmazing grace\nhow sweet\n\n[Chorus]\nMy chains are gone"
        );
    }

    #[test]
    fn a_plain_presentation_is_not_a_song() {
        let xml = "<RVPresentationDocument versionNumber=\"600\"><RVSlideGrouping name=\"\">\
                   </RVSlideGrouping></RVPresentationDocument>";
        assert!(matches!(
            parse(xml, Path::new("Notes.pro6")),
            Parsed::NotASong
        ));
    }
}
