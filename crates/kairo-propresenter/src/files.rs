//! The folder of files ProPresenter 7 to 21 keeps: `Libraries/*/*.pro`,
//! `Playlists`, `Themes` and `Configuration`. Each file is one Protobuf
//! message. It is read into the JSON the version 22 database gives, so
//! everything after this is shared. Field numbers are those of
//! <https://github.com/greyshirtguy/ProPresenter7-Proto>, the same from 7.16
//! to 21.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use kairo_domain::lyrics::propresenter::{ProtoReader, WireValue};
use serde_json::{Map, Value, json};

use crate::json::{num, text};
use crate::{Document, Error};

enum Kind {
    Text,
    /// A UUID message, as its text.
    Uuid,
    Flag,
    Whole,
    Real,
    Message(&'static [Field]),
    /// A message whose fields belong to the one around it.
    Flat(&'static [Field]),
    /// A URL message, as the path of the file here. Left out when it is gone.
    File,
    /// The same, as the [`crate::Song::path`] of a presentation.
    Song,
}
use Kind::{File, Flag, Flat, Message, Real, Song, Text, Uuid, Whole};

/// Number, dotted place in the JSON, what it holds, and whether it repeats.
struct Field(u32, &'static str, Kind, bool);

const fn one(number: u32, place: &'static str, kind: Kind) -> Field {
    Field(number, place, kind, false)
}

const fn many(number: u32, place: &'static str, kind: Kind) -> Field {
    Field(number, place, kind, true)
}

static UUID: [Field; 1] = [one(1, "id", Text)];
static COLOR: [Field; 4] = [
    one(1, "red", Real),
    one(2, "green", Real),
    one(3, "blue", Real),
    one(4, "alpha", Real),
];
static POINT: [Field; 2] = [one(1, "x", Real), one(2, "y", Real)];
static SIZE: [Field; 2] = [one(1, "width", Real), one(2, "height", Real)];
static GRADIENT: [Field; 2] = [
    one(2, "angle", Real),
    many(4, "stops", Message(&[one(1, "color", Message(&COLOR))])),
];
static MEDIA: [Field; 1] = [one(2, "file", File)];
static PATH: [Field; 3] = [
    one(1, "closed", Flag),
    many(
        2,
        "points",
        Message(&[
            one(1, "point", Message(&POINT)),
            one(2, "q0", Message(&POINT)),
            one(3, "q1", Message(&POINT)),
            one(4, "curved", Flag),
        ]),
    ),
    one(3, "shape", Message(&[one(1, "type", Whole)])),
];
static SHADOW: [Field; 6] = [
    one(2, "angle", Real),
    one(3, "offset", Real),
    one(4, "radius", Real),
    one(5, "color", Message(&COLOR)),
    one(6, "opacity", Real),
    one(7, "enable", Flag),
];
static ATTRIBUTES: [Field; 8] = [
    one(
        1,
        "font",
        Message(&[
            one(1, "name", Text),
            one(2, "size", Real),
            one(8, "bold", Flag),
            one(9, "family", Text),
        ]),
    ),
    one(2, "capitalization", Whole),
    one(3, "fill.text_solid_fill", Message(&COLOR)),
    one(
        6,
        "paragraph_style",
        Message(&[
            one(1, "alignment", Whole),
            one(5, "line_height_multiple", Real),
        ]),
    ),
    one(7, "kerning", Real),
    one(11, "stroke_width", Real),
    one(12, "stroke_color", Message(&COLOR)),
    one(
        14,
        "fill.text_gradient_fill",
        Message(&[one(1, "gradient", Message(&GRADIENT))]),
    ),
];
static ELEMENT: [Field; 10] = [
    one(2, "name", Text),
    one(
        3,
        "bounds",
        Message(&[
            one(1, "origin", Message(&POINT)),
            one(2, "size", Message(&SIZE)),
        ]),
    ),
    one(4, "rotation", Real),
    one(5, "opacity", Real),
    one(8, "path", Message(&PATH)),
    one(
        9,
        "fill",
        Message(&[
            one(1, "FillType.color", Message(&COLOR)),
            one(2, "FillType.gradient", Message(&GRADIENT)),
            one(3, "FillType.media", Message(&MEDIA)),
            one(4, "enable", Flag),
        ]),
    ),
    one(
        10,
        "stroke",
        Message(&[
            one(2, "width", Real),
            one(3, "color", Message(&COLOR)),
            one(5, "enable", Flag),
        ]),
    ),
    one(
        13,
        "text",
        Message(&[
            one(3, "attributes", Message(&ATTRIBUTES)),
            one(4, "shadow", Message(&SHADOW)),
            one(5, "rtf_data", Text),
            one(6, "vertical_alignment", Whole),
            one(7, "scale_behavior", Whole),
        ]),
    ),
    one(15, "flipMode", Whole),
    one(16, "hidden", Flag),
];
static SLIDE: [Field; 5] = [
    many(
        1,
        "elements",
        Message(&[one(1, "element", Message(&ELEMENT)), one(4, "info", Whole)]),
    ),
    one(4, "draws_background_color", Flag),
    one(5, "background_color", Message(&COLOR)),
    one(6, "size", Message(&SIZE)),
    one(7, "uuid", Uuid),
];
static CUE: [Field; 2] = [
    one(1, "uuid", Uuid),
    many(
        10,
        "actions",
        Message(&[
            one(
                20,
                "ActionTypeData.media",
                Message(&[one(5, "element", Message(&MEDIA))]),
            ),
            one(
                23,
                "ActionTypeData.slide",
                Message(&[one(
                    2,
                    "Slide.presentation",
                    Message(&[one(1, "base_slide", Message(&SLIDE))]),
                )]),
            ),
        ]),
    ),
];
static PRESENTATION: [Field; 7] = [
    one(3, "name", Text),
    one(10, "selected_arrangement", Uuid),
    many(
        11,
        "arrangements",
        Message(&[one(1, "uuid", Uuid), many(3, "group_identifiers_v2", Uuid)]),
    ),
    many(
        12,
        "cue_group_placements",
        Message(&[
            one(
                1,
                "meta",
                Message(&[one(1, "uuid", Uuid), one(2, "Kind.group.name", Text)]),
            ),
            many(2, "children", Message(&[one(1, "meta.uuid", Text)])),
        ]),
    ),
    many(13, "cues", Message(&CUE)),
    one(
        14,
        "ccli",
        Message(&[
            one(1, "author", Text),
            one(3, "song_title", Text),
            one(4, "publisher", Text),
            one(5, "copyright_year", Whole),
            one(6, "song_number", Whole),
        ]),
    ),
    one(15, "bible_reference", Message(&[one(2, "book_name", Text)])),
];
static THEME: [Field; 1] = [many(
    3,
    "slides",
    Message(&[one(1, "base_slide", Message(&SLIDE)), one(2, "name", Text)]),
)];
static PLAYLIST_ITEM: [Field; 4] = [
    one(
        4,
        "meta.Kind.item.ItemType.presentation",
        Message(&[one(1, "document_path.RelativeFilePath.local.path", Song)]),
    ),
    one(5, "meta.Kind.item.ItemType.cue", Message(&CUE)),
    // The song a Planning Center item or a placeholder is linked to.
    one(6, "", Flat(&[one(2, "", Flat(&PLAYLIST_ITEM))])),
    one(8, "", Flat(&[one(1, "", Flat(&PLAYLIST_ITEM))])),
];
static PLAYLIST: [Field; 4] = [
    one(2, "meta.name", Text),
    many(9, "children", Message(&PLAYLIST)),
    one(12, "", Flat(&[many(1, "children", Message(&PLAYLIST))])),
    one(
        13,
        "",
        Flat(&[many(1, "children", Message(&PLAYLIST_ITEM))]),
    ),
];
static PLAYLISTS: [Field; 2] = [
    one(2, "type", Whole),
    many(3, "playlists", Message(&PLAYLIST)),
];
static TIMERS: [Field; 1] = [many(
    3,
    "timers",
    Message(&[
        one(1, "uuid", Uuid),
        one(2, "name", Text),
        one(
            10,
            "configuration",
            Message(&[
                one(
                    1,
                    "TimerType.countdown",
                    Message(&[one(1, "duration", Real)]),
                ),
                one(
                    2,
                    "TimerType.countdown_to_time",
                    Message(&[one(1, "time_of_day", Real), one(2, "period", Whole)]),
                ),
                one(4, "allows_overrun", Flag),
            ]),
        ),
    ]),
)];
static MESSAGES: [Field; 1] = [many(
    2,
    "messages",
    Message(&[one(1, "uuid", Uuid), one(10, "message_text", Text)]),
)];
static URL: [Field; 2] = [
    one(1, "absolute", Text),
    one(4, "", Flat(&[one(1, "root", Whole), one(2, "path", Text)])),
];

/// What the files' own references are relative to.
struct Places<'a> {
    workspace: &'a Path,
    /// The folder of the file being read.
    beside: &'a Path,
    /// Each presentation's [`crate::Song::path`] by its full path.
    songs: &'a HashMap<PathBuf, String>,
}

impl Places<'_> {
    /// The file a URL message names. A library copied from another computer
    /// still names that computer's folders, so what sits in this workspace
    /// is looked for here first.
    fn file(&self, url: &[u8]) -> Result<Option<PathBuf>, String> {
        let url = decode(url, &URL, self)?;
        // Windows accepts both separators.
        let local = text(&url["path"]).replace('\\', "/");
        let absolute = plain_path(text(&url["absolute"]));
        let relative = local.trim_start_matches('/');
        let mut places = Vec::new();
        if !relative.is_empty() {
            let base = match num(&url["root"]).unwrap_or_default() as u8 {
                10 => Some(self.workspace.to_path_buf()),
                12 => Some(self.beside.to_path_buf()),
                1 => Some(PathBuf::from("/")),
                2 => dirs::home_dir(),
                3 => dirs::document_dir(),
                4 => dirs::download_dir(),
                5 => dirs::audio_dir(),
                6 => dirs::picture_dir(),
                7 => dirs::video_dir(),
                8 => dirs::config_dir(),
                9 => Some(PathBuf::from("/Users/Shared")),
                11 => dirs::desktop_dir(),
                _ => None,
            };
            places.extend(base.map(|base| base.join(relative)));
        }
        for path in [&absolute, &local] {
            for folder in ["/Libraries/", "/Media/"] {
                if let Some(at) = path.rfind(folder) {
                    places.insert(0, self.workspace.join(&path[at + 1..]));
                }
            }
        }
        if !absolute.is_empty() {
            places.push(PathBuf::from(absolute));
        }
        Ok(places.into_iter().find(|path| path.is_file()))
    }
}

/// `file:///Users/me/A%20b.png` or `C:\Users\me\a.png` as a path.
fn plain_path(url: &str) -> String {
    let Some(path) = url.strip_prefix("file://") else {
        return url.replace('\\', "/");
    };
    let path = percent_encoding::percent_decode_str(path)
        .decode_utf8_lossy()
        .replace('\\', "/");
    // `/C:/Users` has a drive, not a root.
    match path.strip_prefix('/') {
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => drive.to_owned(),
        _ => path,
    }
}

fn decode(bytes: &[u8], fields: &'static [Field], places: &Places) -> Result<Value, String> {
    let mut out = json!({});
    fill(&mut out, bytes, fields, places)?;
    Ok(out)
}

fn fill(
    out: &mut Value,
    bytes: &[u8],
    fields: &'static [Field],
    places: &Places,
) -> Result<(), String> {
    let mut reader = ProtoReader::new(bytes);
    while let Some((number, wire)) = reader.read()? {
        let Some(Field(_, place, kind, repeats)) = fields.iter().find(|f| f.0 == number) else {
            continue;
        };
        let value = match (kind, wire) {
            (Flat(fields), WireValue::Bytes(bytes)) => {
                fill(out, bytes, fields, places)?;
                continue;
            }
            (Message(fields), WireValue::Bytes(bytes)) => decode(bytes, fields, places)?,
            (Text, WireValue::Bytes(bytes)) => json!(String::from_utf8_lossy(bytes)),
            (Uuid, WireValue::Bytes(bytes)) => decode(bytes, &UUID, places)?["id"].take(),
            (File, WireValue::Bytes(url)) => match places.file(url)? {
                Some(path) => json!(path.to_string_lossy()),
                None => continue,
            },
            (Song, WireValue::Bytes(url)) => {
                let full = places.file(url)?.and_then(|p| p.canonicalize().ok());
                match full.and_then(|p| places.songs.get(&p)) {
                    Some(path) => json!(path),
                    None => continue,
                }
            }
            (Flag, WireValue::Varint(v)) => json!(v != 0),
            (Whole, WireValue::Varint(v)) => json!(v),
            (Real, WireValue::Double(v)) => json!(v),
            (Real, WireValue::Float(v)) => json!(v),
            _ => return Err("That file is not a valid ProPresenter document.".into()),
        };
        let slot = slot(out, place);
        if *repeats {
            match slot {
                Value::Array(list) => list.push(value),
                _ => *slot = json!([value]),
            }
        } else {
            *slot = value;
        }
    }
    // Protobuf leaves out what is zero or empty.
    for Field(_, place, kind, repeats) in fields {
        let empty = match kind {
            _ if *repeats => continue,
            Text | Uuid => json!(""),
            Flag => json!(false),
            Whole => json!(0),
            Real => json!(0.0),
            _ => continue,
        };
        let slot = slot(out, place);
        if slot.is_null() {
            *slot = empty;
        }
    }
    Ok(())
}

fn slot<'a>(value: &'a mut Value, place: &str) -> &'a mut Value {
    place.split('.').fold(value, |value, key| &mut value[key])
}

/// Every document in the folder, and how many could not be read.
pub fn documents(workspace: &Path) -> Result<(Vec<Document>, usize), Error> {
    let libraries = workspace.join("Libraries");
    // A folder Kairo may not open is an error, not an empty library.
    std::fs::read_dir(&libraries)?;
    let presentations = files_under(&libraries, &|file| {
        file.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pro"))
    });
    let songs: HashMap<PathBuf, String> = presentations
        .iter()
        .filter_map(|file| {
            let path = relative(&file.with_extension(""), &libraries);
            Some((file.canonicalize().ok()?, path))
        })
        .collect();
    let mut found = Vec::new();
    let mut unreadable = 0;
    let mut add = |kind: &str, path: String, file: &Path, fields: &'static [Field]| {
        let places = Places {
            workspace,
            beside: file.parent().unwrap_or(workspace),
            songs: &songs,
        };
        let root = std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|bytes| match bytes.len() {
                0 => Err("the file is empty".into()),
                _ => decode(&bytes, fields, &places),
            });
        match root {
            Ok(root) => found.push(Document {
                kind: kind.into(),
                path,
                root,
            }),
            Err(error) => {
                tracing::warn!(%kind, %path, %error, "[ProPresenter] unreadable document");
                unreadable += 1;
            }
        }
    };
    for file in &presentations {
        let path = relative(&file.with_extension(""), &libraries);
        add("Presentation", path, file, &PRESENTATION);
    }
    let themes = workspace.join("Themes");
    for file in files_under(&themes, &|file| file.ends_with("Theme")) {
        add("Theme", relative(&file, &themes), &file, &THEME);
    }
    for file in files_under(&workspace.join("Playlists"), &|_| true) {
        add("Playlists", file_name(&file), &file, &PLAYLISTS);
    }
    for (name, fields) in [("Timers", &TIMERS), ("Messages", &MESSAGES)] {
        let file = workspace.join("Configuration").join(name);
        if file.is_file() {
            add(name, String::new(), &file, fields);
        }
    }
    for document in &mut found {
        match document.kind.as_str() {
            "Presentation" => presentation(document),
            "Playlists" => {
                document.kind = match num(&document.root["type"]).unwrap_or_default() as u8 {
                    1 => "PlaylistLibrary",
                    2 => "PlaylistMedia",
                    0 if document.path == "Library" => "PlaylistLibrary",
                    0 if document.path == "Media" => "PlaylistMedia",
                    // Audio.
                    _ => "",
                }
                .into();
            }
            _ => {}
        }
    }
    Ok((found, unreadable))
}

/// What the version 22 database keeps differently.
fn presentation(document: &mut Document) {
    let root = &mut document.root;
    if text(&root["name"]).trim().is_empty() {
        root["name"] = json!(document.path.rsplit('/').next());
    }
    // Written empty for presentations that are not scripture.
    if text(&root["bible_reference"]["book_name"]).is_empty() {
        root["bible_reference"] = Value::Null;
    }
    if let Value::Array(cues) = root["cues"].take() {
        let by_id: Map<String, Value> = cues
            .into_iter()
            .map(|cue| (text(&cue["uuid"]).to_owned(), cue))
            .collect();
        root["cues"] = by_id.into();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The path below `folder`, with `/` on every system.
fn relative(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Files that pass `keep`, in the same order every time, without hidden ones.
fn files_under(folder: &Path, keep: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    fn walk(folder: &Path, keep: &dyn Fn(&Path) -> bool, depth: u8, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if file_name(&path).starts_with('.') {
                continue;
            }
            if path.is_dir() {
                // Deep enough for any library; ends a link to a folder above.
                if depth < 8 {
                    walk(&path, keep, depth + 1, out);
                }
            } else if keep(&path) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, keep, 0, &mut out);
    out.sort();
    out
}

fn is_workspace(folder: &Path) -> bool {
    folder.join("Libraries").is_dir()
}

/// When anything in the workspace was last saved.
fn changed(workspace: &Path) -> Option<SystemTime> {
    ["Libraries", "Playlists", "Configuration"]
        .iter()
        .filter_map(|name| {
            std::fs::metadata(workspace.join(name))
                .ok()?
                .modified()
                .ok()
        })
        .max()
}

fn newest(folders: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    folders
        .into_iter()
        .filter(|folder| is_workspace(folder))
        .max_by_key(|folder| changed(folder))
}

fn inside(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

/// The workspace `folder` is, sits in, or holds.
pub fn folder_in(folder: &Path) -> Option<PathBuf> {
    folder
        .ancestors()
        // A library, or the folder of libraries, picked by hand.
        .take(3)
        .find(|f| is_workspace(f))
        .map(Path::to_path_buf)
        .or_else(|| newest(inside(folder)))
}

/// The folder in use, which can be anywhere: where ProPresenter says it is,
/// else the newest in the places it makes them.
///
/// shortcut: on Windows, a version 20 or 21 workspace in a folder of the
/// user's own is not looked up; read `Workspaces=` of `PathSettings.proPaths`
/// if picking the folder by hand proves too much.
pub fn find(support: &Path) -> Option<PathBuf> {
    if let Some(folder) = recorded().filter(|f| is_workspace(f)) {
        return Some(folder);
    }
    let settings =
        std::fs::read_to_string(support.join("PathSettings.proPaths")).unwrap_or_default();
    newest(
        base_folder(&settings)
            .into_iter()
            .chain(dirs::document_dir().map(|d| d.join("ProPresenter")))
            .chain(inside(&support.join("UserWorkspaces")))
            .chain(inside(&support.join("LocalWorkspaces"))),
    )
}

/// The `Base=C:\…;` line of ProPresenter 7's settings on Windows.
fn base_folder(settings: &str) -> Option<PathBuf> {
    settings.lines().find_map(|line| {
        let path = line
            .trim_start_matches('\u{feff}')
            .trim()
            .strip_prefix("Base=")?;
        // Written with each backslash doubled.
        Some(PathBuf::from(
            path.trim_end_matches(';').replace("\\\\", "\\"),
        ))
    })
}

#[cfg(target_os = "macos")]
fn recorded() -> Option<PathBuf> {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args([
            "read",
            "com.renewedvision.propresenter",
            "applicationShowDirectory",
        ])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    let path = path.trim();
    match path.strip_prefix("~/") {
        Some(rest) => Some(dirs::home_dir()?.join(rest)),
        None => (!path.is_empty()).then(|| PathBuf::from(path)),
    }
}

#[cfg(not(target_os = "macos"))]
fn recorded() -> Option<PathBuf> {
    None
}
