//! The ⌘F song finder (`SongQuickOpen.tsx`): the library ranked by title,
//! artist and lyric as you type, a web fallback on request, a preview that
//! flies out beside the list once a row is chosen, and ⌘↵ to queue a song on
//! the active setlist. It opens from any page as the shell's
//! `Overlay::SongSearch`.

use kairo_ui_kit::ControlSize;
use kairo_ui_kit::components::modal::OverlaySurface;
use kairo_ui_kit::components::section_heading;
use kairo_ui_kit::components::status::key_cap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    Disableable, Icon, Sizable, VirtualListScrollHandle, h_flex, v_flex, v_virtual_list,
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
    size,
};
use kairo_domain::lyrics::online_error::format_online_lyrics_error;
use kairo_domain::lyrics::{
    LyricsOnlinePreview, LyricsOnlineResult, LyricsSong, LyricsSongSection,
};
use kairo_ui_kit::motion;
use kairo_ui_kit::tokens::{TextStep, radius, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt};

use crate::backend::{LyricsAnswer, LyricsBackend, LyricsCall, OnlineSource};
use crate::model::{Lyrics, ask};
use crate::rows::{self, MIN_ONLINE_QUERY, QuickHit, QuickIndex};
use crate::view::{pressable, review_notice_element};

/// Element ids, for tests.
pub mod ids {
    pub const DIALOG: &str = "lyrics-quick-open";
    pub const QUERY: &str = "lyrics-quick-open-query";
    pub const CLEAR: &str = "lyrics-quick-open-clear";
    pub const COUNT: &str = "lyrics-quick-open-count";
    pub const LIST: &str = "lyrics-quick-open-list";
    pub const EMPTY: &str = "lyrics-quick-open-empty";
    pub const SEARCH_WEB: &str = "lyrics-quick-open-search-web";
    pub const PREVIEW: &str = "lyrics-quick-open-preview";
    pub const ADD: &str = "lyrics-quick-open-add";
    pub const OPEN: &str = "lyrics-quick-open-open";
    pub const EDIT: &str = "lyrics-quick-open-edit";
    pub const BACKDROP: &str = "lyrics-quick-open-backdrop";

    pub fn row(index: usize) -> String {
        format!("lyrics-quick-open-row-{index}")
    }
}

const ROW_HEIGHT: f32 = 36.;
const ROW_TALL: f32 = 54.;
const WEB_HEADER: f32 = 28.;
const HEADER_HEIGHT: f32 = 46.;
const BODY_HEIGHT: f32 = 432.;

/// Scope filter for the general search dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    #[default]
    All,
    Lyrics,
    Slides,
    Playlists,
    Libraries,
}

impl SearchScope {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Lyrics,
        Self::Slides,
        Self::Playlists,
        Self::Libraries,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Lyrics => "Lyrics",
            Self::Slides => "Slides",
            Self::Playlists => "Playlists",
            Self::Libraries => "Libraries",
        }
    }

    fn badge(self) -> &'static str {
        match self {
            Self::All | Self::Lyrics => "Lyrics",
            Self::Slides => "Slide",
            Self::Playlists => "Playlist",
            Self::Libraries => "Library",
        }
    }

    fn icon(self) -> KairoIcon {
        match self {
            Self::All => KairoIcon::PhBookOpen,
            Self::Lyrics => KairoIcon::PhMusicNotes,
            Self::Slides => KairoIcon::PhPresentation,
            Self::Playlists => KairoIcon::PhScroll,
            Self::Libraries => KairoIcon::PhFileText,
        }
    }
}

/// One non-lyric item (slide deck, playlist, or library) searchable in [`QuickOpen`].
#[derive(Clone)]
pub struct SearchEntry {
    pub id: String,
    pub scope: SearchScope,
    pub title: String,
    pub subtitle: String,
    pub on_open: Rc<dyn Fn(&mut gpui_kit::App)>,
}

impl std::fmt::Debug for SearchEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchEntry")
            .field("id", &self.id)
            .field("scope", &self.scope)
            .field("title", &self.title)
            .field("subtitle", &self.subtitle)
            .finish()
    }
}

impl PartialEq for SearchEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.scope == other.scope
            && self.title == other.title
            && self.subtitle == other.subtitle
    }
}

/// A row of the result list: a song in the library, a general item, or a web hit.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Local(QuickHit),
    Entry(SearchEntry),
    Online(LyricsOnlineResult),
}

/// What the finder asks of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenEvent {
    Close,
}

pub struct QuickOpen {
    lyrics: Entity<Lyrics>,
    backend: Arc<dyn LyricsBackend>,
    input: Entity<InputState>,
    query: String,
    index: QuickIndex,
    revision: Option<u64>,
    hits: Vec<QuickHit>,
    entries: Vec<SearchEntry>,
    matched_entries: Vec<usize>,
    scope: SearchScope,
    active: usize,
    online: Vec<LyricsOnlineResult>,
    online_searching: bool,
    online_error: Option<String>,
    search_seq: u64,
    preview_open: bool,
    preview: Option<LyricsOnlinePreview>,
    preview_loading: bool,
    preview_seq: u64,
    importing: Option<String>,
    added: Option<String>,
    closing: bool,
    scroll: VirtualListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<QuickOpenEvent> for QuickOpen {}

impl Focusable for QuickOpen {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl QuickOpen {
    pub fn new(lyrics: Entity<Lyrics>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let backend = lyrics.read(cx).backend().clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search lyrics, slides, playlists, libraries…")
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let mut subs = Vec::new();
        subs.push(cx.observe(&lyrics, |this, _, cx| {
            this.reindex(cx);
            cx.notify();
        }));
        subs.push(
            cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let value = this.input.read(cx).value().to_string();
                    this.set_query(value, cx);
                }
                // The active row shows whether the arrows move it.
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            }),
        );
        let weak = cx.entity().downgrade();
        let input_focus = input.read(cx).focus_handle(cx);
        subs.push(cx.intercept_keystrokes(move |event, window, cx| {
            if !input_focus.is_focused(window) {
                return;
            }
            let k = &event.keystroke;
            let command = k.modifiers.platform || k.modifiers.control;
            let key = k.key.clone();
            let handled = weak
                .update(cx, |this, cx| this.key(&key, command, cx))
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        }));
        let mut this = Self {
            lyrics,
            backend,
            input,
            query: String::new(),
            index: QuickIndex::default(),
            revision: None,
            hits: Vec::new(),
            entries: Vec::new(),
            matched_entries: Vec::new(),
            scope: SearchScope::All,
            active: 0,
            online: Vec::new(),
            online_searching: false,
            online_error: None,
            search_seq: 0,
            preview_open: false,
            preview: None,
            preview_loading: false,
            preview_seq: 0,
            importing: None,
            added: None,
            closing: false,
            scroll: VirtualListScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: subs,
        };
        this.reindex(cx);
        this
    }

    /// Supplies non-lyric items (slides, playlists, libraries) for general search.
    pub fn with_entries(mut self, entries: Vec<SearchEntry>, cx: &mut Context<Self>) -> Self {
        self.entries = entries;
        self.rank(cx);
        self
    }

    pub fn set_scope(&mut self, scope: SearchScope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.preview_open = false;
        self.active = 0;
        self.rank(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn reindex(&mut self, cx: &mut Context<Self>) {
        let lyrics = self.lyrics.read(cx);
        if self.revision == Some(lyrics.revision()) {
            return;
        }
        self.revision = Some(lyrics.revision());
        self.index = QuickIndex::new(lyrics.songs());
        self.rank(cx);
    }

    fn rank(&mut self, cx: &mut Context<Self>) {
        let lyrics = self.lyrics.read(cx);
        self.hits = if matches!(self.scope, SearchScope::All | SearchScope::Lyrics) {
            rows::quick_open(lyrics.songs(), &self.index, &self.query)
        } else {
            Vec::new()
        };
        let q = rows::searchable(&self.query);
        self.matched_entries = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| self.scope == SearchScope::All || e.scope == self.scope)
            .filter(|(_, e)| {
                q.is_empty()
                    || rows::searchable(&e.title).contains(&q)
                    || rows::searchable(&e.subtitle).contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        self.active = self.active.min(self.row_count().saturating_sub(1));
    }

    // ─── Reading ────────────────────────────────────────────────────────────

    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn hits(&self) -> &[QuickHit] {
        &self.hits
    }
    pub fn online(&self) -> &[LyricsOnlineResult] {
        &self.online
    }
    pub fn online_error(&self) -> Option<&str> {
        self.online_error.as_deref()
    }
    pub fn online_searching(&self) -> bool {
        self.online_searching
    }
    pub fn active(&self) -> usize {
        self.active
    }
    pub fn preview_open(&self) -> bool {
        self.preview_open
    }
    pub fn preview(&self) -> Option<&LyricsOnlinePreview> {
        self.preview.as_ref()
    }
    pub fn importing(&self) -> Option<&str> {
        self.importing.as_deref()
    }
    pub fn added(&self) -> Option<&str> {
        self.added.as_deref()
    }
    pub fn row_count(&self) -> usize {
        self.hits.len() + self.matched_entries.len() + self.online.len()
    }
    pub fn row(&self, index: usize) -> Option<Row> {
        if let Some(hit) = self.hits.get(index) {
            return Some(Row::Local(hit.clone()));
        }
        let after_songs = index - self.hits.len();
        if let Some(&entry_idx) = self.matched_entries.get(after_songs) {
            return self.entries.get(entry_idx).cloned().map(Row::Entry);
        }
        self.online
            .get(after_songs - self.matched_entries.len())
            .cloned()
            .map(Row::Online)
    }
    fn can_search_web(&self) -> bool {
        matches!(self.scope, SearchScope::All | SearchScope::Lyrics)
            && self.query.trim().chars().count() >= MIN_ONLINE_QUERY
    }
    fn local_song(&self, hit: &QuickHit, cx: &gpui_kit::App) -> Option<LyricsSong> {
        self.lyrics.read(cx).songs().get(hit.song).cloned()
    }

    // ─── Acting ─────────────────────────────────────────────────────────────

    /// A new query is a new question: web hits, the preview and the active
    /// row reset.
    pub fn set_query(&mut self, value: String, cx: &mut Context<Self>) {
        if value == self.query {
            return;
        }
        self.query = value;
        self.search_seq += 1;
        self.online.clear();
        self.online_error = None;
        self.online_searching = false;
        self.preview_open = false;
        self.preview = None;
        self.preview_loading = false;
        self.active = 0;
        self.rank(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.set_query(String::new(), cx);
    }

    /// On the operator's word only: never per keystroke.
    pub fn search_web(&mut self, cx: &mut Context<Self>) {
        if !self.can_search_web() || self.online_searching {
            return;
        }
        self.search_seq += 1;
        let seq = self.search_seq;
        self.online_searching = true;
        self.online_error = None;
        let call = ask(
            &self.backend,
            LyricsCall::SearchOnline(self.query.trim().to_owned()),
        );
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            let _ = this.update(cx, |this, cx| {
                if this.search_seq != seq {
                    return;
                }
                this.online_searching = false;
                match answer {
                    Ok(LyricsAnswer::Online(hits)) => {
                        if hits.is_empty() {
                            this.online_error = Some(rows::NO_LYRICS_FOUND.into());
                        }
                        this.online = hits;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        this.online.clear();
                        this.online_error = Some(format_online_lyrics_error(&e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn set_active(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.row_count() || index == self.active {
            return;
        }
        self.active = index;
        self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        if self.preview_open {
            self.load_preview(cx);
        }
        cx.notify();
    }

    /// A click: the row becomes active and the preview opens.
    pub fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.row_count() {
            return;
        }
        self.active = index;
        self.preview_open = true;
        self.load_preview(cx);
        cx.notify();
    }

    /// Fetches the active web hit's lyrics, only while previewed.
    fn load_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_seq += 1;
        self.preview = None;
        self.preview_loading = false;
        let Some(Row::Online(result)) = self.row(self.active) else {
            return;
        };
        if rows::lyrics_unavailable(&result) {
            self.online_error = Some(rows::UNAVAILABLE_QUICK.into());
            return;
        }
        self.preview_loading = true;
        let seq = self.preview_seq;
        let call = ask(
            &self.backend,
            LyricsCall::PreviewOnline(OnlineSource::of(&result)),
        );
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            let _ = this.update(cx, |this, cx| {
                if this.preview_seq != seq {
                    return;
                }
                this.preview_loading = false;
                match answer {
                    Ok(LyricsAnswer::Preview(p)) => this.preview = Some(p),
                    Ok(_) => {}
                    Err(e) => {
                        this.preview = None;
                        this.online_error = Some(format_online_lyrics_error(&e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Enter: open the song, or import a web hit then open it.
    pub fn open_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.open_row_as(index, false, cx);
    }

    /// Opens the row straight into the song editor (a web hit is imported
    /// first).
    pub fn edit_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.open_row_as(index, true, cx);
    }

    fn open_row_as(&mut self, index: usize, edit: bool, cx: &mut Context<Self>) {
        match self.row(index) {
            Some(Row::Local(hit)) => {
                if let Some(song) = self.local_song(&hit, cx) {
                    self.open(song, edit, cx);
                }
            }
            Some(Row::Entry(entry)) => {
                (entry.on_open)(cx);
                self.close(cx);
            }
            Some(Row::Online(result)) => self.import(result, edit, cx),
            None => {}
        }
    }

    fn open(&mut self, song: LyricsSong, edit: bool, cx: &mut Context<Self>) {
        self.lyrics.update(cx, |m, cx| {
            m.open_song(song, cx);
            if edit {
                m.edit(cx);
            }
        });
        self.close(cx);
    }

    fn import(&mut self, result: LyricsOnlineResult, edit: bool, cx: &mut Context<Self>) {
        if rows::lyrics_unavailable(&result) {
            self.backend
                .call(LyricsCall::OpenUrl(result.url), Box::new(|_| {}));
            return;
        }
        if self.importing.is_some() {
            return;
        }
        self.importing = Some(result.id.clone());
        self.online_error = None;
        let call = ask(
            &self.backend,
            LyricsCall::ImportOnline(OnlineSource::of(&result)),
        );
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            let _ = this.update(cx, |this, cx| {
                this.importing = None;
                match answer {
                    Ok(LyricsAnswer::Song(song)) => this.open(song, edit, cx),
                    Ok(_) => {}
                    Err(e) => this.online_error = Some(format_online_lyrics_error(&e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// ⌘↵: queue a library song on the active setlist (creating one first).
    pub fn add_active(&mut self, cx: &mut Context<Self>) {
        let Some(Row::Local(hit)) = self.row(self.active) else {
            return;
        };
        let Some(song) = self.local_song(&hit, cx) else {
            return;
        };
        let id = song.id.clone();
        let weak = cx.entity().downgrade();
        self.lyrics.update(cx, |m, cx| {
            m.add_to_active_setlist(id.clone(), cx, move |_, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.added = Some(id);
                    cx.notify();
                });
            })
        });
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        if cx.reduced_motion() {
            cx.emit(QuickOpenEvent::Close);
            return;
        }
        self.closing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(motion::MODAL_EXIT.duration_ms))
                .await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(QuickOpenEvent::Close);
            });
        })
        .detach();
    }

    /// ↑/↓, ↵, ⌘↵ and Esc while the field has focus.
    pub fn key(&mut self, key: &str, command: bool, cx: &mut Context<Self>) -> bool {
        match key {
            "escape" => self.close(cx),
            "down" => {
                let next = (self.active + 1).min(self.row_count().saturating_sub(1));
                self.set_active(next, cx);
            }
            "up" => self.set_active(self.active.saturating_sub(1), cx),
            "enter" => match self.row(self.active) {
                Some(Row::Local(_)) if command => self.add_active(cx),
                Some(_) => self.open_row(self.active, cx),
                // Nothing matched: ↵ (or ⌘↵) asks the web.
                None if self.can_search_web() && !self.online_searching => self.search_web(cx),
                None => return false,
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    // ─── Render ─────────────────────────────────────────────────────────────

    fn row_size(&self, index: usize) -> gpui_kit::Size<gpui_kit::Pixels> {
        let tall = match self.row(index) {
            Some(Row::Local(hit)) => hit.matched_lyric.is_some(),
            Some(Row::Entry(_)) => false,
            Some(Row::Online(r)) => r.snippet.as_deref().is_some_and(|s| !s.trim().is_empty()),
            None => false,
        };
        let first_web =
            index == self.hits.len() + self.matched_entries.len() && !self.online.is_empty();
        let h = if tall { ROW_TALL } else { ROW_HEIGHT } + if first_web { WEB_HEADER } else { 0. };
        size(px(440.), px(h))
    }

    fn render_row(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let Some(row) = self.row(index) else {
            return div().into_any_element();
        };
        let active = index == self.active;
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        // Everything on the solid accent takes its one readable colour.
        let on_solid = (active && focused).then(|| k.row_text(true));
        let lyrics = self.lyrics.read(cx);
        let (title, source_tag, snippet, importing) = match &row {
            Row::Local(hit) => {
                let song = &lyrics.songs()[hit.song];
                (
                    song.title.clone(),
                    "Lyrics".to_owned(),
                    hit.matched_lyric.as_ref().map(|l| l.trim().to_owned()),
                    false,
                )
            }
            Row::Entry(entry) => (
                entry.title.clone(),
                entry.scope.badge().to_owned(),
                None,
                false,
            ),
            Row::Online(r) => (
                r.title.clone(),
                if r.existing_song_id.is_some() {
                    "In library".to_owned()
                } else {
                    rows::provider_label(r.provider).to_owned()
                },
                r.snippet
                    .as_ref()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                self.importing.as_deref() == Some(r.id.as_str()),
            ),
        };
        let first_web =
            index == self.hits.len() + self.matched_entries.len() && matches!(row, Row::Online(_));
        let web_count = self.online.len();
        let row_h = if snippet.is_some() {
            ROW_TALL
        } else {
            ROW_HEIGHT
        };
        let click = cx.entity();
        v_flex()
            .w_full()
            .when(first_web, |d| {
                d.child(
                    h_flex()
                        .h(px(WEB_HEADER))
                        .items_end()
                        .justify_between()
                        .px_4()
                        .pb_1()
                        .child(section_heading("From the web", cx))
                        .child(
                            div()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T500))
                                .child(if web_count == 1 {
                                    "1 match".to_owned()
                                } else {
                                    format!("{web_count} matches")
                                }),
                        ),
                )
            })
            .child(
                h_flex()
                    .id(SharedString::from(ids::row(index)))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(title.clone()))
                    .aria_selected(active)
                    .w_full()
                    .h(px(row_h))
                    .items_center()
                    .gap_3()
                    .px_4()
                    .border_b_1()
                    .border_color(k.ink(0.085))
                    .map(|d| {
                        if active {
                            d.bg(if focused {
                                k.control_accent
                            } else {
                                k.row_selected()
                            })
                        } else {
                            d.hover(|s| s.bg(k.ink(0.05))).active(|s| s.bg(k.ink(0.1)))
                        }
                    })
                    .on_click(move |event, _, cx| {
                        click.update(cx, |this, cx| {
                            if event.click_count() >= 2 {
                                this.open_row(index, cx)
                            } else {
                                this.choose(index, cx)
                            }
                        })
                    })
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .justify_center()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(text::SM.size)
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(on_solid.unwrap_or(k.text_primary))
                                    .child(title),
                            )
                            .children(snippet.map(|s| {
                                div()
                                    .truncate()
                                    .text_size(text::LABEL.size)
                                    .text_color(on_solid.unwrap_or(k.text(TextStep::T400)))
                                    .child(format!("“{s}”"))
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(text::XS.size)
                            .text_color(on_solid.unwrap_or(k.text(TextStep::T500)))
                            .child(if importing {
                                "Importing…".to_owned()
                            } else {
                                source_tag
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.preview_open {
            return None;
        }
        let k = *cx.kairo();
        let row = self.row(self.active)?;
        let entity = cx.entity();
        let lyrics = self.lyrics.read(cx);
        let setlist_name = lyrics.active_setlist().map(|l| l.name.clone());
        let body: AnyElement = match &row {
            Row::Online(r) => {
                let meta = format!(
                    "{} · {}",
                    if r.artist.is_empty() {
                        "Unknown artist"
                    } else {
                        &r.artist
                    },
                    rows::provider_label(r.provider)
                );
                let content: AnyElement = if self.preview_loading {
                    muted_line(k, "Loading the lyrics…")
                } else if let Some(p) = &self.preview {
                    v_flex()
                        .mt_3()
                        .gap_4()
                        .children(review_notice_element(p.review.as_ref(), cx))
                        .children(p.sections.iter().map(|s| preview_section_card(k, s)))
                        .into_any_element()
                } else {
                    muted_line(
                        k,
                        self.online_error
                            .as_deref()
                            .unwrap_or("Could not read the lyrics on that page."),
                    )
                };
                v_flex()
                    .child(heading(k, &r.title))
                    .child(
                        h_flex()
                            .mt_1()
                            .items_center()
                            .gap_1p5()
                            .text_size(text::LABEL.size)
                            .text_color(k.text(TextStep::T500))
                            .child(Icon::new(KairoIcon::Globe).size_2p5())
                            .child(meta)
                            .when(r.existing_song_id.is_some(), |d| d.child("· In library")),
                    )
                    .child(content)
                    .into_any_element()
            }
            Row::Entry(_) => return None,
            Row::Local(hit) => {
                let song = &lyrics.songs()[hit.song];
                let artist = if song.artist.is_empty() {
                    "Unknown artist".to_owned()
                } else {
                    song.artist.clone()
                };
                let sections = song.sections.len();
                v_flex()
                    .child(heading(k, &song.title))
                    .child(
                        div()
                            .mt_1()
                            .text_size(text::LABEL.size)
                            .text_color(k.text(TextStep::T500))
                            .child(if sections > 0 {
                                format!("{artist} · {sections} sections")
                            } else {
                                artist
                            }),
                    )
                    .child(if sections > 0 {
                        v_flex()
                            .mt_3()
                            .gap_4()
                            .children(song.sections.iter().map(|s| preview_section_card(k, s)))
                            .into_any_element()
                    } else {
                        muted_line(k, "This song has no lyrics saved yet.")
                    })
                    .into_any_element()
            }
        };
        let local = matches!(row, Row::Local(_));
        let added = match &row {
            Row::Local(hit) => lyrics
                .songs()
                .get(hit.song)
                .is_some_and(|s| self.added.as_deref() == Some(s.id.as_str())),
            _ => false,
        };
        let add_label = if added {
            "Added".to_owned()
        } else if let Some(name) = setlist_name {
            format!("Add to {name}")
        } else {
            "Add to playlist".into()
        };
        let open_label = match &row {
            Row::Online(r) if self.importing.as_deref() == Some(r.id.as_str()) => "Importing…",
            Row::Online(r) if rows::lyrics_unavailable(r) => "Open source",
            Row::Online(_) => "Import & open",
            Row::Local(_) | Row::Entry(_) => "Open",
        };
        let (add, open, edit, close_preview) =
            (entity.clone(), entity.clone(), entity.clone(), entity);
        let active = self.active;
        let preview_panel = v_flex()
            .id(ids::PREVIEW)
            .test_support()
            .aria_label("Song preview")
            .w(px(400.))
            .h(px(HEADER_HEIGHT + BODY_HEIGHT))
            .flex_none()
            .overflow_hidden()
            .dialog_surface(cx)
            .child(
                h_flex()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .border_b_1()
                    .border_color(k.panel_border)
                    .child(section_heading("Lyrics preview", cx))
                    .child(
                        Button::new("lyrics-quick-open-preview-close")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(KairoIcon::X))
                            .accessibility_label("Close preview")
                            .tooltip("Close preview")
                            .on_click(move |_, _, cx| {
                                close_preview.update(cx, |this, cx| {
                                    this.preview_open = false;
                                    cx.notify();
                                })
                            }),
                    ),
            )
            .child(
                div()
                    .id("lyrics-quick-open-preview-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_5()
                    .py_4()
                    .child(motion::animate(
                        div().child(body),
                        ("quick-open-preview-song", active),
                        motion::DETECT_STATE_IN,
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .px_4()
                    .py_2p5()
                    .border_t_1()
                    .border_color(k.panel_border)
                    .child(
                        Button::new(ids::ADD)
                            .secondary()
                            .small()
                            .icon(Icon::new(if added {
                                KairoIcon::Check
                            } else {
                                KairoIcon::Plus
                            }))
                            .label(add_label)
                            .disabled(!local)
                            .when(!local, |b| b.tooltip("Import the song first"))
                            .on_click(move |_, _, cx| {
                                add.update(cx, |this, cx| this.add_active(cx))
                            }),
                    )
                    .child(
                        Button::new(ids::EDIT)
                            .secondary()
                            .small()
                            .icon(Icon::new(KairoIcon::Pencil))
                            .label(if local { "Edit" } else { "Import & edit" })
                            .disabled(self.importing.is_some())
                            .on_click(move |_, _, cx| {
                                edit.update(cx, |this, cx| this.edit_row(active, cx))
                            }),
                    )
                    .child(
                        Button::new(ids::OPEN)
                            .primary()
                            .small()
                            .label(open_label)
                            .disabled(self.importing.is_some())
                            .on_click(move |_, _, cx| {
                                open.update(cx, |this, cx| this.open_row(active, cx))
                            }),
                    ),
            );
        Some(motion::animate(
            preview_panel,
            "quick-open-preview-in",
            motion::FLYOUT_IN,
            cx,
        ))
    }
}

fn heading(k: kairo_ui_kit::KairoColors, title: &str) -> AnyElement {
    div()
        .text_size(text::LG.size)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(k.text_primary)
        .child(title.to_owned())
        .into_any_element()
}

fn muted_line(k: kairo_ui_kit::KairoColors, line: &str) -> AnyElement {
    div()
        .mt_6()
        .text_size(text::XS.size)
        .text_color(k.text(TextStep::T500))
        .child(line.to_owned())
        .into_any_element()
}

/// A section's label and its lines, as read-only text.
pub(crate) fn section_block(
    k: kairo_ui_kit::KairoColors,
    section: &LyricsSongSection,
) -> AnyElement {
    let label = if section.label.is_empty() {
        section.kind.as_str().to_owned()
    } else {
        section.label.clone()
    };
    v_flex()
        .child(
            div()
                .text_size(text::LABEL.size)
                .font_weight(FontWeight::MEDIUM)
                .text_color(k.text(TextStep::T500))
                .child(label),
        )
        .child(
            v_flex()
                .mt_1()
                .text_size(text::SM.size)
                .text_color(k.text(TextStep::T300))
                .children(
                    section
                        .lines
                        .iter()
                        .map(|l| div().min_h_2().child(l.clone())),
                ),
        )
        .into_any_element()
}

impl Render for QuickOpen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = *cx.kairo();
        let rows_n = self.row_count();
        let sizes: Rc<Vec<_>> = Rc::new((0..rows_n).map(|i| self.row_size(i)).collect());
        let entity = cx.entity();
        let list: AnyElement = if rows_n > 0 {
            v_virtual_list(cx.entity(), ids::LIST, sizes, |this, range, window, cx| {
                range
                    .map(|i| this.render_row(i, window, cx))
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        } else if self.online_searching {
            v_flex()
                .id(ids::EMPTY)
                .test_support()
                .flex_1()
                .min_h_32()
                .items_center()
                .justify_center()
                .px_6()
                .text_center()
                .text_size(text::XS.size)
                .text_color(k.text(TextStep::T400))
                .child(format!("Searching online for “{}”…", self.query.trim()))
                .into_any_element()
        } else {
            let detail = self.online_error.clone().unwrap_or_else(|| {
                if self.can_search_web() {
                    "Press Enter to look for it online.".into()
                } else {
                    "Type at least 3 characters to search online.".into()
                }
            });
            v_flex()
                .id(ids::EMPTY)
                .test_support()
                .flex_1()
                .min_h_32()
                .items_center()
                .justify_center()
                .px_6()
                .text_center()
                .child(
                    div()
                        .text_size(text::SM.size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(k.text_primary)
                        .child("Not in your library"),
                )
                .child(
                    div()
                        .mt_1()
                        .max_w(px(340.))
                        .text_size(text::LABEL.size)
                        .text_color(if self.online_error.is_some() {
                            k.danger_text
                        } else {
                            k.text(TextStep::T500)
                        })
                        .child(detail),
                )
                .into_any_element()
        };
        let search_web = (self.can_search_web()
            && !self.online_searching
            && self.online.is_empty())
        .then(|| {
            let e = entity.clone();
            h_flex()
                .id(ids::SEARCH_WEB)
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Search the web for “{}”", self.query.trim()))
                .aria_keyshortcuts("Meta+Enter")
                .map(|d| pressable(d, k))
                .flex_none()
                .mx_2()
                .my_2()
                .gap_2()
                .items_center()
                .px_2()
                .py_1p5()
                .rounded(radius::base())
                .hover(|s| s.bg(k.ink(0.05)))
                .on_click(move |_, _, cx| e.update(cx, |this, cx| this.search_web(cx)))
                .child(
                    Icon::new(KairoIcon::Globe)
                        .size_3p5()
                        .text_color(k.text(TextStep::T500)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(text::XS.size)
                        .text_color(k.text_primary)
                        .child(format!("Search online for “{}”", self.query.trim())),
                )
                .child(key_cap(if rows_n == 0 { "↵" } else { "⌘↵" }, cx))
        });
        let searching_more = (self.online_searching && rows_n > 0).then(|| {
            div()
                .flex_none()
                .px_4()
                .py_2p5()
                .text_size(text::LABEL.size)
                .text_color(k.text(TextStep::T400))
                .child(format!("Searching online for “{}”…", self.query.trim()))
        });
        let online_err = self
            .online_error
            .as_ref()
            .filter(|_| rows_n > 0)
            .map(|err| {
                let retry = entity.clone();
                h_flex()
                    .mx_2p5()
                    .mb_2()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_1p5()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(text::LABEL.size)
                            .text_color(k.danger_text)
                            .child(err.clone()),
                    )
                    .when(self.can_search_web(), |d| {
                        d.child(
                            Button::new("lyrics-quick-open-retry-web")
                                .ghost()
                                .xsmall()
                                .label("Try again")
                                .on_click(move |_, _, cx| {
                                    retry.update(cx, |this, cx| this.search_web(cx))
                                }),
                        )
                    })
            });
        let clear = (!self.query.is_empty()).then(|| {
            let e = entity.clone();
            Button::new(ids::CLEAR)
                .ghost()
                .xsmall()
                .icon(Icon::new(KairoIcon::X))
                .accessibility_label("Clear search")
                .tooltip("Clear search")
                .on_click(move |_, window, cx| e.update(cx, |this, cx| this.clear(window, cx)))
        });
        let close_btn = {
            let e = entity.clone();
            Button::new("lyrics-quick-open-close")
                .ghost()
                .xsmall()
                .icon(Icon::new(KairoIcon::X))
                .accessibility_label("Close search")
                .tooltip("Close (Esc)")
                .on_click(move |_, _, cx| e.update(cx, |this, cx| this.close(cx)))
        };
        let backdrop = entity.clone();

        let divider_border = k.panel_border;
        let muted_fg = k.text(TextStep::T500);
        let hover_fg = k.text_primary;
        let dialog = v_flex()
            .id(ids::DIALOG)
            .test_support()
            .role(Role::Dialog)
            .aria_label("Search song library")
            .track_focus(&self.focus)
            .w(px(440.))
            .flex_none()
            .overflow_hidden()
            .dialog_surface(cx)
            .child(
                h_flex()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_3p5()
                    .border_b_1()
                    .border_color(divider_border)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .kairo_size()
                                .appearance(false)
                                .prefix(Icon::new(KairoIcon::Search).size_4()),
                        ),
                    )
                    .children(clear)
                    .child(close_btn),
            )
            .when(!self.entries.is_empty(), |d| {
                let entity = entity.clone();
                let accent_fg = k.accent(kairo_ui_kit::tokens::Step::S300);
                d.child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap_5()
                        .py_2p5()
                        .border_b_1()
                        .border_color(divider_border)
                        .children(SearchScope::ALL.into_iter().map(|scope| {
                            let active = self.scope == scope;
                            let e = entity.clone();
                            let label = scope.label();
                            v_flex()
                                .id(SharedString::from(format!(
                                    "quick-open-scope-{}",
                                    label.to_lowercase()
                                )))
                                .role(Role::Tab)
                                .aria_label(label)
                                .aria_selected(active)
                                .items_center()
                                .justify_center()
                                .gap_1()
                                .map(|el| {
                                    if active {
                                        el.text_color(accent_fg)
                                    } else {
                                        el.text_color(muted_fg)
                                            .hover(move |s| s.text_color(hover_fg))
                                    }
                                })
                                .on_click(move |_, _, cx| {
                                    e.update(cx, |this, cx| this.set_scope(scope, cx))
                                })
                                .child(Icon::new(scope.icon().fill()).size(px(22.)))
                                .child(
                                    div()
                                        .text_size(text::LABEL.size)
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .child(label),
                                )
                        })),
                )
            })
            .child(
                v_flex()
                    .h(px(BODY_HEIGHT))
                    .min_h_0()
                    .child(list)
                    .children(search_web)
                    .children(searching_more)
                    .children(online_err)
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .gap_6()
                            .h(px(34.))
                            .border_t_1()
                            .border_color(divider_border)
                            .text_size(text::XS.size)
                            .text_color(muted_fg)
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .child(key_cap("⌘↵", cx))
                                    .child("Add to playlist"),
                            )
                            .child(h_flex().gap_1p5().child(key_cap("↵", cx)).child("Open")),
                    ),
            );
        // One reversible transition for the scrim, panel and preview. Fading
        // the parent and panel separately would multiply their opacity.
        let visibility = motion::dialog_visibility("quick-open", !self.closing, window, cx);
        div()
            .opacity(visibility)
            .id(ids::BACKDROP)
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            // Centred in the window (owner, 2026-11-16).
            .items_center()
            .px_4()
            .py_6()
            .bg(k.scrim())
            .occlude()
            .on_mouse_down(gpui_kit::MouseButton::Left, move |_, _, cx| {
                backdrop.update(cx, |this, cx| this.close(cx))
            })
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    // Clicks inside the finder do not reach the backdrop.
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation()
                    })
                    .child(dialog)
                    .children(self.render_preview(cx)),
            )
            .into_any_element()
    }
}

fn preview_section_card(k: kairo_ui_kit::KairoColors, section: &LyricsSongSection) -> AnyElement {
    // A thin rule in the section's colour marks it, with no box around it.
    h_flex()
        .items_stretch()
        .gap_3()
        .child(
            div()
                .w(px(2.))
                .flex_none()
                .bg(kairo_ui_kit::tokens::section_color(rows::section_kind(
                    section.kind,
                ))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .py_0p5()
                .child(section_block(k, section)),
        )
        .into_any_element()
}
