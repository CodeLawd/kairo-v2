//! What to bring over from another presentation app (ProPresenter,
//! EasyWorship, FreeShow and others): everything found is ticked, whole
//! groups or single items can be left out. The first app found on this
//! computer is chosen; "From" switches to another, or to a library folder
//! picked by hand. File → Import shows it in a dialog, first-run setup as a
//! page; each draws its own buttons around it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, Context, ElementId, EventEmitter, FontWeight, Image, ImageFormat,
    InteractiveElement, IntoElement, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, px, uniform_list,
};
use kairo_ui_kit::components::{PlaylistPick, playlist_picker};
use kairo_ui_kit::tokens::{TextStep, radius, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt};

use crate::Reply;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupKind {
    Songs,
    Playlists,
    Themes,
    Look,
    Media,
    Timers,
    Messages,
}

impl GroupKind {
    fn title(self) -> &'static str {
        match self {
            Self::Songs => "Songs",
            Self::Playlists => "Playlists",
            Self::Themes => "Themes",
            Self::Look => "Use your ProPresenter look",
            Self::Media => "Backgrounds and videos",
            Self::Timers => "Timers",
            Self::Messages => "Messages",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Songs => "Lyrics, in the order you sing them",
            Self::Playlists => "With their songs in order",
            Self::Themes => "Lyrics and scripture designs",
            Self::Look => "Changes how all your screens show lyrics and scripture",
            Self::Media => "Copied into Kairo’s media",
            Self::Timers => "Countdowns, with their lengths",
            Self::Messages => "Ready to show on screen",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub kind: GroupKind,
    pub items: Vec<Item>,
}

/// An app Kairo can import from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Stable id: "propresenter", "easyworship".
    pub app: String,
    pub name: String,
    /// Its library is on this computer where the app keeps it.
    pub found: bool,
    /// The app's own icon, as a PNG, when the app is installed here.
    pub icon: Option<PathBuf>,
}

/// Where to read from: an app's own library, or a folder picked by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct From {
    pub app: String,
    pub folder: Option<PathBuf>,
}

/// What another app's library has that Kairo does not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Only groups with something in them.
    pub groups: Vec<Group>,
    /// What stays behind, said before the import.
    pub note: Option<String>,
    /// Kairo’s playlists, id and name, for the songs to join.
    pub lists: Vec<(String, String)>,
}

/// The ticked items.
pub type Choice = HashSet<(GroupKind, String)>;

pub trait ProPresenterBackend: Send + Sync + 'static {
    /// Every app Kairo can import from, in the order to try them.
    fn sources(&self, reply: Reply<Vec<Source>>);
    /// `None` when there is no library there.
    fn find(&self, from: From, reply: Reply<Option<Found>>);
    /// Answers with a line saying what was imported.
    /// The songs also go to `playlist`.
    fn import(&self, from: From, choice: Choice, playlist: PlaylistPick, reply: Reply<String>);
    /// Asks for the folder an app's library is in; `None` when cancelled.
    fn choose_folder(&self, reply: Reply<Option<PathBuf>>);
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Looking,
    Missing,
    Failed(SharedString),
    Found(Found),
}

/// The import ended; says what came in.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported(pub SharedString);

pub mod ids {
    pub const STATUS: &str = "propresenter-status";
    pub const ERROR: &str = "propresenter-error";
    /// Followed by the group's place in the list.
    pub const GROUP: &str = "propresenter-group";
    pub const OPEN: &str = "propresenter-open";
    pub const ITEM: &str = "propresenter-item";
    pub const PLAYLIST: &str = "propresenter-playlist";
    /// What was found, in one line.
    pub const SUMMARY: &str = "propresenter-summary";
    /// Back to the list of apps.
    pub const CHANGE: &str = "propresenter-change";
    /// Reads a library from a folder picked by hand.
    pub const FOLDER: &str = "propresenter-folder";
    /// Followed by the app's place in the list.
    pub const APP: &str = "propresenter-app";
}

pub struct ProPresenterChooser {
    backend: Arc<dyn ProPresenterBackend>,
    sources: Vec<Source>,
    from: Option<From>,
    /// Showing the list of apps instead of one app's library.
    picking: bool,
    state: State,
    left_out: Choice,
    playlist: PlaylistPick,
    open: Option<GroupKind>,
    busy: bool,
    error: Option<SharedString>,
}

impl EventEmitter<Imported> for ProPresenterChooser {}

impl ProPresenterChooser {
    /// Starts looking at once: the first app found with something new.
    pub fn new(backend: Arc<dyn ProPresenterBackend>, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = futures_channel::oneshot::channel();
        backend.sources(Box::new(move |r| {
            let _ = tx.send(r);
        }));
        let finder = backend.clone();
        cx.spawn(async move |this, cx| {
            let sources = rx.await.ok().and_then(Result::ok).unwrap_or_default();
            let found: Vec<From> = sources
                .iter()
                .filter(|s| s.found)
                .map(|s| From {
                    app: s.app.clone(),
                    folder: None,
                })
                .collect();
            let _ = this.update(cx, |this, cx| {
                this.sources = sources;
                cx.notify();
            });
            // The first with something new; else the first found at all.
            let mut first = None;
            for from in found {
                let state = look(&finder, from.clone()).await;
                let useful = matches!(&state, State::Found(f) if !f.groups.is_empty());
                if useful {
                    first = Some((from, state));
                    break;
                }
                first.get_or_insert((from, state));
            }
            let _ = this.update(cx, |this, cx| {
                // Straight to an app with something new; otherwise the list.
                this.picking =
                    !matches!(&first, Some((_, State::Found(f))) if !f.groups.is_empty());
                match first {
                    Some((from, state)) => {
                        this.from = Some(from);
                        this.state = state;
                    }
                    None => this.state = State::Missing,
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            backend,
            sources: Vec::new(),
            from: None,
            picking: false,
            state: State::Looking,
            left_out: Choice::new(),
            playlist: PlaylistPick::None,
            open: None,
            busy: false,
            error: None,
        }
    }

    /// The app being imported from, by name.
    pub fn source_name(&self) -> Option<&str> {
        let app = &self.from.as_ref()?.app;
        self.sources
            .iter()
            .find(|s| s.app == *app)
            .map(|s| s.name.as_str())
    }

    fn name(&self) -> &str {
        self.source_name().unwrap_or("the other app")
    }

    /// Reads `from` instead; a folder is asked for first when `ask`.
    fn switch(&mut self, app: String, ask: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let folder = if ask {
                let (tx, rx) = futures_channel::oneshot::channel();
                backend.choose_folder(Box::new(move |r| {
                    let _ = tx.send(r);
                }));
                match rx.await.ok().and_then(Result::ok).flatten() {
                    Some(folder) => Some(folder),
                    None => return,
                }
            } else {
                None
            };
            let from = From { app, folder };
            let _ = this.update(cx, |this, cx| {
                this.from = Some(from.clone());
                this.picking = false;
                this.state = State::Looking;
                this.left_out.clear();
                this.open = None;
                this.error = None;
                cx.notify();
            });
            let picked = from.folder.is_some();
            let mut state = look(&backend, from).await;
            let _ = this.update(cx, |this, cx| {
                if picked && state == State::Missing {
                    state = State::Failed(
                        format!("There is no {} library in that folder.", this.name()).into(),
                    );
                }
                this.state = state;
                cx.notify();
            });
        })
        .detach();
    }

    fn groups(&self) -> &[Group] {
        match &self.state {
            State::Found(found) => &found.groups,
            _ => &[],
        }
    }

    /// There is something to import.
    pub fn has_something(&self) -> bool {
        !self.picking && !self.groups().is_empty()
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// The import button's words: everything, until something is left out.
    pub fn import_label(&self) -> &'static str {
        if self.left_out.is_empty() {
            "Import everything"
        } else {
            "Import selected"
        }
    }

    pub fn set_playlist(&mut self, pick: PlaylistPick, cx: &mut Context<Self>) {
        self.playlist = pick;
        cx.notify();
    }

    pub fn choice(&self) -> Choice {
        self.groups()
            .iter()
            .flat_map(|g| g.items.iter().map(|i| (g.kind, i.id.clone())))
            .filter(|key| !self.left_out.contains(key))
            .collect()
    }

    fn count(&self, group: &Group) -> usize {
        group
            .items
            .iter()
            .filter(|i| !self.left_out.contains(&(group.kind, i.id.clone())))
            .count()
    }

    fn set(&mut self, key: (GroupKind, String), ticked: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if ticked {
            self.left_out.remove(&key);
        } else {
            self.left_out.insert(key);
        }
        cx.notify();
    }

    fn set_group(&mut self, kind: GroupKind, ticked: bool, cx: &mut Context<Self>) {
        let keys: Vec<_> = self
            .groups()
            .iter()
            .filter(|g| g.kind == kind)
            .flat_map(|g| g.items.iter().map(|i| (kind, i.id.clone())))
            .collect();
        for key in keys {
            self.set(key, ticked, cx);
        }
    }

    /// Imports what is ticked; [`Imported`] follows, or the error shows here.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        let choice = self.choice();
        if self.busy || choice.is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        let Some(from) = self.from.clone() else {
            return;
        };
        let (tx, rx) = futures_channel::oneshot::channel();
        self.backend.import(
            from,
            choice,
            self.playlist.clone(),
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        cx.spawn(async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err("The import was interrupted.".into()));
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(summary) => cx.emit(Imported(summary.into())),
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_group(&self, index: usize, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let kind = group.kind;
        let total = group.items.len();
        let ticked = self.count(group);
        let open = self.open == Some(kind);
        // The look is one choice, with nothing inside to pick from.
        let single = kind == GroupKind::Look;
        let count = match ticked {
            0 => "None".to_owned(),
            n if n == total => format!("All {total}"),
            n => format!("{n} of {total}"),
        };
        let list = open.then(|| {
            uniform_list(
                ElementId::NamedInteger("propresenter-items".into(), index as u64),
                total,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| this.render_item(index, i, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .h(px(32. * total.min(6) as f32))
            // Under the group's title.
            .ml_8()
            .mr_2()
            .mb_2()
        });
        let picker = (kind == GroupKind::Songs && open && ticked > 0).then(|| {
            let lists = match &self.state {
                State::Found(found) => found.lists.clone(),
                _ => Vec::new(),
            };
            let this = cx.entity();
            // Under the group's title.
            div().pl(px(42.)).pr_2().pb_2p5().child(playlist_picker(
                ids::PLAYLIST,
                lists.into_iter().map(|(id, n)| (id, n.into())).collect(),
                &self.playlist,
                self.busy,
                move |to, cx| this.update(cx, |this, cx| this.set_playlist(to, cx)),
                cx,
            ))
        });
        v_flex()
            .flex_none()
            .w_full()
            .when(index > 0, |row| {
                row.border_t_1().border_color(k.surface_line)
            })
            .child(
                h_flex()
                    .gap_3()
                    .px_3p5()
                    .py_2p5()
                    .child(
                        Checkbox::new(ElementId::NamedInteger(ids::GROUP.into(), index as u64))
                            .accessibility_label(kind.title())
                            .checked(ticked == total)
                            .indeterminate(ticked > 0 && ticked < total)
                            .disabled(self.busy)
                            .on_change(cx.listener(move |this, _: &bool, _, cx| {
                                this.set_group(kind, ticked < total, cx)
                            })),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(text::SM.size)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(k.text_primary)
                                    .child(kind.title()),
                            )
                            .child(
                                div()
                                    .text_size(text::XS.size)
                                    .text_color(k.text(TextStep::T400))
                                    .child(kind.detail()),
                            ),
                    )
                    .when(!single, |row| {
                        row.child(
                            Button::new(ElementId::NamedInteger(ids::OPEN.into(), index as u64))
                                .ghost()
                                .small()
                                .accessibility_label(format!("Choose {}", kind.title()))
                                .label(count)
                                .child(
                                    Icon::new(if open {
                                        KairoIcon::ChevronDown
                                    } else {
                                        KairoIcon::ChevronRight
                                    })
                                    .size_3p5(),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open = (this.open != Some(kind)).then_some(kind);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .children(list)
            .children(picker)
            .into_any_element()
    }

    fn render_item(
        &self,
        group: usize,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let k = *cx.kairo();
        let group = self.groups().get(group)?;
        let item = group.items.get(index)?;
        let key = (group.kind, item.id.clone());
        Some(
            h_flex()
                .h(px(32.))
                .pl_2p5()
                .child(
                    Checkbox::new(ElementId::NamedInteger(ids::ITEM.into(), index as u64))
                        .label(item.title.clone())
                        .text_size(text::SM.size)
                        .text_color(k.text(TextStep::T200))
                        .checked(!self.left_out.contains(&key))
                        .disabled(self.busy)
                        .on_change(cx.listener(move |this, ticked: &bool, _, cx| {
                            this.set(key.clone(), *ticked, cx)
                        })),
                )
                .into_any_element(),
        )
    }
}

/// Reads one library into the state to show.
async fn look(backend: &Arc<dyn ProPresenterBackend>, from: From) -> State {
    let (tx, rx) = futures_channel::oneshot::channel();
    backend.find(
        from,
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    match rx.await {
        Ok(Ok(Some(found))) => State::Found(found),
        Ok(Ok(None)) => State::Missing,
        Ok(Err(error)) => State::Failed(error.into()),
        Err(_) => State::Failed("The library could not be read.".into()),
    }
}

/// Each app's logo, for when the app is not installed here.
static LOGOS: std::sync::LazyLock<Vec<(&'static str, Arc<Image>)>> =
    std::sync::LazyLock::new(|| {
        let logo = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
        let propresenter = logo(include_bytes!("../assets/apps/propresenter.png"));
        vec![
            ("propresenter", propresenter.clone()),
            ("propresenter6", propresenter),
            (
                "easyworship",
                logo(include_bytes!("../assets/apps/easyworship.png")),
            ),
            (
                "freeshow",
                logo(include_bytes!("../assets/apps/freeshow.png")),
            ),
            ("openlp", logo(include_bytes!("../assets/apps/openlp.png"))),
            (
                "opensong",
                logo(include_bytes!("../assets/apps/opensong.png")),
            ),
        ]
    });

/// The installed app's icon, else its logo, else its first letter on a tile.
fn app_icon(source: &Source, size: f32, cx: &Context<ProPresenterChooser>) -> AnyElement {
    let k = *cx.kairo();
    let logo = LOGOS
        .iter()
        .find(|(app, _)| *app == source.app)
        .map(|(_, image)| image.clone());
    match (&source.icon, logo) {
        (Some(path), _) => img(path.clone())
            .size(px(size))
            .flex_none()
            .into_any_element(),
        (None, Some(logo)) => img(logo).size(px(size)).flex_none().into_any_element(),
        (None, None) => div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(size * 0.24))
            .bg(k.surface_line)
            .text_size(px(size * 0.46))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(k.text(TextStep::T200))
            .child(source.name.chars().next().unwrap_or('?').to_string())
            .into_any_element(),
    }
}

impl ProPresenterChooser {
    fn source(&self) -> Option<&Source> {
        let app = &self.from.as_ref()?.app;
        self.sources.iter().find(|s| s.app == *app)
    }

    /// The chosen app, with a way back to the list.
    fn render_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.picking {
            return None;
        }
        let source = self.source()?;
        let k = *cx.kairo();
        let folder = self.from.as_ref().and_then(|f| f.folder.as_ref());
        Some(
            h_flex()
                .px_3p5()
                .gap_3()
                .child(app_icon(source, 32., cx))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(text::SM.size)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(k.text_primary)
                                .child(source.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(text::XS.size)
                                .text_color(k.text(TextStep::T400))
                                .truncate()
                                .child(match (folder, &self.state) {
                                    (Some(f), _) => f.display().to_string(),
                                    (None, State::Missing) => {
                                        "Not found on this computer".to_owned()
                                    }
                                    (None, _) => "Found on this computer".to_owned(),
                                }),
                        ),
                )
                .child(
                    Button::new(ids::CHANGE)
                        .ghost()
                        .small()
                        .label("Change")
                        .accessibility_label("Import from a different app")
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.picking = true;
                            this.error = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// Every app: those found here first, ready to read; the rest ask for
    /// their folder.
    fn render_apps(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let mut order: Vec<&Source> = self.sources.iter().filter(|s| s.found).collect();
        order.extend(self.sources.iter().filter(|s| !s.found));
        let current = self.from.as_ref().map(|f| f.app.as_str());
        let rows: Vec<AnyElement> = order
            .into_iter()
            .enumerate()
            .map(|(i, source)| {
                let app = source.app.clone();
                h_flex()
                    .id(ElementId::NamedInteger(ids::APP.into(), i as u64))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("Import from {}", source.name)))
                    .tab_index(0)
                    .focus_visible(|row| row.border_1().border_color(k.focus_ring()))
                    .active(|row| row.bg(k.ink(0.1)))
                    .w_full()
                    .gap_3()
                    .px_3p5()
                    .py_2p5()
                    .when(i > 0, |row| row.border_t_1().border_color(k.surface_line))
                    .hover(|row| row.bg(k.ink(0.05)))
                    .child(app_icon(source, 32., cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(text::SM.size)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(k.text_primary)
                                    .child(source.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(text::XS.size)
                                    .text_color(k.text(TextStep::T400))
                                    .child(if source.found {
                                        "Found on this computer"
                                    } else {
                                        "Not found on this computer"
                                    }),
                            ),
                    )
                    .when(
                        current == Some(source.app.as_str()) && source.found,
                        |row| {
                            row.child(
                                Icon::new(KairoIcon::Check)
                                    .size_4()
                                    .text_color(k.text(TextStep::T300)),
                            )
                        },
                    )
                    .child(
                        Icon::new(KairoIcon::ChevronRight)
                            .size_3p5()
                            .text_color(k.text(TextStep::T400)),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.switch(app.clone(), false, cx)),
                    )
                    .into_any_element()
            })
            .collect();
        v_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .px_3p5()
                    .text_size(text::SM.size)
                    .text_color(k.text(TextStep::T300))
                    .child("Which app are your songs in?"),
            )
            .child(
                v_flex()
                    .w_full()
                    .rounded(radius::xl())
                    .bg(k.surface_secondary)
                    .overflow_hidden()
                    .children(rows),
            )
            .into_any_element()
    }
}

impl Render for ProPresenterChooser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = *cx.kairo();
        let status = |words: SharedString, spinning: bool| {
            h_flex()
                .id(ids::STATUS)
                .test_support()
                .role(Role::Status)
                .aria_label(words.clone())
                .justify_center()
                .gap_2()
                .py_6()
                .text_size(text::SM.size)
                .text_color(k.text(TextStep::T300))
                .when(spinning, |row| row.child(Spinner::new().small()))
                .child(div().min_w_0().child(words))
        };
        let name = self.name().to_owned();
        let body = v_flex().w_full().gap_3().children(self.render_bar(cx));
        if self.picking && !self.sources.is_empty() {
            return body.child(self.render_apps(cx));
        }
        match &self.state {
            State::Looking if self.from.is_none() => {
                body.child(status("Looking for songs from other apps".into(), true))
            }
            State::Looking => {
                body.child(status(format!("Reading your {name} library").into(), true))
            }
            State::Missing => {
                let app = self
                    .from
                    .as_ref()
                    .map(|f| f.app.clone())
                    .unwrap_or_default();
                body.child(
                    v_flex()
                        .items_center()
                        .gap_1()
                        .py_6()
                        .child(
                            div()
                                .id(ids::STATUS)
                                .test_support()
                                .role(Role::Status)
                                .aria_label(SharedString::from(format!(
                                    "Can’t find {name} on this computer"
                                )))
                                .text_size(text::SM.size)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(k.text_primary)
                                .child(format!("Can’t find {name} on this computer")),
                        )
                        .child(
                            div()
                                .text_size(text::XS.size)
                                .text_color(k.text(TextStep::T400))
                                .child(
                                    "If its library is on a drive or in another folder, choose it.",
                                ),
                        )
                        .child(
                            Button::new(ids::FOLDER)
                                .small()
                                .mt_2()
                                .label("Choose folder…")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.switch(app.clone(), true, cx)
                                })),
                        ),
                )
            }
            State::Failed(error) => body.child(status(error.clone(), false)),
            // A library with no songs, or one already brought over.
            State::Found(found) if found.groups.is_empty() => body.child(status(
                match &found.note {
                    Some(note) => format!("Nothing to bring over from {name}. {note}"),
                    None => format!("Everything Kairo can use from {name} is already here."),
                }
                .into(),
                false,
            )),
            State::Found(found) => body
                .child(
                    div()
                        .id(ids::SUMMARY)
                        .test_support()
                        .px_3p5()
                        .text_size(text::SM.size)
                        .text_color(k.text(TextStep::T300))
                        .child(format!("Untick anything you want to leave in {name}.")),
                )
                // One grouped card: a row per kind, each opening onto its items.
                .child(
                    v_flex()
                        .w_full()
                        .rounded(radius::xl())
                        .bg(k.surface_secondary)
                        .overflow_hidden()
                        .children(
                            found
                                .groups
                                .iter()
                                .enumerate()
                                .map(|(i, g)| self.render_group(i, g, cx))
                                .collect::<Vec<_>>(),
                        ),
                )
                .children(found.note.clone().map(|note| {
                    div()
                        .px_3p5()
                        .pt_1()
                        .text_size(text::XS.size)
                        .text_color(k.text(TextStep::T400))
                        .child(note)
                }))
                .children(self.error.clone().map(|error| {
                    div()
                        .id(ids::ERROR)
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .px_3p5()
                        .text_size(text::SM.size)
                        .text_color(k.danger_text)
                        .child(error)
                })),
        }
    }
}
