//! EasyWorship 6, 7 and 8: `Songs.db` (table `song`) and `SongWords.db`
//! (table `word`, RTF in `words`) sit together in the profile's
//! `Databases/Data` folder, under `Public Documents\Softouch\EasyWorship`
//! on Windows and `/Users/Shared/Softouch/Easyworship` on a Mac. Slides are separated by blank lines; a slide whose first
//! line is "Verse 1", "Chorus" and the like starts that section.

use std::path::{Path, PathBuf};

use kairo_domain::lyrics::rtf::rtf_to_plain_text;

use crate::parts::{Draft, Section};
use crate::{Error, Library, Song, files_under, sqlite_copy};

const LABELS: [&str; 11] = [
    "verse",
    "chorus",
    "bridge",
    "pre-chorus",
    "pre chorus",
    "intro",
    "ending",
    "tag",
    "outro",
    "other",
    "slide",
];

/// Where EasyWorship keeps its profiles: each profile file's data folder
/// first (`AppInstDataDir` in `Profiles/*.ewp`), then the usual places.
pub fn folders() -> Vec<PathBuf> {
    let shared = PathBuf::from("/Users/Shared/Softouch");
    let mut out = profile_dirs(&shared.join("Easyworship.v8").join("Profiles"));
    out.push(shared.join("Easyworship"));
    let public = std::env::var_os("PUBLIC").map(PathBuf::from);
    out.extend(
        public
            .into_iter()
            .map(|p| p.join("Documents").join("Softouch").join("EasyWorship")),
    );
    out.push(PathBuf::from(
        r"C:\Users\Public\Documents\Softouch\EasyWorship",
    ));
    if let Some(documents) = dirs::document_dir() {
        out.push(documents.join("Softouch").join("EasyWorship"));
    }
    out
}

/// The data folders the profile files name.
fn profile_dirs(profiles: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(profiles) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "ewp"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| {
            text.lines()
                .find_map(|l| l.trim().strip_prefix("AppInstDataDir="))
                .map(|dir| PathBuf::from(dir.trim()))
        })
        .collect()
}

/// The folder holding both databases; the newest one when there are several
/// profiles or versions. Backups in `Archive` are not the library.
pub fn library_in(folder: &Path) -> Option<PathBuf> {
    files_under(folder, &|p| {
        p.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("Songs.db"))
            && !p
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("Archive"))
    })
    .into_iter()
    .filter_map(|songs| {
        let dir = songs.parent()?.to_path_buf();
        dir.join("SongWords.db").is_file().then_some(dir)
    })
    .max_by_key(|dir| {
        std::fs::metadata(dir.join("Songs.db"))
            .and_then(|m| m.modified())
            .ok()
    })
}

pub fn read(dir: &Path) -> Result<Library, Error> {
    let temp = tempfile::tempdir()?;
    let songs = sqlite_copy(&dir.join("Songs.db"), &temp)?;
    let words = sqlite_copy(&dir.join("SongWords.db"), &temp)?;
    let mut library = Library::default();
    let text = |v: rusqlite::types::Value| match v {
        rusqlite::types::Value::Text(t) => t,
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Blob(b) => String::from_utf8_lossy(&b).into_owned(),
        _ => String::new(),
    };
    let rows: Vec<(i64, String, String, String, String)> = songs
        .prepare("SELECT rowid, title, author, copyright, reference_number FROM song")?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                text(r.get(1)?),
                text(r.get(2)?),
                text(r.get(3)?),
                text(r.get(4)?),
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut lookup = words.prepare("SELECT words FROM word WHERE song_id = ?1")?;
    for (id, title, author, copyright, ccli) in rows {
        let rtf: Option<String> = lookup
            .query_row([id], |r| r.get::<_, rusqlite::types::Value>(0).map(text))
            .ok();
        let Some(rtf) = rtf else {
            library.unreadable += 1;
            continue;
        };
        let song = Draft {
            title,
            author,
            copyright,
            ccli,
            sections: sections(&rtf),
            order: Vec::new(),
        }
        .build();
        match song {
            Some(song) => library.songs.push(Song {
                path: format!("easyworship:{id}"),
                song,
            }),
            None => library.unreadable += 1,
        }
    }
    Ok(library)
}

/// A label line: "Verse 2", "Chorus", "Pre-Chorus (x2)".
fn label(line: &str) -> Option<String> {
    let lower = line.trim().to_lowercase();
    let known = LABELS.iter().any(|l| lower.starts_with(l));
    (known && line.trim().chars().count() <= 24).then(|| line.trim().to_owned())
}

/// The words into sections: each labelled slide starts one; unlabelled
/// slides continue the one before.
pub(crate) fn sections(rtf: &str) -> Vec<Section> {
    let plain = if rtf.trim_start().starts_with("{\\rtf") {
        rtf_to_plain_text(rtf)
    } else {
        rtf.to_owned()
    };
    let mut out: Vec<Section> = Vec::new();
    let mut slide: Vec<&str> = Vec::new();
    let flush = |slide: &mut Vec<&str>, out: &mut Vec<Section>| {
        if slide.is_empty() {
            return;
        }
        let (name, words) = match label(slide[0]) {
            Some(name) => (Some(name), slide[1..].join("\n")),
            None => (None, slide.join("\n")),
        };
        match (name, out.last_mut()) {
            (None, Some(last)) => last.slides.push(words),
            (name, _) => out.push(Section {
                id: format!("s{}", out.len()),
                name: name.unwrap_or_default(),
                slides: vec![words],
            }),
        }
        slide.clear();
    };
    for line in plain.lines() {
        if line.trim().is_empty() {
            flush(&mut slide, &mut out);
        } else {
            slide.push(line);
        }
    }
    flush(&mut slide, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_start_sections_and_blank_lines_split_slides() {
        let rtf = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Tahoma;}}\\f0 Verse 1\\par Amazing grace\\par how sweet\\par\\par \
                   That saved a wretch\\par\\par Chorus\\par My chains are gone}";
        let sections = sections(rtf);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].name, "Verse 1");
        assert_eq!(
            sections[0].slides,
            vec!["Amazing grace\nhow sweet", "That saved a wretch"]
        );
        assert_eq!(sections[1].name, "Chorus");
        assert_eq!(sections[1].slides, vec!["My chains are gone"]);
    }

    #[test]
    fn unlabelled_words_are_one_unnamed_section() {
        let sections = sections("line one\nline two\n\nline three");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].name, "");
        assert_eq!(sections[0].slides.len(), 2);
    }
}
