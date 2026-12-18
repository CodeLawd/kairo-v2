//! What to bring over from ProPresenter: everything found is ticked, whole
//! groups or single items can be left out. File → Import shows it in a
//! dialog, first-run setup as a page; each draws its own buttons around it.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, Context, ElementId, EventEmitter, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
    uniform_list,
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

/// What a ProPresenter library has that Kairo does not.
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
    /// `None` when this computer has no ProPresenter library.
    fn find(&self, reply: Reply<Option<Found>>);
    /// Answers with a line saying what was imported.
    /// The songs also go to `playlist`.
    fn import(&self, choice: Choice, playlist: PlaylistPick, reply: Reply<String>);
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
}

pub struct ProPresenterChooser {
    backend: Arc<dyn ProPresenterBackend>,
    state: State,
    left_out: Choice,
    playlist: PlaylistPick,
    open: Option<GroupKind>,
    busy: bool,
    error: Option<SharedString>,
}

impl EventEmitter<Imported> for ProPresenterChooser {}

impl ProPresenterChooser {
    /// Starts looking at once.
    pub fn new(backend: Arc<dyn ProPresenterBackend>, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = futures_channel::oneshot::channel();
        backend.find(Box::new(move |r| {
            let _ = tx.send(r);
        }));
        cx.spawn(async move |this, cx| {
            let found = rx
                .await
                .unwrap_or_else(|_| Err("ProPresenter’s library could not be read.".into()));
            let _ = this.update(cx, |this, cx| {
                this.state = match found {
                    Ok(Some(found)) => State::Found(found),
                    Ok(None) => State::Missing,
                    Err(error) => State::Failed(error.into()),
                };
                cx.notify();
            });
        })
        .detach();
        Self {
            backend,
            state: State::Looking,
            left_out: Choice::new(),
            playlist: PlaylistPick::None,
            open: None,
            busy: false,
            error: None,
        }
    }

    fn groups(&self) -> &[Group] {
        match &self.state {
            State::Found(found) => &found.groups,
            _ => &[],
        }
    }

    /// There is something to import.
    pub fn has_something(&self) -> bool {
        !self.groups().is_empty()
    }

    pub fn busy(&self) -> bool {
        self.busy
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
        let (tx, rx) = futures_channel::oneshot::channel();
        self.backend.import(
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
        let count = if ticked == total {
            total.to_string()
        } else {
            format!("{ticked} of {total}")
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
        let picker = (kind == GroupKind::Songs && ticked > 0).then(|| {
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
            .rounded(radius::xl())
            .bg(k.surface_secondary)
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
        let body = v_flex().w_full().gap_2();
        match &self.state {
            State::Looking => {
                body.child(status("Looking for your ProPresenter library".into(), true))
            }
            State::Missing => body.child(status(
                "No ProPresenter 22 library on this computer. For older versions, import the song \
                 files with Lyrics file."
                    .into(),
                false,
            )),
            State::Failed(error) => body.child(status(error.clone(), false)),
            State::Found(found) if found.groups.is_empty() => body.child(status(
                "Everything Kairo can use from ProPresenter is already here.".into(),
                false,
            )),
            State::Found(found) => body
                .children(
                    found
                        .groups
                        .iter()
                        .enumerate()
                        .map(|(i, g)| self.render_group(i, g, cx))
                        .collect::<Vec<_>>(),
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
