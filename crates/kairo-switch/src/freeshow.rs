//! FreeShow: each show is `Shows/<name>.show`, JSON `[id, show]`. A show's
//! slides sit in a map; the active layout lists them in order, and a parent
//! slide's `children` continue its group. Projects (`Config/projects.json`)
//! become playlists.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::parts::{Draft, Section};
use crate::{Error, Library, Song, SongPlaylist, files_under};

/// FreeShow's data folder: the `dataPath` its settings name (in
/// `freeshow/config.json` under the system's app-settings folder), then
/// `Documents/FreeShow`.
pub fn folders(documents: Option<&Path>) -> Vec<PathBuf> {
    let chosen = dirs::config_dir()
        .map(|dir| dir.join("freeshow").join("config.json"))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|config| config["dataPath"].as_str().map(PathBuf::from));
    chosen
        .into_iter()
        .chain(documents.map(|d| d.join("FreeShow")))
        .collect()
}

pub fn library_in(folder: &Path) -> Option<PathBuf> {
    [folder.to_path_buf(), folder.join("FreeShow")]
        .into_iter()
        .find(|root| root.join("Shows").is_dir())
        .or_else(|| {
            // The Shows folder itself was chosen.
            let parent = folder.parent()?;
            (folder.file_name()? == "Shows").then(|| parent.to_path_buf())
        })
}

pub fn read(root: &Path) -> Result<Library, Error> {
    let mut library = Library::default();
    let files = files_under(&root.join("Shows"), &|p| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("show"))
    });
    for file in files {
        let parsed = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let Some(parsed) = parsed else {
            library.unreadable += 1;
            continue;
        };
        let id = parsed[0].as_str().unwrap_or_default();
        let show = &parsed[1];
        if !show.is_object() {
            library.unreadable += 1;
            continue;
        }
        match song(show) {
            Some(song) => library.songs.push(Song {
                path: key(id, &file),
                song,
            }),
            None => library.other_presentations += 1,
        }
    }
    library.playlists = projects(root, &library.songs);
    Ok(library)
}

fn key(id: &str, file: &Path) -> String {
    if id.is_empty() {
        format!("freeshow:{}", file.display())
    } else {
        format!("freeshow:{id}")
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The words of one slide: each text item's lines, each line its runs.
fn words(slide: &Value) -> String {
    slide["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["lines"].as_array())
        .flat_map(|lines| {
            lines.iter().map(|line| {
                line["text"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|run| text(&run["value"]))
                    .collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn song(show: &Value) -> Option<kairo_domain::lyrics::propresenter::ProPresenterSong> {
    let slides = show["slides"].as_object()?;
    let layout_id = text(&show["settings"]["activeLayout"]);
    let layouts = show["layouts"].as_object();
    let layout = layouts
        .and_then(|l| l.get(layout_id))
        .or_else(|| layouts.and_then(|l| l.values().next()));
    // Layout order; without a layout, every parent slide once.
    let order: Vec<String> = match layout {
        Some(layout) => layout["slides"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| !s["disabled"].as_bool().unwrap_or(false))
            .map(|s| text(&s["id"]).to_owned())
            .filter(|id| slides.contains_key(id))
            .collect(),
        None => Vec::new(),
    };
    let children: std::collections::HashSet<&str> = slides
        .values()
        .flat_map(|s| s["children"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    let mut sections: Vec<Section> = slides
        .iter()
        .filter(|(id, _)| !children.contains(id.as_str()))
        .map(|(id, slide)| {
            let mut all = vec![words(slide)];
            all.extend(
                slide["children"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|child| slides.get(child))
                    .map(words),
            );
            Section {
                id: id.clone(),
                name: text(&slide["group"]).trim().to_owned(),
                slides: all,
            }
        })
        .collect();
    // Sections the layout plays come first, in its order.
    sections.sort_by_key(|s| order.iter().position(|o| *o == s.id).unwrap_or(usize::MAX));
    let meta = &show["meta"];
    let category = text(&show["category"]);
    let sung = category == "song"
        || !text(&meta["CCLI"]).is_empty()
        || sections
            .iter()
            .any(|s| kairo_propresenter::sounds_sung(&s.name));
    if !sung {
        return None;
    }
    let title = [text(&meta["title"]), text(&show["name"])]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .unwrap_or_default();
    let author = [
        text(&meta["artist"]),
        text(&meta["author"]),
        text(&meta["composer"]),
    ]
    .into_iter()
    .find(|t| !t.trim().is_empty())
    .unwrap_or_default();
    Draft {
        title: title.to_owned(),
        author: author.to_owned(),
        copyright: text(&meta["copyright"]).to_owned(),
        ccli: text(&meta["CCLI"]).to_owned(),
        sections,
        order,
    }
    .build()
}

/// Projects whose shows include songs, as playlists in their show order.
fn projects(root: &Path, songs: &[Song]) -> Vec<SongPlaylist> {
    let file = root.join("Config").join("projects.json");
    let Some(data) = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return Vec::new();
    };
    let mut lists: Vec<(f64, SongPlaylist)> = data["projects"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, project)| {
            let songs: Vec<String> = project["shows"]
                .as_array()?
                .iter()
                .filter(|s| matches!(s["type"].as_str(), None | Some("show")))
                .map(|s| format!("freeshow:{}", text(&s["id"])))
                .filter(|key| songs.iter().any(|song| song.path == *key))
                .collect();
            (!songs.is_empty()).then(|| {
                let name = text(&project["name"]).trim();
                (
                    project["created"].as_f64().unwrap_or(0.0),
                    SongPlaylist {
                        name: if name.is_empty() {
                            "FreeShow project".into()
                        } else {
                            name.into()
                        },
                        songs,
                    },
                )
            })
        })
        .collect();
    lists.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    lists.into_iter().map(|(_, l)| l).collect()
}
