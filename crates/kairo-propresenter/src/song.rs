//! A presentation as a song.

use kairo_domain::lyrics::propresenter::{ProPresenterSong, SongParts, build_song};
use serde_json::Value;

use crate::json::{at, list, num, text, words};

fn slide(cue: &Value) -> impl Iterator<Item = &Value> {
    list(&cue["actions"])
        .iter()
        .map(|a| at(a, "ActionTypeData.slide.Slide.presentation.base_slide"))
        .filter(|s| s.is_object())
}

fn cue_words(cue: &Value) -> String {
    slide(cue)
        .flat_map(|s| list(&s["elements"]))
        .map(|e| &e["element"])
        .filter(|e| e["hidden"] != true)
        .map(words)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Cues in the order their groups play.
fn cue_ids(root: &Value) -> impl Iterator<Item = &str> {
    list(&root["cue_group_placements"])
        .iter()
        .flat_map(|g| list(&g["children"]))
        .map(|c| text(at(c, "meta.uuid")))
}

/// The first slide with words: the song's design.
pub fn first_slide(root: &Value) -> Option<&Value> {
    cue_ids(root)
        .map(|id| &root["cues"][id])
        .find(|cue| !cue_words(cue).is_empty())
        .and_then(|cue| slide(cue).next())
}

const SECTIONS: [&str; 9] = [
    "verse", "chorus", "bridge", "refrain", "tag", "intro", "outro", "ending", "vamp",
];

/// Whether a section's name marks a song: "Verse 2", or short as "V2", "C"
/// or "Ch 1".
pub fn sounds_sung(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    let short = name
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end();
    matches!(short, "v" | "c" | "ch") || SECTIONS.iter().any(|s| name.contains(s))
}

/// `None` for a presentation that is not a song: no CCLI details and no
/// group named like a part of one.
pub fn read(root: &Value) -> Option<ProPresenterSong> {
    let ccli = &root["ccli"];
    let groups: Vec<(String, String, Vec<String>)> = list(&root["cue_group_placements"])
        .iter()
        .map(|g| {
            (
                text(at(g, "meta.uuid")).to_owned(),
                text(at(g, "meta.Kind.group.name")).to_owned(),
                list(&g["children"])
                    .iter()
                    .map(|c| text(at(c, "meta.uuid")).to_owned())
                    .collect(),
            )
        })
        .collect();
    let number = ccli["song_number"].as_u64().unwrap_or_default();
    let sung = number > 0
        || !text(&ccli["author"]).is_empty()
        || groups.iter().any(|(_, name, _)| sounds_sung(name));
    if !sung {
        return None;
    }
    let cues = cue_ids(root)
        .map(|id| (id.to_owned(), cue_words(&root["cues"][id])))
        .filter(|(_, words)| !words.is_empty())
        .collect();
    let chosen = text(&root["selected_arrangement"]);
    let order = list(&root["arrangements"])
        .iter()
        .find(|a| !chosen.is_empty() && text(&a["uuid"]) == chosen)
        .map(|a| {
            list(&a["group_identifiers_v2"])
                .iter()
                // Either the id itself or a list entry holding it.
                .map(|id| match id {
                    Value::String(id) => id.clone(),
                    other => text(&other["uuid"]).to_owned(),
                })
                .collect()
        })
        .unwrap_or_default();
    build_song(SongParts {
        name: text(&root["name"]).trim().to_owned(),
        groups,
        order,
        cues,
        author: text(&ccli["author"]).trim().to_owned(),
        copyright_year: num(&ccli["copyright_year"]).unwrap_or_default() as u64,
        song_title: text(&ccli["song_title"]).trim().to_owned(),
        publisher: text(&ccli["publisher"]).trim().to_owned(),
        song_number: number,
    })
    .ok()
}
