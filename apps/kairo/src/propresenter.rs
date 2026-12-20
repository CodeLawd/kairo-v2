//! Brings another presentation app's library into Kairo: ProPresenter 7
//! (songs, playlists, themes, media, timers, messages) or the songs and
//! playlists of ProPresenter 6, EasyWorship, FreeShow, OpenLP and OpenSong.
//! What is new is offered, what is ticked is added. Nothing already in Kairo is replaced, so running it again
//! only adds what is missing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kairo_core::dialogs::{DialogKind, dialog_request};
use kairo_domain::collections::{SETLIST_MAX, SetlistCommand};
use kairo_domain::lyrics::LyricsImportSource;
use kairo_domain::media::MediaLibrary;
use kairo_domain::overlay::OverlayTheme;
use kairo_domain::program::{
    MAX_PROGRAM_TIMERS, MAX_SAVED_MESSAGES, ProgramSavedMessage, ProgramTimerDef, TimerKind,
    default_timer_theme,
};
use kairo_domain::settings::AppSettings;
use kairo_domain::theme_library::create_custom_theme;
use kairo_propresenter::{Library, MediaPlaylist, Song, Theme, TimerLength};
use kairo_switch::App;
use kairo_ui_kit::components::PlaylistPick;
use ui_theme::ops::Op;
use ui_transfer::Reply;
use ui_transfer::propresenter::{
    Choice, Found, From, Group, GroupKind, Item, ProPresenterBackend, Source,
};

use crate::services::ApplicationServices;
use crate::transfer::{ServicesTransfer, TransferCommitted};

impl ProPresenterBackend for ServicesTransfer {
    fn sources(&self, reply: Reply<Vec<Source>>) {
        let services = self.services.clone();
        self.services.spawn(async move {
            reply(
                services
                    .core
                    .blocking(sources)
                    .await
                    .map_err(|e| e.to_string()),
            );
        });
    }

    fn find(&self, from: From, reply: Reply<Option<Found>>) {
        let services = self.services.clone();
        self.services.spawn(async move {
            reply(find(&services, &from).await);
        });
    }

    fn import(&self, from: From, choice: Choice, playlist: PlaylistPick, reply: Reply<String>) {
        let services = self.services.clone();
        self.services.spawn(async move {
            reply(import(&services, &from, choice, playlist).await);
        });
    }

    fn choose_folder(&self, reply: Reply<Option<PathBuf>>) {
        let services = self.services.clone();
        self.services.spawn(async move {
            let picked = services
                .actions()
                .dialogs
                .pick(dialog_request(DialogKind::ImportLibrary, None))
                .await
                .map(|folders| folders.into_iter().next());
            reply(picked.map_err(|e| e.to_string()));
        });
    }
}

/// ProPresenter 7 and 22, read by `kairo_propresenter`; the rest by
/// `kairo_switch`.
const PROPRESENTER: &str = "propresenter";

/// Every app, ProPresenter first; each says whether its library is here.
fn sources() -> Vec<Source> {
    let mut out = vec![Source {
        app: PROPRESENTER.into(),
        name: "ProPresenter".into(),
        found: kairo_propresenter::find_workspace().is_some(),
        icon: icon(PROPRESENTER, &["ProPresenter.app", "ProPresenter 7.app"]),
    }];
    out.extend(
        [
            App::ProPresenter6,
            App::EasyWorship,
            App::FreeShow,
            App::OpenLp,
            App::OpenSong,
        ]
        .into_iter()
        .map(|app| Source {
            app: app.id().into(),
            name: app.name().into(),
            found: app.find().is_some(),
            icon: icon(app.id(), &[&format!("{}.app", app.name())]),
        }),
    );
    out
}

/// The installed app's own icon, saved once as a PNG Kairo can draw.
fn icon(app: &str, bundles: &[&str]) -> Option<PathBuf> {
    let home = dirs::home_dir();
    let bundle = bundles.iter().find_map(|name| {
        [
            Some(PathBuf::from("/Applications")),
            home.as_ref().map(|h| h.join("Applications")),
        ]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(name))
        .find(|path| path.is_dir())
    })?;
    let out = std::env::temp_dir()
        .join("kairo-app-icons")
        .join(format!("{app}.png"));
    if out.is_file() {
        return Some(out);
    }
    std::fs::create_dir_all(out.parent()?).ok()?;
    // The app itself, so a link to it does not get a shortcut badge.
    let png = icon_png(&bundle.canonicalize().ok()?)?;
    std::fs::write(&out, png).ok()?;
    Some(out)
}

#[cfg(target_os = "macos")]
fn icon_png(bundle: &Path) -> Option<Vec<u8>> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSSize, NSString};
    let image =
        NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&bundle.to_string_lossy()));
    image.setSize(NSSize::new(64., 64.));
    let tiff = image.TIFFRepresentation()?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
    // SAFETY: an empty dictionary of the type the method asks for.
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(png.to_vec())
}

#[cfg(not(target_os = "macos"))]
fn icon_png(_: &Path) -> Option<Vec<u8>> {
    None
}

fn app_name(app: &str) -> &'static str {
    App::from_id(app).map_or("ProPresenter", App::name)
}

async fn library(services: &ApplicationServices, from: &From) -> Result<Option<Library>, String> {
    let from = from.clone();
    services
        .core
        .blocking(move || {
            let folder = from.folder.as_deref();
            match App::from_id(&from.app) {
                None => folder
                    .map_or_else(
                        kairo_propresenter::find_workspace,
                        kairo_propresenter::workspace_in,
                    )
                    .map(|workspace| kairo_propresenter::read(&workspace))
                    .transpose()
                    .map_err(|e| e.to_string()),
                Some(app) => folder
                    .map_or_else(|| app.find(), |f| app.library_in(f))
                    .map(|path| app.read(&path))
                    .transpose()
                    .map_err(|e| e.to_string()),
            }
        })
        .await
        .map_err(|e| e.to_string())?
}

fn source(song: &Song) -> LyricsImportSource {
    LyricsImportSource::ProPresenter {
        title: song.song.title.clone(),
        artist: song.song.artist.clone(),
        text: song.song.text.clone(),
        copyright: song.song.copyright.clone(),
        ccli_number: song.song.ccli_number.clone(),
    }
}

/// The Kairo song each ProPresenter song already is, by its path.
async fn songs_here(
    services: &ApplicationServices,
    songs: &[Song],
) -> Result<HashMap<String, String>, String> {
    let previews = services
        .lyrics
        .preview_imports(songs.iter().map(source).collect())
        .await
        .map_err(|e| e.to_string())?;
    Ok(songs
        .iter()
        .zip(previews)
        .filter_map(|(song, preview)| Some((song.path.clone(), preview.ok()?.duplicate?.song_id)))
        .collect())
}

fn settings(services: &ApplicationServices) -> Result<AppSettings, String> {
    let all = services
        .settings_wiring
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_all();
    serde_json::from_value(all).map_err(|e| e.to_string())
}

fn media(services: &ApplicationServices) -> MediaLibrary {
    services
        .media
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .library()
}

/// The path of the same file in Kairo's media: same name, same size.
fn media_here(file: &Path, library: &MediaLibrary) -> Option<PathBuf> {
    let name = file.file_name()?.to_string_lossy();
    let size = std::fs::metadata(file).ok()?.len() as f64;
    library
        .items
        .iter()
        .map(|item| (Path::new(&item.path), item.size_bytes))
        .find(|(path, bytes)| {
            *bytes == size
                && path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() == name)
        })
        .map(|(path, _)| path.to_path_buf())
}

fn media_is_here(list: &MediaPlaylist, library: &MediaLibrary) -> bool {
    library.playlists.iter().any(|p| p.name == list.name)
        && list.files.iter().all(|f| media_here(f, library).is_some())
}

/// Lists have no id of their own that lasts, so their place tells two of one
/// name apart.
fn list_id(index: usize, name: &str) -> String {
    format!("{index}:{name}")
}

fn counted(name: &str, count: usize, unit: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{name} ({count} {unit}{s})")
}

const LOOK: &str = "look";

async fn find(services: &ApplicationServices, from: &From) -> Result<Option<Found>, String> {
    let name = app_name(&from.app);
    let Some(library) = library(services, from).await? else {
        return Ok(None);
    };
    let here = songs_here(services, &library.songs).await?;
    let settings = settings(services)?;
    let media = media(services);
    let lists = services.setlist.snapshot().lists;
    let has_theme = |id: &str| settings.theme_library.iter().any(|t| t.id == id);
    let item = |id: String, title: String| Item { id, title };

    let songs = library
        .songs
        .iter()
        .filter(|s| !here.contains_key(&s.path))
        .map(|s| item(s.path.clone(), s.song.title.clone()))
        .collect();
    let playlists = library
        .playlists
        .iter()
        .enumerate()
        .filter(|(_, list)| {
            let ids: Option<Vec<_>> = list.songs.iter().map(|s| here.get(s).cloned()).collect();
            ids.is_none_or(|ids| !lists.iter().any(|l| l.song_ids == ids))
        })
        .map(|(i, l)| item(list_id(i, &l.name), counted(&l.name, l.songs.len(), "song")))
        .collect();
    let themes = library
        .themes
        .iter()
        .filter(|t| !has_theme(&t.id))
        .map(|t| item(t.id.clone(), t.name.clone()))
        .collect();
    let look = library
        .lyrics_look
        .iter()
        .chain(&library.scripture_look)
        .any(|t| !has_theme(&t.id))
        .then(|| item(LOOK.into(), String::new()))
        .into_iter()
        .collect();
    let videos = library
        .media
        .iter()
        .enumerate()
        .filter(|(_, list)| !media_is_here(list, &media))
        .map(|(i, l)| item(list_id(i, &l.name), counted(&l.name, l.files.len(), "file")))
        .collect();
    let presentation = &settings.presentation;
    let timers = library
        .timers
        .iter()
        .filter(|t| !presentation.timers.iter().any(|have| have.id == t.id))
        .map(|t| item(t.id.clone(), t.name.clone()))
        .collect();
    let messages = library
        .messages
        .iter()
        .filter(|m| !presentation.messages.iter().any(|have| have.id == m.id))
        .map(|m| item(m.id.clone(), m.text.clone()))
        .collect();

    let groups: Vec<Group> = [
        (GroupKind::Songs, songs),
        (GroupKind::Playlists, playlists),
        (GroupKind::Themes, themes),
        (GroupKind::Look, look),
        (GroupKind::Media, videos),
        (GroupKind::Timers, timers),
        (GroupKind::Messages, messages),
    ]
    .into_iter()
    .filter(|(_, items): &(_, Vec<Item>)| !items.is_empty())
    .map(|(kind, items)| Group { kind, items })
    .collect();
    let mut left = Vec::new();
    match library.other_presentations {
        0 => {}
        1 => left.push(format!(
            "1 presentation isn’t a song, so it stays in {name}."
        )),
        n => left.push(format!(
            "{n} presentations aren’t songs, so they stay in {name}."
        )),
    }
    if library.unreadable > 0 {
        left.push(format!(
            "{} could not be read.",
            counted("Some of the library", library.unreadable, "file")
        ));
    }
    Ok(Some(Found {
        groups,
        note: (!left.is_empty()).then(|| left.join(" ")),
        lists: lists.into_iter().map(|l| (l.id, l.name)).collect(),
    }))
}

/// Each part is added by itself: one that fails is named in the result and
/// the rest still comes in.
async fn import(
    services: &Arc<ApplicationServices>,
    from: &From,
    choice: Choice,
    playlist: PlaylistPick,
) -> Result<String, String> {
    let name = app_name(&from.app);
    let library = library(services, from)
        .await?
        .ok_or(format!("{name}’s library is no longer where it was."))?;
    let wants = |kind: GroupKind, id: &str| choice.contains(&(kind, id.to_owned()));
    let mut report = Report::new(name);

    let mut ids = songs_here(services, &library.songs).await?;
    let songs: Vec<&Song> = library
        .songs
        .iter()
        .filter(|s| wants(GroupKind::Songs, &s.path) && !ids.contains_key(&s.path))
        .collect();
    if !songs.is_empty() {
        match services
            .lyrics
            .import_songs_batch(songs.iter().map(|s| source(s)).collect())
            .await
        {
            Ok(results) => {
                let before = ids.len();
                for (song, result) in songs.iter().zip(results) {
                    match result {
                        Ok(saved) => {
                            ids.insert(song.path.clone(), saved.id);
                        }
                        Err(error) => report.failed(&song.song.title, &error),
                    }
                }
                report.added(ids.len() - before, "song");
            }
            Err(error) => report.failed("the songs", &error.to_string()),
        }
    }

    let active = services.setlist.snapshot().active_id;
    let new: Vec<String> = songs
        .iter()
        .filter_map(|s| ids.get(&s.path).cloned())
        .collect();
    if !new.is_empty() {
        add_to_playlist(services, playlist, &new, name, &mut report);
    }
    let mut lists = 0;
    for (i, list) in library.playlists.iter().enumerate() {
        if !wants(GroupKind::Playlists, &list_id(i, &list.name)) {
            continue;
        }
        let songs: Vec<String> = list
            .songs
            .iter()
            .filter_map(|s| ids.get(s).cloned())
            .collect();
        if songs.is_empty() {
            report.failed(&list.name, "none of its songs were imported");
            continue;
        }
        match services.setlist.import_list(&list.name, &songs) {
            Ok(_) => lists += 1,
            Err(error) => report.failed(&list.name, &error.to_string()),
        }
    }
    report.added(lists, "playlist");
    // An import should not change which playlist is in use.
    if active.is_some() && services.setlist.snapshot().active_id != active {
        let _ = services
            .setlist
            .apply(SetlistCommand::Select { list_id: active });
    }

    let look = wants(GroupKind::Look, LOOK);
    let themes: Vec<&Theme> = library
        .themes
        .iter()
        .filter(|t| wants(GroupKind::Themes, &t.id))
        .collect();
    let looks: Vec<&Theme> = library
        .lyrics_look
        .iter()
        .chain(&library.scripture_look)
        .filter(|_| look)
        .collect();
    let live = services.is_live();
    if !themes.is_empty() || !looks.is_empty() {
        let added = themes.len();
        let have = settings(services)?.theme_library;
        let new: Vec<Theme> = themes
            .iter()
            .chain(&looks)
            .filter(|theme| !have.iter().any(|t| t.id == theme.id))
            .map(|theme| (*theme).clone())
            .collect();
        let defaults: Vec<Op> = looks
            .iter()
            .filter(|_| !live)
            .map(|t| Op::MakeDefault { id: t.id.clone() })
            .collect();
        let s = services.clone();
        let saved = services
            .core
            .blocking(move || {
                let folder = s.user_data().join(crate::theme::THEME_MEDIA_DIR);
                let now = kairo_now();
                let add = |t: Theme| {
                    let theme = keep_media(t.theme, &folder);
                    Op::Add(create_custom_theme(&t.name, &theme, t.kind, now, &t.id))
                };
                let ops: Vec<Op> = new.into_iter().map(add).chain(defaults).collect();
                crate::theme::persist(&s, &ops)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        match saved {
            Ok(()) => {
                report.added(added, "theme");
                if !looks.is_empty() && !live {
                    report.done.push("your ProPresenter look".into());
                } else if !looks.is_empty() {
                    report.notes.push(
                        "Your screens are live, so they kept their look. Choose the ProPresenter \
                         themes in Themes after the service."
                            .into(),
                    );
                }
            }
            Err(error) => report.failed("the themes", &error),
        }
    }

    let mut files = 0;
    for (i, list) in library.media.iter().enumerate() {
        if !wants(GroupKind::Media, &list_id(i, &list.name)) {
            continue;
        }
        match import_media(services, list).await {
            Ok(()) => files += list.files.len(),
            Err(error) => report.failed(&list.name, &error),
        }
    }
    report.added(files, "media file");

    if let Err(error) = import_presentation(services, &library, &wants, &mut report) {
        report.failed("timers and messages", &error);
    }

    services.core.publisher().emit(TransferCommitted);
    Ok(report.line())
}

fn add_to_playlist(
    services: &ApplicationServices,
    playlist: PlaylistPick,
    songs: &[String],
    name: &str,
    report: &mut Report,
) {
    let list_id = match playlist {
        PlaylistPick::None => return,
        PlaylistPick::New => None,
        PlaylistPick::List(id) => Some(id),
    };
    let added = services
        .setlist
        .add_songs(list_id.as_deref(), &format!("{name} songs"), songs);
    let state = match added {
        Ok(state) => state,
        Err(error) => return report.failed("the songs to your playlist", &error.to_string()),
    };
    let list = match &list_id {
        Some(id) => state.lists.iter().find(|l| &l.id == id),
        None => state.lists.first(),
    };
    let Some(list) = list else { return };
    let on = songs.iter().filter(|s| list.song_ids.contains(s)).count();
    report.notes.push(if on == songs.len() {
        format!("The songs are also in {}.", list.name)
    } else {
        format!(
            "{on} of the {} songs are also in {}: a playlist holds {SETLIST_MAX}.",
            songs.len(),
            list.name
        )
    });
}

/// Points a theme at Kairo's own copies of its pictures and videos.
fn keep_media(mut theme: OverlayTheme, folder: &Path) -> OverlayTheme {
    let paths = std::iter::once(&mut theme.background.media_path)
        .chain(theme.elements.iter_mut().map(|e| &mut e.media_path))
        .flatten();
    for path in paths {
        match crate::theme::keep_copy(folder, Path::new(&*path)) {
            Ok(copy) => *path = copy.to_string_lossy().into_owned(),
            // The theme still works from where the file is.
            Err(error) => {
                tracing::warn!(%error, "[ProPresenter] could not copy theme media into Kairo")
            }
        }
    }
    theme
}

async fn import_media(services: &ApplicationServices, list: &MediaPlaylist) -> Result<(), String> {
    let (id, files) = {
        let mut media = services.media.lock().unwrap_or_else(|e| e.into_inner());
        let mut library = media.library();
        // A file already in Kairo is listed, not copied again.
        let files: Vec<PathBuf> = list
            .files
            .iter()
            .map(|f| media_here(f, &library).unwrap_or_else(|| f.clone()))
            .collect();
        if !library.playlists.iter().any(|p| p.name == list.name) {
            library = media.create_playlist(&list.name);
        }
        let id = library
            .playlists
            .iter()
            .rfind(|p| p.name == list.name)
            .map(|p| p.id.clone());
        (id, files)
    };
    services
        .actions()
        .import_media_files(id, files)
        .await
        .map(|_| ())
}

fn import_presentation(
    services: &ApplicationServices,
    library: &Library,
    wants: &dyn Fn(GroupKind, &str) -> bool,
    report: &mut Report,
) -> Result<(), String> {
    let mut wiring = services
        .settings_wiring
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let settings: AppSettings =
        serde_json::from_value(wiring.get_all()).map_err(|e| e.to_string())?;
    let mut next = settings.presentation.clone();
    for timer in &library.timers {
        if !wants(GroupKind::Timers, &timer.id) || next.timers.iter().any(|t| t.id == timer.id) {
            continue;
        }
        if next.timers.len() >= MAX_PROGRAM_TIMERS {
            report.failed(&timer.name, "Kairo holds 20 timers");
            continue;
        }
        let (kind, duration_sec, target_time) = match &timer.length {
            TimerLength::Seconds(seconds) => (TimerKind::Countdown, *seconds, "10:00".into()),
            TimerLength::Until(clock) => (TimerKind::CountdownTo, 300.0, clock.clone()),
        };
        next.timers.push(ProgramTimerDef {
            id: timer.id.clone(),
            name: timer.name.clone(),
            kind,
            duration_sec,
            target_time,
            overrun: timer.overrun,
            // As a timer added in the booth looks.
            theme: default_timer_theme("#5eead4", "#f87171"),
            extra: Default::default(),
        });
    }
    for message in &library.messages {
        if !wants(GroupKind::Messages, &message.id)
            || next.messages.iter().any(|m| m.id == message.id)
        {
            continue;
        }
        if next.messages.len() >= MAX_SAVED_MESSAGES {
            report.failed("a message", "Kairo holds 50 messages");
            continue;
        }
        next.messages.push(ProgramSavedMessage {
            id: message.id.clone(),
            text: message.text.clone(),
            extra: Default::default(),
        });
    }
    if next == settings.presentation {
        return Ok(());
    }
    let (timers, messages) = (
        next.timers.len() - settings.presentation.timers.len(),
        next.messages.len() - settings.presentation.messages.len(),
    );
    wiring
        .set(
            "presentation",
            serde_json::to_value(next).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    wiring.broadcast_changed();
    report.added(timers, "timer");
    report.added(messages, "message");
    Ok(())
}

fn kairo_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

/// What to tell the user.
struct Report {
    from: &'static str,
    done: Vec<String>,
    failed: Vec<String>,
    notes: Vec<String>,
}

impl Report {
    fn new(from: &'static str) -> Self {
        Self {
            from,
            done: Vec::new(),
            failed: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn added(&mut self, count: usize, unit: &str) {
        match count {
            0 => {}
            1 => self.done.push(format!("1 {unit}")),
            n => self.done.push(format!("{n} {unit}s")),
        }
    }

    fn failed(&mut self, what: &str, why: &str) {
        tracing::warn!(%what, %why, "[ProPresenter] not imported");
        self.failed.push(what.to_owned());
    }

    fn line(self) -> String {
        let mut line = match self.done.split_last() {
            None => "Nothing was imported.".to_owned(),
            Some((last, [])) => format!("Imported {last} from {}.", self.from),
            Some((last, rest)) => {
                format!(
                    "Imported {} and {last} from {}.",
                    rest.join(", "),
                    self.from
                )
            }
        };
        match &self.failed[..] {
            [] => {}
            [one] => line += &format!(" Couldn’t import {one}."),
            [first, rest @ ..] => {
                line += &format!(" Couldn’t import {first} and {} more.", rest.len())
            }
        }
        for note in &self.notes {
            line += &format!(" {note}");
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::Report;

    #[test]
    fn the_result_names_what_came_in_and_what_did_not() {
        assert_eq!(Report::new("ProPresenter").line(), "Nothing was imported.");
        let mut report = Report::new("ProPresenter");
        report.added(4, "song");
        report.added(0, "playlist");
        report.added(1, "timer");
        assert_eq!(
            report.line(),
            "Imported 4 songs and 1 timer from ProPresenter."
        );
        let mut report = Report::new("EasyWorship");
        report.added(2, "theme");
        report.failed("Sunday", "x");
        report.failed("Evening", "x");
        assert_eq!(
            report.line(),
            "Imported 2 themes from EasyWorship. Couldn’t import Sunday and 1 more."
        );
    }
}
