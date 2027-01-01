//! The Lyrics page's backend over the application's services (prompt 080):
//! `window.api.lyrics`, `setlist`, `libraries`, `songUsage` and `transfer`
//! in Electron, and the renderer stores the page read.

use std::path::Path;
use std::sync::Arc;

use kairo_core::dialogs::{DialogKind, dialog_request};
use kairo_domain::kairo_bundle::TransferExportRequest;
use kairo_lyrics::online::OnlineLyrics;
use kairo_lyrics::online::http::ReqwestHttp;
use serde_json::Value;
use ui_lyrics::backend::{
    FeedSink, KairoExport, Listening, LyricsAnswer, LyricsBackend, LyricsCall, LyricsFeed,
    LyricsSnapshot, OnlineSource, Reply, ScreenTransition, SongFile,
};

use ui_operator::UiState;

use crate::services::ApplicationServices;

/// In `ui-state.json`: "skipped" once the shipped hymnal's dialog was closed
/// (the sidebar still offers it), "done" once it was added or turned down.
/// The song and list to reopen on the next start.
const LAST_VIEW_KEY: &str = "kairo.lyrics.last";
const HYMNAL_OFFER_KEY: &str = "kairo.lyrics.hymnalOffer";

pub struct ServicesLyrics {
    services: Arc<ApplicationServices>,
    ui_state: Arc<dyn UiState>,
    online: Arc<OnlineLyrics>,
}

impl ServicesLyrics {
    pub fn new(services: Arc<ApplicationServices>, ui_state: Arc<dyn UiState>) -> Self {
        let online = OnlineLyrics::new(
            Arc::new(ReqwestHttp::default()),
            Arc::new(services.licensing.clone()),
        );
        Self {
            services,
            ui_state,
            online,
        }
    }
}

/// `store.get('stt').deepseekApiKey`: keys the review snapshot cache (the
/// managed gateway ignores caller keys, DECISIONS 041).
fn review_credential(services: &ApplicationServices) -> String {
    let all: Value = services
        .settings_wiring
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_all();
    all.pointer("/stt/deepseekApiKey")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The main output's lyrics-theme background, for the cards.
fn card_background_of(all: &Value) -> ui_lyrics::backend::CardBackground {
    let Ok(settings) = serde_json::from_value::<kairo_domain::settings::AppSettings>(all.clone())
    else {
        return Default::default();
    };
    let b = crate::scripture::card_background(
        &settings.overlay.outputs,
        kairo_domain::overlay::OverlayContentKind::Lyrics,
    );
    ui_lyrics::backend::CardBackground {
        color: b.color,
        image: b.image,
        opacity: b.opacity,
    }
}

/// `presentation`, normalised.
fn presentation_of(all: &Value) -> kairo_domain::program::PresentationSettings {
    kairo_domain::program::normalize_presentation_settings(
        all.get("presentation").unwrap_or(&Value::Null),
    )
}

/// The screens that show the slides, on or off, and the transitions they have of their own.
fn screens_of(all: &Value) -> Vec<ScreenTransition> {
    use kairo_domain::overlay_outputs::{follows_program, is_rendered_kind};
    let Ok(settings) = serde_json::from_value::<kairo_domain::settings::AppSettings>(all.clone())
    else {
        return Vec::new();
    };
    let own = &settings.presentation.screen_transitions;
    settings
        .overlay
        .outputs
        .iter()
        .filter(|o| is_rendered_kind(o.kind) && follows_program(o.kind, o.source))
        .map(|o| ScreenTransition {
            id: o.id.clone(),
            name: o.name.clone(),
            on: o.enabled,
            kind: own.get(&o.id).copied(),
        })
        .collect()
}

/// Saves a change to `presentation` and announces it: a presentation write
/// announces nothing itself, and the pickers and the booth follow the news.
fn save_presentation(
    wiring: &mut kairo_core::settings::SettingsWiring,
    change: impl FnOnce(&mut kairo_domain::program::PresentationSettings),
) -> Result<(), String> {
    let all = wiring.get_all();
    let mut presentation = presentation_of(&all);
    change(&mut presentation);
    // Screens removed since leave nothing behind.
    if let Some(outputs) = all.pointer("/overlay/outputs").and_then(Value::as_array) {
        presentation
            .screen_transitions
            .retain(|id, _| outputs.iter().any(|o| o["id"] == id.as_str()));
    }
    let value = serde_json::to_value(presentation).map_err(|e| e.to_string())?;
    wiring
        .set("presentation", value)
        .map_err(|e| e.to_string())?;
    wiring.broadcast_changed();
    Ok(())
}

/// [`save_presentation`], off the UI thread.
async fn change_presentation(
    services: &Arc<ApplicationServices>,
    change: impl FnOnce(&mut kairo_domain::program::PresentationSettings) + Send + 'static,
) -> Result<LyricsAnswer, String> {
    let owner = services.clone();
    services
        .core
        .blocking(move || {
            let mut wiring = owner
                .settings_wiring
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            save_presentation(&mut wiring, change)
        })
        .await
        .map_err(|e| e.to_string())??;
    Ok(LyricsAnswer::Done)
}

/// `lyrics.glossColor`, normalised.
fn gloss_of(all: &Value) -> String {
    kairo_domain::lyrics::style::normalize_gloss_color(
        all.pointer("/lyrics/glossColor").and_then(Value::as_str),
    )
}

fn read_one_song_file(path: &Path) -> SongFile {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    let content = std::fs::read(path).map_err(|e| e.to_string());
    SongFile {
        key: format!("{name}:{size}:{modified}"),
        name,
        content,
    }
}

/// Reads song files for the import queue, one key per name, size and time.
fn read_song_files(paths: &[std::path::PathBuf]) -> Vec<SongFile> {
    if paths.len() < 32 {
        return paths.iter().map(|p| read_one_song_file(p)).collect();
    }
    let threads = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(8);
    let chunk_size = paths.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|p| read_one_song_file(p))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut out = Vec::with_capacity(paths.len());
        for h in handles {
            if let Ok(part) = h.join() {
                out.extend(part);
            }
        }
        out
    })
}

/// `stt.llmProvider` picks the translation model (managed either way).
fn llm_of(all: &Value) -> kairo_lyrics::online::translate::LlmProvider {
    use kairo_lyrics::online::translate::LlmProvider;
    match all.pointer("/stt/llmProvider").and_then(Value::as_str) {
        Some("deepseek") => LlmProvider::Deepseek,
        _ => LlmProvider::Anthropic,
    }
}

fn source(s: OnlineSource) -> kairo_lyrics::online::OnlineSource {
    kairo_lyrics::online::OnlineSource {
        provider: s.provider,
        url: s.url,
        title: s.title,
        artist: s.artist,
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

impl LyricsBackend for ServicesLyrics {
    fn clear_slide(&self, reply: ui_lyrics::backend::Reply) {
        let services = self.services.clone();
        self.services.runtime().spawn(async move {
            services.orchestrator.clear_text().await;
            reply(Ok(LyricsAnswer::Done));
        });
    }

    fn snapshot(&self) -> LyricsSnapshot {
        let services = &self.services;
        let all = services
            .settings_wiring
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_all();
        let hymnal = self.ui_state.get(HYMNAL_OFFER_KEY);
        LyricsSnapshot {
            card_background: card_background_of(&all),
            transition: presentation_of(&all).lyrics_transition().clone(),
            screens: screens_of(&all),
            offer_hymnal: hymnal.as_ref().is_none_or(|v| v != "done"),
            greet_hymnal: hymnal.is_none(),
            // The library is read off the UI thread and arrives as a feed.
            songs: Vec::new(),
            libraries: services.libraries.snapshot().songs,
            setlists: services.setlist.snapshot(),
            gloss_color: gloss_of(
                &services
                    .settings_wiring
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_all(),
            ),
        }
    }

    fn listen(&self, sink: FeedSink) -> Listening {
        let services = self.services.clone();
        let songs = sink.clone();
        let task = services.runtime().spawn({
            let services = services.clone();
            async move {
                match services.lyrics.get_library().await {
                    Ok(library) => songs(LyricsFeed::Songs(library)),
                    Err(error) => tracing::error!(%error, "[Lyrics] library read failed"),
                }
            }
        });
        let gloss = {
            let mut values = services.core.watch::<crate::services::SettingsChanged>();
            let sink = sink.clone();
            services.runtime().spawn(async move {
                while let Some(value) = values.next().await {
                    let crate::services::SettingsChanged(value) = &*value;
                    sink(LyricsFeed::GlossColor(gloss_of(value)));
                    sink(LyricsFeed::CardBackground(card_background_of(value)));
                    sink(LyricsFeed::Transition(
                        presentation_of(value).lyrics_transition().clone(),
                    ));
                    sink(LyricsFeed::Screens(screens_of(value)));
                }
            })
        };
        let import = {
            let mut requests = services.core.stream::<crate::services::ImportRequested>();
            let sink = sink.clone();
            services.runtime().spawn(async move {
                while let Some(request) = requests.event().await {
                    if request.0 == kairo_domain::import_menu::ImportKind::Lyrics {
                        sink(LyricsFeed::OpenImport);
                    }
                }
            })
        };
        let on_screen = {
            let mut program = services.core.watch::<kairo_domain::program::ProgramState>();
            let sink = sink.clone();
            let services = services.clone();
            services.clone().runtime().spawn(async move {
                let mut was = None;
                while let Some(state) = program.next().await {
                    let now = crate::navigation::shows_lyric(&services.program, &state);
                    if was != Some(now) {
                        sink(LyricsFeed::OnScreen(now));
                    }
                    was = Some(now);
                }
            })
        };
        // A `.kairo` import changed the library (`commitKairoImport`).
        let committed = {
            let mut done = services.core.stream::<crate::transfer::TransferCommitted>();
            let sink = sink.clone();
            let services = services.clone();
            services.clone().runtime().spawn(async move {
                while done.event().await.is_some() {
                    match services.lyrics.get_library().await {
                        Ok(library) => sink(LyricsFeed::Songs(library)),
                        Err(error) => tracing::error!(%error, "[Lyrics] library read failed"),
                    }
                }
            })
        };
        let libraries = sink.clone();
        services
            .libraries
            .on_changed(move |state| libraries(LyricsFeed::Libraries(state.songs.clone())));
        let setlists = sink;
        services
            .setlist
            .on_changed(move |state| setlists(LyricsFeed::Setlists(state.clone())));
        struct Feed(Vec<tokio::task::JoinHandle<()>>);
        impl Drop for Feed {
            fn drop(&mut self) {
                for task in &self.0 {
                    task.abort();
                }
            }
        }
        Box::new(Feed(vec![task, gloss, import, on_screen, committed]))
    }

    fn misspelled(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        crate::spell::misspelled(text)
    }

    fn call(&self, call: LyricsCall, reply: Reply) {
        let services = self.services.clone();
        let online = self.online.clone();
        let ui_state = self.ui_state.clone();
        self.services.spawn(async move {
            let hymnal = match call {
                LyricsCall::SkipHymnal => Some("skipped"),
                LyricsCall::AddHymnal | LyricsCall::DismissHymnal => Some("done"),
                _ => None,
            };
            let answer = run(&services, &online, call).await;
            if let (Some(state), Ok(_)) = (hymnal, &answer) {
                ui_state.set(HYMNAL_OFFER_KEY, state.into());
            }
            reply(answer);
        });
    }
}

async fn run(
    services: &Arc<ApplicationServices>,
    online: &Arc<OnlineLyrics>,
    call: LyricsCall,
) -> Result<LyricsAnswer, String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let lyrics = &services.lyrics;
    match call {
        LyricsCall::Search(query) => lyrics
            .search(&query)
            .await
            .map(LyricsAnswer::Songs)
            .map_err(|e| text(&e)),
        LyricsCall::SearchOnline(query) => {
            services
                .telemetry
                .track(kairo_domain::usage::UsageFeature::SongOnlineSearch, 1.0)
                .await;
            lyrics
                .search_online(online, &query, &review_credential(services))
                .await
                .map(LyricsAnswer::Online)
                .map_err(|e| text(&e))
        }
        LyricsCall::PreviewOnline(s) => lyrics
            .preview_online(online, &source(s), &review_credential(services))
            .await
            .map(LyricsAnswer::Preview)
            .map_err(|e| text(&e)),
        LyricsCall::ImportOnline(s) => {
            services
                .telemetry
                .track(kairo_domain::usage::UsageFeature::SongImport, 1.0)
                .await;
            lyrics
                .import_online(online, &source(s), &review_credential(services))
                .await
                .map(LyricsAnswer::Song)
                .map_err(|e| text(&e))
        }
        LyricsCall::ToggleFavorite(id) => lyrics
            .toggle_favorite(&id)
            .await
            .map(LyricsAnswer::Favorite)
            .map_err(|e| text(&e)),
        LyricsCall::Delete(id) => {
            kairo_transfer::delete_song(lyrics, &services.setlist, &services.libraries, &id)
                .await
                .map_err(|e| text(&e))?;
            Ok(LyricsAnswer::Done)
        }
        LyricsCall::Setlist(command) => services
            .setlist
            .apply(command)
            .map(LyricsAnswer::Setlists)
            .map_err(|e| text(&e)),
        LyricsCall::AddToSetlist { list_id, song_ids } => services
            .setlist
            .add_songs(
                list_id.as_deref(),
                kairo_domain::collections::DEFAULT_SETLIST_NAME,
                &song_ids,
            )
            .map(LyricsAnswer::Setlists)
            .map_err(|e| text(&e)),
        LyricsCall::Libraries(command) => services
            .libraries
            .apply(command)
            .map(|state| LyricsAnswer::Libraries(state.songs))
            .map_err(|e| text(&e)),
        LyricsCall::AddHymnal => {
            let (libraries, library_id) = kairo_transfer::add_hymnal(lyrics, &services.libraries)
                .await
                .map_err(|e| text(&e))?;
            Ok(LyricsAnswer::Hymnal {
                songs: lyrics.get_library().await.map_err(|e| text(&e))?,
                libraries,
                library_id,
            })
        }
        LyricsCall::SkipHymnal | LyricsCall::DismissHymnal => Ok(LyricsAnswer::Done),
        LyricsCall::UsageList { from, to } => Ok(LyricsAnswer::Usage(
            services.song_usage.list(Some(from), Some(to)),
        )),
        LyricsCall::UsageExport { from, to } => {
            let name = kairo_transfer::song_usage_file_name(now_ms());
            let picked = services
                .ui
                .dialog(dialog_request(
                    DialogKind::ExportSongUsage,
                    Some(name.into()),
                ))
                .await?;
            let saved = services
                .song_usage
                .export_csv(
                    Some(from),
                    Some(to),
                    &chrono::Local,
                    picked.into_iter().next(),
                )
                .await
                .map_err(|e| text(&e))?;
            Ok(LyricsAnswer::Saved(
                saved.map(|p| p.to_string_lossy().into_owned()),
            ))
        }
        LyricsCall::ExportKairo(export) => {
            let request = match export {
                KairoExport::Pick(ids) => {
                    services
                        .core
                        .publisher()
                        .emit(crate::transfer::PickSongs(ids));
                    return Ok(LyricsAnswer::Done);
                }
                KairoExport::Songs(song_ids) => TransferExportRequest::Songs {
                    song_ids,
                    name: None,
                },
                KairoExport::Setlist(list_id) => TransferExportRequest::Setlist { list_id },
                KairoExport::Library => TransferExportRequest::Library,
            };
            crate::transfer::export(services, request).await;
            Ok(LyricsAnswer::Done)
        }
        LyricsCall::ImportKairo => {
            crate::transfer::pick(services).await;
            Ok(LyricsAnswer::Done)
        }
        LyricsCall::PushSlide {
            song_id,
            index,
            next,
        } => {
            services
                .actions()
                .push_lyrics(&song_id, index as f64, next)
                .await?;
            Ok(LyricsAnswer::Done)
        }
        LyricsCall::SetTransition(transition) => {
            change_presentation(services, |p| p.lyrics_transition = Some(transition)).await
        }
        LyricsCall::UseOneTransition(kind) => {
            change_presentation(services, move |p| {
                p.lyrics_transition = Some(kairo_domain::program::ProgramTransition {
                    kind,
                    ..p.lyrics_transition().clone()
                });
                p.screen_transitions.clear();
            })
            .await
        }
        LyricsCall::SetScreenTransitions(own) => {
            change_presentation(services, |p| p.screen_transitions.extend(own)).await
        }
        LyricsCall::Update(song) => {
            let id = song.id.clone();
            lyrics
                .update_song(&id, song)
                .await
                .map_err(|e| text(&e))?
                .map(LyricsAnswer::Song)
                .ok_or_else(String::new)
        }
        LyricsCall::Import(source) => {
            services
                .telemetry
                .track(kairo_domain::usage::UsageFeature::SongImport, 1.0)
                .await;
            match source {
                kairo_domain::lyrics::LyricsImportSource::Online {
                    provider,
                    url,
                    title,
                    artist,
                } => {
                    lyrics
                        .import_online(
                            online,
                            &kairo_lyrics::online::OnlineSource {
                                provider,
                                url,
                                title,
                                artist,
                            },
                            &review_credential(services),
                        )
                        .await
                }
                other => lyrics.import_song(other).await,
            }
            .map(LyricsAnswer::Song)
            .map_err(|e| text(&e))
        }
        LyricsCall::ImportBatch(sources) => lyrics
            .import_songs_batch(sources)
            .await
            .map(LyricsAnswer::ImportBatch)
            .map_err(|e| text(&e)),
        LyricsCall::PreviewFile(source) => lyrics
            .preview_import(source)
            .await
            .map(LyricsAnswer::ImportPreview)
            .map_err(|e| text(&e)),
        LyricsCall::PreviewFiles(sources) => lyrics
            .preview_imports(sources)
            .await
            .map(LyricsAnswer::ImportPreviews)
            .map_err(|e| text(&e)),
        LyricsCall::GetSong(id) => lyrics
            .get_song(&id)
            .await
            .map_err(|e| text(&e))?
            .map(LyricsAnswer::Song)
            .ok_or_else(|| format!("Song not found: {id}")),
        LyricsCall::Translate {
            sections,
            source_language,
            title,
            artist,
        } => {
            let all = services
                .settings_wiring
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_all();
            let options = kairo_lyrics::online::translate::TranslateOptions {
                target: Some("en".into()),
                source_language: Some(source_language),
                title: Some(title),
                artist: Some(artist),
                llm: Some(llm_of(&all)),
            };
            online
                .translate_sections(&sections, &options)
                .await
                .map(LyricsAnswer::Sections)
        }
        LyricsCall::PickSongFiles => {
            let request = kairo_core::dialogs::DialogRequest {
                title: Some("Import song files"),
                button_label: Some("Import"),
                directory: false,
                create_directory: false,
                multiple: true,
                save: false,
                filters: vec![kairo_core::dialogs::FileFilter {
                    name: "Song files",
                    extensions: &["usr", "txt", "rtf", "pro"],
                }],
                default_path: None,
            };
            let paths = services.ui.dialog(request).await?;
            Ok(LyricsAnswer::Files(
                tokio::task::spawn_blocking(move || read_song_files(&paths))
                    .await
                    .map_err(|e| e.to_string())?,
            ))
        }
        LyricsCall::ReadSongFiles(paths) => Ok(LyricsAnswer::Files(
            tokio::task::spawn_blocking(move || read_song_files(&paths))
                .await
                .map_err(|e| e.to_string())?,
        )),
        LyricsCall::OpenUrl(url) => {
            // Only web pages: a hit's URL comes from a remote catalogue.
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err("That link cannot be opened.".into());
            }
            crate::handlers::open_path(Path::new(&url), false)?;
            Ok(LyricsAnswer::Done)
        }
    }
}

/// Introduces the shipped hymnal the first time Lyrics is in plain view:
/// never over sign-in, setup, the tips or another window, nor while live.
pub fn greet_with_hymnal(
    page: &gpui_kit::Entity<ui_lyrics::LyricsWorkspace>,
    shell: &gpui_kit::Entity<ui_shell::Shell>,
    flow: &gpui_kit::Entity<ui_account::AccountFlow>,
    cx: &mut gpui_kit::App,
) {
    let model = page.read(cx).model().clone();
    let (seen_shell, seen_flow) = (shell.downgrade(), flow.downgrade());
    let check = move |cx: &mut gpui_kit::App| {
        let (Some(shell), Some(flow)) = (seen_shell.upgrade(), seen_flow.upgrade()) else {
            return;
        };
        let (s, f) = (shell.read(cx), flow.read(cx));
        let in_view = s.route() == ui_shell::Route::Lyrics
            && s.launch().ready()
            && !s.covered()
            && s.whats_new().is_none()
            && !s.quit_open()
            && !s.state().is_live()
            && !f.blocking()
            && !f.coaching();
        model.update(cx, |m, cx| {
            m.cover_hymnal(!in_view, cx);
            if in_view {
                m.greet_with_hymnal(cx);
            }
        });
    };
    let on_flow = check.clone();
    cx.observe(shell, move |_, cx| check(cx)).detach();
    cx.observe(flow, move |_, cx| on_flow(cx)).detach();
}

/// Creates the page, shares the operator's live rail, registers the ⌘F
/// finder and answers what the page asks of the application.
pub fn install(
    backend: Arc<dyn LyricsBackend>,
    ui_state: Arc<dyn UiState>,
    operator: &gpui_kit::Entity<ui_operator::OperatorWorkspace>,
    shell: &gpui_kit::Entity<ui_shell::Shell>,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) -> gpui_kit::Entity<ui_lyrics::LyricsWorkspace> {
    use gpui_kit::AppContext;
    use gpui_kit::component::WindowExt;
    use ui_lyrics::LyricsEvent;
    let page = cx.new(|cx| ui_lyrics::LyricsWorkspace::new(backend, window, cx));
    let rail = operator.read(cx).rail().clone();
    page.update(cx, |p, cx| p.set_rail(Some(rail.into()), cx));
    let model = page.read(cx).model().clone();
    if let Some(last) = ui_state
        .get(LAST_VIEW_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
    {
        model.update(cx, |m, cx| m.restore_view(last, cx));
    }
    let mut saved = model.read(cx).last_view();
    cx.observe(&model, move |model, cx| {
        let last = model.read(cx).last_view();
        if last != saved {
            ui_state.set(LAST_VIEW_KEY, serde_json::json!(last));
            saved = last;
        }
    })
    .detach();
    let target = shell.downgrade();
    let handle = window.window_handle();
    cx.subscribe(&model, move |_, event: &LyricsEvent, cx| {
        let event = event.clone();
        let target = target.clone();
        let _ = handle.update(cx, move |_, window, cx| match event {
            LyricsEvent::Notify(text) => window.push_notification(
                gpui_kit::component::notification::Notification::success(text),
                cx,
            ),
            LyricsEvent::Opened(_) => {
                let _ = target.update(cx, |s, cx| {
                    s.close_overlay(cx);
                    s.navigate(ui_shell::Route::Lyrics, cx);
                });
            }
            // The page asks this itself (its discard dialog).
            LyricsEvent::ConfirmDiscard => {}
            LyricsEvent::OpenScreens => {
                let _ = target.update(cx, |s, cx| {
                    s.open_overlay(ui_shell::Overlay::Screens, cx);
                });
            }
        });
    })
    .detach();
    let finder_model = model.clone();
    let close = shell.downgrade();
    shell.update(cx, |shell, _| {
        shell.set_overlay_builder(
            ui_shell::Overlay::SongSearch,
            Box::new(move |_, window, cx| {
                let model = finder_model.clone();
                let finder = cx.new(|cx| ui_lyrics::QuickOpen::new(model, window, cx));
                let close = close.clone();
                cx.subscribe(&finder, move |finder, _: &ui_lyrics::QuickOpenEvent, cx| {
                    let _ = close.update(cx, |s, cx| s.overlay_did_close(finder.entity_id(), cx));
                })
                .detach();
                finder.into()
            }),
        )
    });
    page
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use kairo_core::settings::{SettingsServices, SettingsWiring};
    use kairo_domain::cloud::SecretsConfigured;
    use kairo_domain::program::{ProgramTransition, TransitionKind};
    use kairo_store::settings::{LaunchContext, SettingsStore};

    use super::*;

    /// Keeps what was announced.
    #[derive(Default)]
    struct Announced(Mutex<Vec<Value>>);
    impl SettingsServices for Announced {
        fn secrets_configured(&self) -> SecretsConfigured {
            serde_json::from_value(serde_json::json!({
                "deepgram": false, "anthropic": false, "deepseek": false,
                "bible": false, "brave": false, "googleTranslate": false
            }))
            .unwrap()
        }
        fn broadcast_settings_changed(&self, settings: Value) {
            self.0.lock().unwrap().push(settings);
        }
        fn reconcile_outputs(&self, _: Option<Value>) {}
        fn prune_props(&self) {}
        fn sync_church_profile(&self, _: Value) {}
        fn scripture_default_translation(&self, _: Value) {}
        fn scripture_auto_mode(&self, _: Value) {}
        fn scripture_confidence(&self, _: Value) {}
        fn orchestrator_translation(&self, _: Value) {}
        fn orchestrator_auto_mode(&self, _: Value) {}
        fn orchestrator_confidence(&self, _: Value) {}
    }

    #[test]
    fn saving_a_transition_announces_it_so_the_picker_follows() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::open(
            dir.path(),
            &mut LaunchContext {
                now_ms: 1.,
                new_id: &mut || "id".into(),
            },
        );
        let announced = Arc::new(Announced::default());
        let mut wiring = SettingsWiring::new(Arc::new(Mutex::new(store)), announced.clone());
        let scroll = ProgramTransition {
            kind: TransitionKind::Scroll,
            duration_ms: 800.,
            ..Default::default()
        };
        save_presentation(&mut wiring, |p| p.lyrics_transition = Some(scroll.clone())).unwrap();
        assert_eq!(
            presentation_of(&wiring.get_all()).lyrics_transition(),
            &scroll
        );
        assert_eq!(
            presentation_of(&wiring.get_all()).transition,
            ProgramTransition::default(),
            "scripture keeps its own"
        );
        let heard = announced.0.lock().unwrap();
        assert_eq!(heard.len(), 1);
        assert_eq!(presentation_of(&heard[0]).lyrics_transition(), &scroll);
    }

    #[test]
    fn a_screen_keeps_its_own_transition_until_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::open(
            dir.path(),
            &mut LaunchContext {
                now_ms: 1.,
                new_id: &mut || "id".into(),
            },
        );
        let mut wiring =
            SettingsWiring::new(Arc::new(Mutex::new(store)), Arc::new(Announced::default()));
        let outputs = |ids: &[&str]| {
            let outputs: Vec<_> = ids
                .iter()
                .map(|id| serde_json::json!({"id": id, "name": id, "kind": "ndi", "enabled": true}))
                .collect();
            serde_json::json!({ "outputs": outputs })
        };
        wiring.set("overlay", outputs(&["main", "side"])).unwrap();
        save_presentation(&mut wiring, |p| {
            p.screen_transitions
                .insert("side".into(), TransitionKind::Scroll);
        })
        .unwrap();
        let kind = |wiring: &SettingsWiring, id: &str| {
            let screens = screens_of(&wiring.get_all());
            screens.into_iter().find(|s| s.id == id).map(|s| s.kind)
        };
        assert_eq!(kind(&wiring, "main"), Some(None));
        assert_eq!(kind(&wiring, "side"), Some(Some(TransitionKind::Scroll)));

        wiring.set("overlay", outputs(&["main"])).unwrap();
        save_presentation(&mut wiring, |_| {}).unwrap();
        let saved = presentation_of(&wiring.get_all());
        assert!(saved.screen_transitions.is_empty());
    }
}
