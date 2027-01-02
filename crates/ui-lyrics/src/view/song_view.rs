//! The song view (`SectionSlideGrid`, `SongDivider`, `SlideContextMenu`,
//! `QuickEditCard` and the song header in `Lyrics.tsx`): one continuous
//! responsive grid per song across section boundaries, section colours and
//! labels, hotkeys, arrows, zoom, picks, paint, quick edit and push, with
//! every song of an open playlist laid out in order.

use kairo_ui_kit::components::EmptyState;
use kairo_ui_kit::components::{PopoverButtonTriggerExt, PopoverTriggerExt};
use std::rc::Rc;

use gpui_kit::Focusable;
use gpui_kit::StyledImage;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, h_flex, v_flex};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, ClipboardItem, Context, Entity, FontWeight,
    HighlightStyle, Hsla, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels,
    Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Task, WeakEntity, Window, canvas, div, point, prelude::FluentBuilder, px,
};
use kairo_domain::lyrics::reorder::Side;
use kairo_domain::lyrics::{LyricsSectionType, LyricsSong};
use kairo_domain::program::ProgramTransition;
use kairo_ui_kit::ControlSize;
use kairo_ui_kit::components::status::{self, key_cap, live_badge, next_tag, sending};
use kairo_ui_kit::components::{ConfirmRequest, ZoomChanged, ZoomControl, ZoomRange, confirm};
use kairo_ui_kit::tokens::{Hue, Step, TextStep, metrics, radius, section_color, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt};

use super::LyricsWorkspace;
use crate::grid::{self, GridItem, SlideCard, Step as GridStep};
use crate::model::{Back, Lyrics, PickGesture};
use crate::rows;

/// Element ids, for tests.
pub mod ids {
    pub const VIEW: &str = super::super::ids::SONG;
    pub const GRID: &str = "lyrics-slide-grid";
    pub const SEARCH: &str = "lyrics-slide-search";
    pub const NO_MATCH: &str = "lyrics-slide-no-match";
    pub const HINT: &str = "lyrics-slide-hint";
    pub const UP_NEXT: &str = "lyrics-up-next";
    pub const NEXT: &str = "lyrics-up-next-next";
    pub const AGAIN: &str = "lyrics-up-next-again";
    pub fn choice(nth: usize) -> String {
        format!("lyrics-up-next-{nth}")
    }
    pub const DONE: &str = "lyrics-select-done";
    /// Turns the section hotkeys on and off.
    pub const HOTKEYS: &str = "lyrics-hotkeys";
    pub const BACK: &str = "lyrics-back-to-previous";
    pub const TRANSITION: &str = "lyrics-transition";
    pub const TRANSITION_ALL: &str = "lyrics-transition-all";
    pub const TRANSITION_SCREENS: &str = "lyrics-transition-add-screen";
    pub const TRANSITION_LENGTH: &str = "lyrics-transition-length";
    pub fn screen_transition(output: &str) -> String {
        format!("lyrics-transition-{output}")
    }
    pub const ACTIONS: &str = "lyrics-song-actions";
    pub const QUICK_EDIT: &str = "lyrics-quick-edit";
    pub const QUICK_EDIT_SAVE: &str = "lyrics-quick-edit-save";
    pub const SEND_ERROR: &str = "lyrics-send-error";

    pub fn slide(index: usize) -> String {
        format!("lyrics-slide-{index}")
    }
    /// A card of another song in the playlist.
    pub fn other_slide(song: &str, index: usize) -> String {
        format!("lyrics-slide-{song}-{index}")
    }
    /// Inside a card the search found; `current` marks the one shown.
    pub fn found(card: &str, current: bool) -> String {
        if current {
            format!("{card}-found-current")
        } else {
            format!("{card}-found")
        }
    }
    pub const FOUND_COUNT: &str = "lyrics-slide-found-count";
    pub fn line(slide: usize, line: usize) -> String {
        format!("lyrics-slide-{slide}-line-{line}")
    }
    pub fn divider(song: &str) -> String {
        format!("lyrics-song-band-{song}")
    }
}

/// A slide being dragged within the open song.
#[derive(Clone)]
pub struct SlideDrag {
    pub from: usize,
    label: SharedString,
}

impl gpui_kit::Render for SlideDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        kairo_ui_kit::components::DragPill::new(self.label.clone(), "♪").render_pill(cx)
    }
}

/// The view's own controls: zoom, the quick-edit text box and the grid's
/// measured width.
pub(super) struct SongControls {
    zoom: Entity<ZoomControl>,
    /// How long slides take to change, in ms.
    length: Entity<SliderState>,
    search: Entity<InputState>,
    quick: Entity<TextareaState>,
    quick_for: Option<usize>,
    width: Rc<std::cell::Cell<f32>>,
    /// The song view's scroll, so a search can bring its match into view.
    scroll: ScrollHandle,
    /// Which of the search's matches is shown, and how many there are.
    hit: Rc<Cell<usize>>,
    hits: Rc<Cell<usize>>,
    /// Set when the shown match should be scrolled into view.
    reveal: Rc<Cell<bool>>,
    /// The scroll's glide; replacing or dropping it stops the one running.
    glide: Option<Task<()>>,
    /// Where each playlist song starts in the scroll, in order.
    bands: Rc<RefCell<Vec<(String, f32)>>>,
    /// A song to bring to the top: one chosen in the list.
    band: Rc<RefCell<Option<String>>>,
    /// The open song when last drawn, to see it change.
    last_song: RefCell<Option<String>>,
    /// A song opened by scrolling or by a click in view: no need to scroll.
    spied: Rc<RefCell<Option<String>>>,
    _subscriptions: Vec<Subscription>,
}

/// The lengths offered, in ms: shortest, longest and step, as in Screens.
const TRANSITION_LENGTHS: (f32, f32, f32) = (100., 2000., 50.);

/// A user's line colour (`#RRGGBB` from the song file) as a fill.
fn line_color(hex: &str) -> Option<Hsla> {
    gpui_kit::Rgba::try_from(hex).ok().map(Hsla::from)
}

impl SongControls {
    pub(super) fn new(
        model: &Entity<Lyrics>,
        window: &mut Window,
        cx: &mut Context<LyricsWorkspace>,
    ) -> Self {
        let zoom = cx.new(|cx| {
            ZoomControl::new(
                "lyrics-zoom",
                "Slide size",
                ZoomRange {
                    min: grid::ZOOM_MIN,
                    max: grid::ZOOM_MAX,
                    default: grid::ZOOM_DEFAULT,
                    step: 5.0,
                    button_step: 10.0,
                },
                grid::ZOOM_DEFAULT,
                window,
                cx,
            )
        });
        let quick = cx.new(|cx| TextareaState::new(window, cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search slides"));
        let mut subs = Vec::new();
        let (hit, hits, reveal) = (
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(0)),
            Rc::new(Cell::new(false)),
        );
        let m = model.clone();
        let (h, r) = (hit.clone(), reveal.clone());
        subs.push(
            cx.subscribe(&search, move |_, search, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let query = search.read(cx).value().to_string();
                    h.set(0);
                    r.set(true);
                    m.update(cx, |m, cx| m.set_slide_query(query, cx));
                }
            }),
        );
        // Return shows the next match, Shift-Return the one before.
        let focus = search.read(cx).focus_handle(cx);
        let weak = cx.entity().downgrade();
        let (h, n, r) = (hit.clone(), hits.clone(), reveal.clone());
        subs.push(cx.intercept_keystrokes(move |event, window, cx| {
            let n = n.get();
            if event.keystroke.key != "enter" || !focus.is_focused(window) || n == 0 {
                return;
            }
            let back = event.keystroke.modifiers.shift;
            h.set((h.get() + if back { n - 1 } else { 1 }) % n);
            r.set(true);
            if let Some(this) = weak.upgrade() {
                this.update(cx, |_, cx| cx.notify());
            }
            cx.stop_propagation();
        }));
        // Esc shows every slide again and gives the keys back to the song.
        let weak = cx.entity().downgrade();
        let focus = search.read(cx).focus_handle(cx);
        let m = model.clone();
        subs.push(cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key == "escape" && focus.is_focused(window) {
                m.update(cx, |m, cx| m.set_slide_query(String::new(), cx));
                if let Some(this) = weak.upgrade() {
                    let song = this.read(cx).song_focus.clone();
                    song.focus(window, cx);
                }
                cx.stop_propagation();
            }
        }));
        let m = model.clone();
        subs.push(
            cx.subscribe(&zoom, move |_, _, ZoomChanged(v): &ZoomChanged, cx| {
                let v = *v;
                m.update(cx, |m, cx| m.set_zoom(v, cx));
            }),
        );
        let mut saved = model.read(cx).transition().duration_ms;
        let length = cx.new(|_| {
            let (min, max, step) = TRANSITION_LENGTHS;
            SliderState::new()
                .min(min)
                .max(max)
                .step(step)
                .default_value(saved as f32)
        });
        let m = model.clone();
        subs.push(cx.subscribe(&length, move |_, _, event: &SliderEvent, cx| {
            // Saved once, where the drag ends.
            if let SliderEvent::Release(value) = event {
                let duration_ms = f64::from(value.start());
                m.update(cx, |m, cx| {
                    let transition = m.transition().clone();
                    m.set_transition(
                        ProgramTransition {
                            duration_ms,
                            ..transition
                        },
                        cx,
                    )
                });
            }
            cx.notify();
        }));
        // Screens sets it too. Only a real change moves the slider, so other
        // news cannot pull it out of a drag.
        subs.push(
            cx.observe_in(model, window, move |this, model, window, cx| {
                let now = model.read(cx).transition().duration_ms;
                if now != saved {
                    saved = now;
                    let slider = this.song.length.clone();
                    slider.update(cx, |s, cx| s.set_value(now as f32, window, cx));
                }
            }),
        );
        let m = model.clone();
        subs.push(
            cx.subscribe(&quick, move |this, _, event: &InputEvent, cx| {
                // Clicking away saves (`onBlur={() => finish(true)}`).
                if let InputEvent::Blur = event {
                    let text = this.song.quick.read(cx).value().to_string();
                    m.update(cx, |m, cx| m.save_quick_edit(text, cx));
                }
            }),
        );
        let weak = cx.entity().downgrade();
        let focus = quick.read(cx).focus_handle(cx);
        let m = model.clone();
        subs.push(cx.intercept_keystrokes(move |event, window, cx| {
            if !focus.is_focused(window) {
                return;
            }
            let k = &event.keystroke;
            let command = k.modifiers.platform || k.modifiers.control;
            if k.key == "escape" {
                m.update(cx, |m, cx| m.cancel_quick_edit(cx));
                cx.stop_propagation();
            } else if k.key == "enter" && command {
                let text = weak
                    .read_with(cx, |this, cx| this.song.quick.read(cx).value().to_string())
                    .unwrap_or_default();
                m.update(cx, |m, cx| m.save_quick_edit(text, cx));
                cx.stop_propagation();
            }
        }));
        Self {
            zoom,
            length,
            search,
            quick,
            quick_for: None,
            width: Rc::new(std::cell::Cell::new(720.)),
            scroll: ScrollHandle::new(),
            hit,
            hits,
            reveal,
            glide: None,
            bands: Rc::new(RefCell::new(Vec::new())),
            band: Rc::new(RefCell::new(None)),
            last_song: RefCell::new(None),
            spied: Rc::new(RefCell::new(None)),
            _subscriptions: subs,
        }
    }

    pub(super) fn search_focus(&self, cx: &App) -> gpui_kit::FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }

    pub(super) fn sync_search(&self, model: &Entity<Lyrics>, window: &mut Window, cx: &mut App) {
        let query = model.read(cx).slide_query().to_owned();
        if self.search.read(cx).value().as_ref() != query {
            self.search
                .update(cx, |s, cx| s.set_value(query, window, cx));
        }
    }

    pub(super) fn sync(&mut self, model: &Entity<Lyrics>, window: &mut Window, cx: &mut App) {
        let m = model.read(cx);
        let editing = m.quick_edit().map(|(i, t)| (i, t.to_owned()));
        let now = editing.as_ref().map(|(i, _)| *i);
        if now != self.quick_for {
            if let Some((_, text)) = editing {
                self.quick.update(cx, |s, cx| {
                    s.set_value(text, window, cx);
                    s.focus(window, cx);
                });
            }
            self.quick_for = now;
        }
    }
}

/// The line under a slide.
const CAPTION: f32 = 24.;

/// The song header is one row from this pane width, two below it.
const ONE_ROW_HEADER: f32 = 780.;
/// Below this width its buttons drop their words, which stay in the tooltips.
const TIGHT_HEADER: f32 = 340.;

impl LyricsWorkspace {
    /// The song view answers keys: it has focus, and nobody is typing in it.
    fn takes_keys(&self, window: &Window, cx: &App) -> bool {
        self.song_focus.contains_focused(window, cx)
            && !self
                .song
                .search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            && self.model.read(cx).quick_edit().is_none()
    }

    /// Keys while the song view has focus: arrows step, letters and digits
    /// are section hotkeys, Backspace goes back to the previous slide, Esc
    /// ends paint, picks and select mode.
    pub(super) fn song_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Letters typed in the search are not hotkeys.
        if !self.takes_keys(window, cx) {
            return;
        }
        let k = &event.keystroke;
        let m = &k.modifiers;
        if m.alt || m.control || m.platform {
            return;
        }
        // A held key is this page's too, but it acts once.
        if event.is_held {
            cx.stop_propagation();
            return;
        }
        // With slides picked, Backspace and Delete are about those slides:
        // neither may reach the screens, and only Delete asks to delete.
        if matches!(k.key.as_str(), "backspace" | "delete") && !m.shift {
            let picked: Vec<usize> = {
                let model = self.model.read(cx);
                model.slide_picks().selected().iter().copied().collect()
            };
            if !picked.is_empty() {
                cx.stop_propagation();
                if k.key == "delete" {
                    self.delete_slides(picked, window, cx);
                }
                return;
            }
        }
        let handled = self.model.update(cx, |model, cx| match k.key.as_str() {
            "escape" => model.escape(cx),
            "left" | "up" if !m.shift => {
                model.arrow(false, cx);
                true
            }
            "right" | "down" if !m.shift => {
                model.arrow(true, cx);
                true
            }
            "backspace" if !m.shift => {
                !model.selecting() && model.paint().is_none() && model.go_back(cx)
            }
            key if !m.shift => model.hotkey(key, cx).is_some(),
            _ => false,
        });
        if handled {
            // What went live may not match the search: show every slide.
            self.model
                .update(cx, |m, cx| m.set_slide_query(String::new(), cx));
            cx.stop_propagation();
        }
    }

    fn delete_slides(&mut self, slides: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self.model.read(cx).selected_song().map(|s| s.title.clone()) else {
            return;
        };
        if slides.is_empty() {
            return;
        }
        let what = if slides.len() == 1 {
            "this slide".to_owned()
        } else {
            format!("these {} slides", slides.len())
        };
        let model = self.model.clone();
        confirm(
            ConfirmRequest::new(format!("Delete {what} from “{title}”?"), "Delete").destructive(),
            window,
            cx,
            move |ok, _, cx| {
                if ok {
                    model.update(cx, |m, cx| m.delete_slides(slides, cx));
                }
            },
        );
    }

    fn render_card(
        &self,
        card: &SlideCard,
        width: f32,
        passive_song: Option<&str>,
        found: Found,
        // It goes next, and whether → sends it from here.
        next: Option<bool>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroller = (found == Found::Current).then(|| self.scroller(cx));
        let k = *cx.kairo();
        let m = self.model.read(cx);
        let zoom = m.zoom();
        let index = card.index;
        let passive = passive_song.is_some();
        let song_id = passive_song
            .map(str::to_owned)
            .or_else(|| m.selected_id().map(str::to_owned))
            .unwrap_or_default();
        let live = m.live_slide_of(&song_id) == Some(index);
        let picked = !passive && m.slide_picks().contains(&index);
        let pushing = !passive && m.pushing() == Some(index);
        let painting = !passive && m.paint().is_some();
        let busy = m.busy();
        let hotkeys_on = m.hotkeys_on();
        let slide_h = width * 9. / 16.;
        let id: SharedString = match passive_song {
            Some(song) => ids::other_slide(song, index).into(),
            None => ids::slide(index).into(),
        };
        let not_sent = m.not_sent_slide_of(&song_id) == Some(index);
        // Inside the thumbnail's edge and always there, so no state moves it.
        let frame = div().absolute().inset_0().map(|d| {
            if live {
                d.border_2().border_color(k.live_edge)
            } else if picked {
                d.border_2().border_color(k.accent(Step::S500))
            } else {
                match found {
                    Found::Current => d.border_2().border_color(k.focus_ring()),
                    Found::Match => d.border_2().border_color(k.focus_ring().opacity(0.5)),
                    Found::No if next.is_some() => {
                        d.border_1().border_color(k.text(TextStep::T400))
                    }
                    Found::No => d
                        .border_1()
                        .border_color(gpui_kit::transparent_black())
                        .group_hover("slide-card", |s| s.border_color(k.ink(0.3))),
                }
            }
        });
        let state = if live {
            "Live"
        } else if pushing {
            "Sending…"
        } else if not_sent {
            "Not sent"
        } else if next.is_some() {
            "Next"
        } else {
            ""
        };
        let reveal = scroller.map(|scroller| {
            let reveal = self.song.reveal.clone();
            canvas(
                move |bounds, window, _| {
                    if reveal.replace(false) {
                        reveal_in(&scroller, bounds, window);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        });
        // The lyrics theme's background under a scrim, with a screen's square
        // corners.
        let background = m.card_background().clone();
        let artwork = background.image.is_some() || background.color.is_some();
        let model = self.model.clone();
        let size = grid::text_size(card.lines.len(), zoom);
        let query = m.slide_query().trim().to_owned();
        let mark = k.hue(Hue::Orange);
        let lines: Vec<AnyElement> = if card.lines.is_empty() {
            vec![
                div()
                    .italic()
                    .text_size(text::LABEL.size)
                    .text_color(k.white.opacity(0.6))
                    .child("Empty")
                    .into_any_element(),
            ]
        } else {
            card.lines
                .iter()
                .enumerate()
                .map(|(j, line)| {
                    let color = line
                        .color
                        .as_deref()
                        .and_then(line_color)
                        .unwrap_or(k.white.opacity(0.9));
                    let (section, source) = (card.section, line.source_line_index);
                    let paint = model.clone();
                    div()
                        .id(SharedString::from(ids::line(index, j)))
                        .test_support()
                        .w_full()
                        .text_center()
                        .line_clamp(2)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(size))
                        .text_color(color)
                        .child({
                            let marks = if found == Found::No {
                                Vec::new()
                            } else {
                                grid::found_ranges(&line.text, &query)
                            };
                            StyledText::new(line.text.clone()).with_highlights(
                                marks.into_iter().map(|r| {
                                    (
                                        r,
                                        HighlightStyle {
                                            background_color: Some(mark),
                                            color: Some(k.neutral(Step::S950)),
                                            ..Default::default()
                                        },
                                    )
                                }),
                            )
                        })
                        .when(painting, |d| {
                            d.hover(|s| s.underline()).on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                paint.update(cx, |m, cx| m.paint_line(section, source, cx))
                            })
                        })
                        .into_any_element()
                })
                .collect()
        };
        let click = model.clone();
        let click_song = song_id.clone();
        let spied = self.song.spied.clone();
        let search = self.song.search.read(cx).focus_handle(cx);
        let song_focus = self.song_focus.clone();
        let label = card.label.clone();
        let found_id = (found != Found::No)
            .then(|| SharedString::from(ids::found(&id, found == Found::Current)));
        let mut el =
            v_flex()
                .id(id)
                .test_support()
                .role(Role::Button)
                .aria_label(SharedString::from(format!("Show slide {}", index + 1)))
                .aria_selected(picked)
                .when(!state.is_empty(), |d| d.aria_description(state))
                .group("slide-card")
                .relative()
                .w(px(width))
                .rounded_b(radius::sm())
                .map(|d| {
                    if live {
                        d.bg(k.live_tint())
                    } else if picked {
                        d.bg(k.row_selected())
                    } else {
                        d.active(|s| s.bg(k.ink(0.1)))
                    }
                })
                .children(reveal)
                .children(found_id.map(|id| div().id(id).test_support().absolute()))
                .on_click(move |event, window, cx| {
                    // The arrows step on from a slide found by searching.
                    if search.is_focused(window) {
                        song_focus.focus(window, cx);
                    }
                    let mods = event.modifiers();
                    let gesture = if mods.shift {
                        Some(PickGesture::Range)
                    } else if mods.platform || mods.control {
                        Some(PickGesture::Toggle)
                    } else {
                        None
                    };
                    let song = click_song.clone();
                    if passive {
                        // The song is already in view: opening it needs no scroll.
                        *spied.borrow_mut() = Some(song.clone());
                    }
                    click.update(cx, |m, cx| {
                        if passive {
                            m.push_slide(song, index, cx)
                        } else {
                            m.click_slide(index, gesture, cx)
                        }
                    })
                })
                .child(
                    div()
                        .child(
                            div()
                                .relative()
                                .h(px(slide_h))
                                .w_full()
                                .overflow_hidden()
                                .bg(gpui_kit::black())
                                .when_some(background.color, |d, rgb| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .size_full()
                                            .bg(gpui_kit::rgb(rgb))
                                            .opacity(background.opacity),
                                    )
                                })
                                .when_some(background.image.clone(), |d, path| {
                                    d.child(
                                        gpui_kit::img(std::path::PathBuf::from(path))
                                            .absolute()
                                            .size_full()
                                            .object_fit(gpui_kit::ObjectFit::Cover)
                                            .opacity(background.opacity),
                                    )
                                })
                                .when(artwork, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .size_full()
                                            .bg(gpui_kit::black().opacity(0.4)),
                                    )
                                })
                                .child(
                                    v_flex()
                                        .absolute()
                                        .size_full()
                                        .items_center()
                                        .justify_center()
                                        .gap_0p5()
                                        .px(px(14.))
                                        .overflow_hidden()
                                        .children(lines),
                                )
                                .child(frame),
                        )
                        .child(
                            h_flex()
                                .h(px(CAPTION))
                                .gap_1p5()
                                .px_1()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T300))
                                .child(section_swatch(card.kind))
                                .child(div().min_w_0().truncate().child(label))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(k.text(TextStep::T500))
                                        .child((index + 1).to_string()),
                                )
                                .children(card.hotkey.clone().map(|key| {
                                    key_cap(key, cx).when(!hotkeys_on, |d| d.opacity(0.5))
                                }))
                                .child(div().flex_1())
                                .map(|d| {
                                    if live {
                                        d.child(live_badge(cx))
                                    } else if pushing {
                                        d.child(sending(cx))
                                    } else if not_sent {
                                        d.child(status::not_sent(cx))
                                    } else if let Some(arrows) = next {
                                        d.child(next_tag(cx))
                                            .when(arrows, |d| d.child(key_cap("→", cx)))
                                    } else {
                                        d
                                    }
                                }),
                        ),
                )
                .when(picked, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(6.))
                            .top(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size_4()
                            .rounded(radius::sm())
                            .bg(k.control_accent)
                            .text_color(k.on_accent)
                            .child(Icon::new(KairoIcon::Check).size_2p5()),
                    )
                });
        if passive || busy {
            return el.into_any_element();
        }
        // The open song's cards drag, drop and take the slide menu.
        let drag = SlideDrag {
            from: index,
            label: format!("Slide {}", index + 1).into(),
        };
        let half = |before: bool, cx: &mut Context<Self>| {
            let m = model.clone();
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w_1_2()
                .when(before, |d| d.left_0())
                .when(!before, |d| d.right_0())
                .drag_over::<SlideDrag>(move |s, _, _, _| {
                    if before {
                        s.border_l_2().border_color(k.focus_ring())
                    } else {
                        s.border_r_2().border_color(k.focus_ring())
                    }
                })
                .on_drop(cx.listener(move |_, drag: &SlideDrag, _, cx| {
                    let side = if before { Side::Before } else { Side::After };
                    let from = drag.from;
                    m.update(cx, |m, cx| m.move_slide(from, index, side, cx));
                    cx.stop_propagation();
                }))
        };
        if !painting {
            el = el
                .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                .child(half(true, cx))
                .child(half(false, cx));
        }
        let menu_model = model.clone();
        let page = cx.entity();
        let section = card.section;
        if painting {
            return el.into_any_element();
        }
        el.context_menu(move |menu, window, cx| {
            slide_menu(menu, &menu_model, &page, index, section, window, cx)
        })
        .into_any_element()
    }

    fn render_quick_edit(
        &self,
        card: &SlideCard,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = *cx.kairo();
        let model = self.model.clone();
        let quick = self.song.quick.clone();
        v_flex()
            .id(ids::QUICK_EDIT)
            .test_support()
            .relative()
            .w(px(width))
            .child(
                div()
                    .relative()
                    .h(px(width * 9. / 16.))
                    .bg(k.monitor())
                    .border_2()
                    .border_color(k.focus_ring())
                    .child(
                        Textarea::new(&self.song.quick)
                            .appearance(false)
                            .h(px(width * 9. / 16.))
                            .aria_label(format!("Edit slide {}", card.index + 1)),
                    )
                    .child(
                        div().absolute().right(px(6.)).top(px(6.)).child(
                            Button::new(ids::QUICK_EDIT_SAVE)
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(KairoIcon::X))
                                .accessibility_label("Close and save")
                                .tooltip("Close and save (⌘↵)")
                                .on_click(move |_, _, cx| {
                                    let text = quick.read(cx).value().to_string();
                                    model.update(cx, |m, cx| m.save_quick_edit(text, cx))
                                }),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .h_6()
                    .gap_1p5()
                    .px_1()
                    .text_size(text::LABEL.size)
                    .text_color(k.text(TextStep::T400))
                    .child(section_swatch(card.kind))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child("⌘↵ save · Esc cancel"),
                    )
                    .child((card.index + 1).to_string()),
            )
            .into_any_element()
    }

    fn render_grid(
        &self,
        song: &LyricsSong,
        passive: bool,
        found: &[usize],
        current: Option<usize>,
        next: Option<&(GridStep, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = *cx.kairo();
        let m = self.model.read(cx);
        let next = next.filter(|(n, _)| n.song == song.id);
        let (columns, card_w) = grid::layout(self.song.width.get(), m.zoom());
        let card_w = card_w.floor().max(1.);
        let items = grid::song_grid(song, m.gloss());
        let editing = (!passive).then(|| m.quick_edit().map(|(i, _)| i)).flatten();
        let passive_song = passive.then_some(song.id.as_str());
        let mut children: Vec<AnyElement> = items
            .iter()
            .map(|item| match item {
                GridItem::Card(card) if editing == Some(card.index) => {
                    self.render_quick_edit(card, card_w, cx)
                }
                GridItem::Card(card) => {
                    let found = if current == Some(card.index) {
                        Found::Current
                    } else if found.contains(&card.index) {
                        Found::Match
                    } else {
                        Found::No
                    };
                    let next =
                        next.and_then(|(n, arrows)| (n.slide == card.index).then_some(*arrows));
                    self.render_card(card, card_w, passive_song, found, next, cx)
                }
                GridItem::EmptySection { kind, label, .. } => h_flex()
                    .gap_1p5()
                    .px_1()
                    .text_size(text::LABEL.size)
                    .text_color(k.text(TextStep::T300))
                    .child(section_swatch(*kind))
                    .child(label.clone())
                    .into_any_element(),
            })
            .collect();
        let mut rows = Vec::new();
        while !children.is_empty() {
            let take = children.len().min(columns);
            let row: Vec<AnyElement> = children.drain(..take).collect();
            rows.push(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(grid::GAP))
                    .children(row),
            );
        }
        v_flex()
            .id(if passive {
                SharedString::from(format!("{}-{}", ids::GRID, song.id))
            } else {
                ids::GRID.into()
            })
            .test_support()
            .w_full()
            .gap(px(grid::GAP))
            .children(rows)
            .into_any_element()
    }

    /// Another song's slides, built only while they are on show: a service's
    /// playlist is hundreds of slides, and a screenful of them matters. The
    /// room they take is kept, so scrolling and jumping land as before.
    fn render_grid_in_view(
        &self,
        song: &LyricsSong,
        found: &[usize],
        next: Option<&(GridStep, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.model.read(cx);
        let items = grid::song_grid(song, m.gloss());
        if items.iter().any(|i| !matches!(i, GridItem::Card(_))) {
            return self.render_grid(song, true, found, None, next, cx);
        }
        let (columns, card_w) = grid::layout(self.song.width.get(), m.zoom());
        let rows = items.len().div_ceil(columns) as f32;
        let card_h = px(card_w.floor().max(1.) * 9. / 16.) + px(CAPTION);
        let height = card_h * rows + px(grid::GAP) * (rows - 1.).max(0.);
        let (page, song) = (cx.entity(), song.clone());
        let (found, next) = (found.to_vec(), next.cloned());
        canvas(
            move |bounds, window, cx| {
                bounds.intersects(&window.content_mask().bounds).then(|| {
                    let mut grid = page.update(cx, |this, cx| {
                        this.render_grid(&song, true, &found, None, next.as_ref(), cx)
                    });
                    grid.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                    grid
                })
            },
            |_, grid, window, cx| {
                if let Some(mut grid) = grid {
                    grid.paint(window, cx);
                }
            },
        )
        .w_full()
        .h(height)
        .into_any_element()
    }

    fn render_song_band(
        &self,
        song: &LyricsSong,
        position: usize,
        current: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = *cx.kairo();
        let count = grid::slide_count_label(grid::slide_count(song));
        let model = self.model.clone();
        let id = song.id.clone();
        h_flex()
            .id(SharedString::from(ids::divider(&song.id)))
            .test_support()
            .role(Role::Button)
            .aria_label(SharedString::from(song.title.clone()))
            .aria_selected(current)
            .h(metrics::panel_header_height())
            .w_full()
            .gap_2()
            .map(|d| {
                if current {
                    // Already the open song: pressing it changes nothing.
                    d.text_color(k.text_primary).on_click(|_, _, _| {})
                } else {
                    d.text_color(k.text(TextStep::T300))
                        .hover(|s| s.text_color(k.text_primary))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |m, cx| m.select_song(id.clone(), cx))
                        })
                }
            })
            .child(
                div()
                    .flex_none()
                    .text_size(text::XS.size)
                    .text_color(k.text(TextStep::T500))
                    .child(position.to_string()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(text::SM.size)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(song.title.clone()),
            )
            .when(!song.artist.is_empty(), |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(text::XS.size)
                        .text_color(k.text(TextStep::T500))
                        .child(song.artist.clone()),
                )
            })
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .text_size(text::LABEL.size)
                    .text_color(k.text(TextStep::T500))
                    .child(count),
            )
            .into_any_element()
    }

    /// How lyrics change, on every screen and on each one, and how long that
    /// takes. Everything else follows Screens → Looks & transition.
    fn render_transition(&self, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let m = model.read(cx);
        let all = m.transition().kind;
        // What the screens do, not what is set: they may all differ from `all`.
        let on = m.screens().iter().filter(|s| s.on);
        let mut kinds = on.map(|s| m.transition_on(s));
        let first = kinds.next().unwrap_or(all);
        let label = if kinds.all(|kind| kind == first) {
            first.label()
        } else {
            "Per screen"
        };
        let length = self.song.length.clone();
        Popover::new("lyrics-transition-popover")
            .anchor(gpui_kit::Anchor::TopRight)
            .button_trigger(
                Button::new(ids::TRANSITION)
                    .ghost()
                    .small()
                    .h_7()
                    .icon(Icon::new(KairoIcon::MonitorPlay))
                    .label(label)
                    .accessibility_label(format!("Lyrics transition: {label}"))
                    .tooltip("How lyrics change on each screen")
                    .dropdown_caret(true),
            )
            .content(move |_, _, cx| {
                super::transition_panel::render(&model, &length, cx.entity(), cx)
            })
            .into_any_element()
    }

    fn render_actions(&self, song: &LyricsSong, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.clone();
        let busy = self.model.read(cx).busy();
        let has_keys = song.sections.iter().any(|s| s.hotkey.is_some());
        let text = grid::song_text(song);
        let id = song.id.clone();
        let gloss = self.model.read(cx).gloss().to_owned();
        let translating = self.model.read(cx).translating();
        let can_undo = self.model.read(cx).can_undo_translation();
        let translate_model = model.clone();
        let undo_model = model.clone();
        Button::new(ids::ACTIONS)
            .ghost()
            .small()
            .size_7()
            .icon(Icon::new(KairoIcon::MoreHorizontal))
            .accessibility_label("Song actions")
            .tooltip("Song actions")
            .popover_trigger()
            .dropdown_menu(move |menu, window, cx| {
                let (sel, auto, clear, paint, export) = (
                    model.clone(),
                    model.clone(),
                    model.clone(),
                    model.clone(),
                    model.clone(),
                );
                let (text, id, gloss) = (text.clone(), id.clone(), gloss.clone());
                let mut menu = menu
                    .item(
                        PopupMenuItem::new("Select slides").on_click(move |_, _, cx| {
                            sel.update(cx, |m, cx| m.start_selecting(cx))
                        }),
                    )
                    .separator()
                    .item(PopupMenuItem::new("Copy lyrics").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                    }))
                    .item(
                        PopupMenuItem::new("Assign hotkeys")
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                auto.update(cx, |m, cx| m.set_hotkeys(true, cx))
                            }),
                    );
                if has_keys {
                    menu = menu.item(PopupMenuItem::new("Clear hotkeys").disabled(busy).on_click(
                        move |_, _, cx| clear.update(cx, |m, cx| m.set_hotkeys(false, cx)),
                    ));
                }
                let tm = translate_model.clone();
                menu = menu.submenu(
                    if translating {
                        "Translating…"
                    } else {
                        "Translate to English"
                    },
                    window,
                    cx,
                    move |mut menu, _, _| {
                        menu = menu.label("Sung in");
                        for (code, name) in crate::model::TRANSLATE_SOURCES {
                            let m = tm.clone();
                            menu =
                                menu.item(PopupMenuItem::new(name).disabled(translating).on_click(
                                    move |_, _, cx| m.update(cx, |m, cx| m.translate(code, cx)),
                                ));
                        }
                        menu
                    },
                );
                if can_undo {
                    let um = undo_model.clone();
                    menu = menu.item(
                        PopupMenuItem::new("Undo translation")
                            .disabled(translating)
                            .on_click(move |_, _, cx| {
                                um.update(cx, |m, cx| m.undo_translation(cx))
                            }),
                    );
                }
                menu.submenu("Paint line color", window, cx, move |menu, _, _| {
                    let (a, b) = (paint.clone(), paint.clone());
                    let g = gloss.clone();
                    menu.item(PopupMenuItem::new("Translation line color").on_click(
                        move |_, _, cx| {
                            a.update(cx, |m, cx| m.set_paint(Some(Some(g.clone())), cx))
                        },
                    ))
                    .item(
                        PopupMenuItem::new("Clear color (automatic)").on_click(move |_, _, cx| {
                            b.update(cx, |m, cx| m.set_paint(Some(None), cx))
                        }),
                    )
                })
                .separator()
                .item(
                    PopupMenuItem::new("Export as Kairo file…")
                        .icon(Icon::new(KairoIcon::Upload))
                        .on_click(move |_, _, cx| {
                            export.update(cx, |m, cx| m.export_song(id.clone(), cx))
                        }),
                )
            })
            .into_any_element()
    }

    /// The right pane when a song is open.
    pub(super) fn render_song_view(
        &self,
        song: LyricsSong,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = *cx.kairo();
        let scroller = self.scroller(cx);
        let m = self.model.read(cx);
        let playlist: Vec<LyricsSong> = m.playlist_songs().into_iter().cloned().collect();
        let list_name = m.viewing_setlist().map(|l| l.name.clone());
        let selecting = m.selecting();
        let picked = m.slide_picks().len();
        let painting = m.paint().is_some();
        let error = m.error().map(str::to_owned);
        let translate_error = m.translate_error().map(str::to_owned);
        let hint = grid::hint(painting, selecting, picked);
        let arrows = self.takes_keys(window, cx);
        let next = m.next_step().map(|step| (step, arrows));
        let tight = self.song.width.get() < TIGHT_HEADER;
        let header: AnyElement = if let (false, Some(name)) = (playlist.is_empty(), list_name) {
            h_flex()
                .gap_2()
                .items_baseline()
                .child(
                    div()
                        .truncate()
                        .text_size(text::SM.size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(k.text_primary)
                        .child(name),
                )
                .child(
                    div()
                        .text_size(text::XS.size)
                        .text_color(k.text(TextStep::T500))
                        .child(playlist.len().to_string()),
                )
                .into_any_element()
        } else {
            let credits = [
                Some(if song.artist.is_empty() {
                    "Unknown artist".to_owned()
                } else {
                    song.artist.clone()
                }),
                song.ccli_number
                    .clone()
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("CCLI #{c}")),
                song.copyright
                    .clone()
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("© {c}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            // One line: the credits give way before the title does.
            h_flex()
                .gap_2()
                .min_w_0()
                .items_baseline()
                .child(
                    div()
                        .max_w_full()
                        .flex_none()
                        .truncate()
                        .text_size(text::SM.size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(k.text_primary)
                        .child(song.title.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(text::LABEL.size)
                        .text_color(k.text(TextStep::T500))
                        .child(credits),
                )
                .into_any_element()
        };
        let done = (selecting).then(|| {
            let model = self.model.clone();
            Button::new(ids::DONE)
                .small()
                .h_7()
                .icon(Icon::new(KairoIcon::Check))
                .label("Done")
                .on_click(move |_, _, cx| model.update(cx, |m, cx| m.clear_slide_picks(cx)))
        });
        // While the song is up, every part has a key.
        let keys =
            song.sections.iter().any(|s| s.hotkey.is_some()) || m.live_slide_of(&song.id).is_some();
        let hotkeys = keys.then(|| {
            let on = m.hotkeys_on();
            let live = on && arrows;
            let (label, tip) = if live {
                (
                    "Hotkeys on",
                    "A section's letter puts it live. Press to turn off",
                )
            } else if on {
                (
                    "Hotkeys on, waiting for a click on the slides",
                    "Click the slides to use section letters. Press to turn off",
                )
            } else {
                ("Hotkeys off", "Press to let a section's letter put it live")
            };
            Button::new(ids::HOTKEYS)
                .ghost()
                .small()
                .h_7()
                .icon(Icon::new(KairoIcon::Keyboard))
                .when(!tight, |b| {
                    b.label(if on { "Hotkeys on" } else { "Hotkeys off" })
                })
                .accessibility_label(label)
                .tooltip(tip)
                .toggled(on)
                .selected(live)
                .when(live, |b| b.bg(k.row_selected()))
                .when(!live, |b| b.text_color(k.text(TextStep::T500)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.model.update(cx, |m, cx| m.toggle_hotkeys(cx));
                    // Turned on from the search: give the letters to the song.
                    if this.model.read(cx).hotkeys_on() {
                        this.song_focus.focus(window, cx);
                    }
                }))
        });
        let back = {
            let model = self.model.clone();
            let back = m.back();
            let label = match back {
                Some(Back::Clear) => "Take this slide off the screens",
                _ => "Back to the previous slide",
            };
            Button::new(ids::BACK)
                .ghost()
                .small()
                .size_7()
                .icon(Icon::new(KairoIcon::Undo))
                .accessibility_label(label)
                .tooltip(format!("{label} (⌫)"))
                .disabled(back.is_none())
                .on_click(move |_, _, cx| {
                    model.update(cx, |m, cx| {
                        m.go_back(cx);
                    })
                })
        };
        let query = m.slide_query().trim().to_owned();
        let gloss = m.gloss().to_owned();
        {
            let mut last = self.song.last_song.borrow_mut();
            if last.as_deref() != Some(song.id.as_str()) {
                let spied = self.song.spied.borrow_mut().take();
                if !playlist.is_empty() && spied.as_deref() != Some(song.id.as_str()) {
                    *self.song.band.borrow_mut() = Some(song.id.clone());
                }
                *last = Some(song.id.clone());
            }
        }
        self.song.bands.borrow_mut().clear();
        let shown: Vec<&LyricsSong> = if playlist.is_empty() {
            vec![&song]
        } else {
            playlist.iter().collect()
        };
        // Every song stays; the search marks its matches and shows one.
        let found: Vec<Vec<usize>> = shown
            .iter()
            .map(|s| grid::found(&grid::song_grid(s, &gloss), &query))
            .collect();
        let total: usize = found.iter().map(Vec::len).sum();
        self.song.hits.set(total);
        let hit = self.song.hit.get().min(total.saturating_sub(1));
        self.song.hit.set(hit);
        let mut before = 0;
        let current_hit: Vec<Option<usize>> = found
            .iter()
            .map(|f| {
                let here = (hit >= before && hit < before + f.len()).then(|| f[hit - before]);
                before += f.len();
                here
            })
            .collect();
        let count = (total > 0).then(|| {
            div()
                .id(ids::FOUND_COUNT)
                .test_support()
                .text_size(text::LABEL.size)
                .text_color(k.text(TextStep::T500))
                .child(format!("{} of {total}", hit + 1))
        });
        let no_match = (!query.is_empty() && total == 0).then(|| {
            EmptyState::new(ids::NO_MATCH, format!("No slides match “{query}”"))
                .body("Try fewer words.")
                .compact()
        });
        let blocks: Vec<AnyElement> = if playlist.is_empty() {
            vec![self.render_grid(&song, false, &found[0], current_hit[0], next.as_ref(), cx)]
        } else {
            playlist
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let current = s.id == song.id;
                    let mark = self.band_mark(s.id.clone(), scroller.clone());
                    v_flex()
                        .relative()
                        .child(mark)
                        .when(i > 0, |d| d.mt_2().border_t_1().border_color(k.ink(0.085)))
                        .child(self.render_song_band(s, i + 1, current, cx))
                        .child(if current || current_hit[i].is_some() {
                            self.render_grid(
                                s,
                                !current,
                                &found[i],
                                current_hit[i],
                                next.as_ref(),
                                cx,
                            )
                        } else {
                            self.render_grid_in_view(s, &found[i], next.as_ref(), cx)
                        })
                        .into_any_element()
                })
                .collect()
        };
        // Live, view, song: space tells the groups apart.
        let live_group = h_flex()
            .flex_none()
            .gap_1()
            .child(back)
            .children(hotkeys)
            .children(done);
        let search = div().id(ids::SEARCH).test_support().min_w_0().child(
            Input::new(&self.song.search)
                .compact_size()
                .small()
                .cleanable(true)
                .prefix(Icon::new(KairoIcon::Search).size_3())
                .when_some(count, |i, c| i.suffix(c)),
        );
        let edit = self.model.clone();
        let song_group = h_flex()
            .flex_none()
            .gap_1()
            .child(self.render_transition(cx))
            .child(
                Button::new(super::ids::EDIT)
                    .outline()
                    .small()
                    .h_7()
                    .icon(Icon::new(KairoIcon::Edit2))
                    .when(!tight, |b| b.label("Edit"))
                    .accessibility_label("Edit")
                    .tooltip("Edit song")
                    .on_click(move |_, _, cx| edit.update(cx, |m, cx| m.edit(cx))),
            )
            .child(self.render_actions(&song, cx));
        let title = div().flex_1().min_w_0().child(header);
        let zoom = self.song.zoom.clone();
        let row = || h_flex().h(metrics::panel_header_height()).gap_3();
        let toolbar = v_flex().flex_none().px_3p5().map(|d| {
            if self.song.width.get() >= ONE_ROW_HEADER {
                d.child(
                    row()
                        .child(title)
                        .child(live_group)
                        .child(search.w_48())
                        .child(zoom)
                        .child(song_group),
                )
            } else {
                d.child(row().child(title).child(song_group)).child(
                    h_flex()
                        .gap_2()
                        .pb_2()
                        .child(live_group)
                        .child(search.flex_1())
                        .child(zoom),
                )
            }
        });
        let measured = self.song.width.clone();
        let view = cx.entity();
        v_flex()
            .id(ids::VIEW)
            .test_support()
            .track_focus(&self.song_focus)
            .on_key_down(cx.listener(Self::song_key))
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    // A click inside the quick-edit box must not blur it:
                    // the blur saves and closes the edit.
                    if !this.song_focus.contains_focused(window, cx) {
                        this.song_focus.focus(window, cx);
                    }
                }),
            )
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(toolbar)
            .children(error.map(|e| {
                div()
                    .id(ids::SEND_ERROR)
                    .test_support()
                    .role(Role::Alert)
                    .px_3p5()
                    .pb_2()
                    .text_size(text::XS.size)
                    .text_color(k.danger_text)
                    .child(e)
            }))
            .children(translate_error.map(|e| {
                div()
                    .id(super::ids::TRANSLATE_ERROR)
                    .test_support()
                    .role(Role::Alert)
                    .px_3p5()
                    .pb_2()
                    .text_size(text::XS.size)
                    .text_color(k.danger_text)
                    .child(e)
            }))
            .child(
                div()
                    .id("lyrics-song-scroll")
                    .track_scroll(&self.song.scroll)
                    .on_scroll(cx.listener(|this, _, window, cx| {
                        // The wheel takes over from a glide.
                        this.song.glide = None;
                        let weak = cx.entity().downgrade();
                        window.on_next_frame(move |_, cx| {
                            let _ = weak.update(cx, |this, cx| this.spy(cx));
                        });
                    }))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3p5()
                    .pb_4()
                    .child(
                        v_flex()
                            .relative()
                            .gap_4()
                            .child(
                                canvas(
                                    move |bounds, window, _| {
                                        let w = f32::from(bounds.size.width);
                                        if (measured.get() - w).abs() > 0.5 {
                                            measured.set(w);
                                            // Refreshing mid-draw is ignored, and a cached view would not redraw:
                                            // notify the view once this frame ends.
                                            window.on_next_frame(move |_, cx| {
                                                view.update(cx, |_, cx| cx.notify())
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .children(no_match)
                            .children(blocks)
                            .child(
                                div()
                                    .id(ids::HINT)
                                    .test_support()
                                    .pt_1()
                                    .text_center()
                                    .text_size(text::LABEL.size)
                                    .text_color(k.text(TextStep::T500))
                                    .child(hint),
                            ),
                    ),
            )
            .children(self.render_up_next(cx))
            .into_any_element()
    }

    /// What the operator can do next, one key each, while a lyric is up.
    fn render_up_next(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let k = *cx.kairo();
        let up = self.model.read(cx).up_next()?;
        // One line at any width: words shorten, keys stay, tooltips say it all.
        let button = |id: SharedString, key: Option<&str>, name: &str, words: String| {
            let spoken = match key {
                Some(key) => format!("{name} ({key})"),
                None => name.to_owned(),
            };
            Button::new(id)
                .ghost()
                .small()
                .h_7()
                .flex_shrink_1()
                .min_w_0()
                .accessibility_label(SharedString::from(spoken))
                .tooltip(if words.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name} · {words}")
                })
                .children(key.map(|key| key_cap(key.to_owned(), cx).flex_none()))
        };
        let word = |label: &str| {
            div()
                .min_w_0()
                .max_w_48()
                .truncate()
                .child(label.to_owned())
        };
        let go = |song: String, slide: usize| {
            let model = self.model.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                let song = song.clone();
                model.update(cx, |m, cx| {
                    m.set_slide_query(String::new(), cx);
                    m.push_slide(song, slide, cx)
                })
            }
        };
        let next: AnyElement = match up.next {
            Some(n) => button(ids::NEXT.into(), Some("→"), &n.label, n.words)
                .outline()
                .child(word(&n.label))
                .on_click(go(n.step.song, n.step.slide))
                .into_any_element(),
            None => div()
                .text_size(text::XS.size)
                .text_color(k.text(TextStep::T500))
                .child("End of song")
                .into_any_element(),
        };
        let again = up.again.map(|c| {
            button(ids::AGAIN.into(), c.key.as_deref(), &c.label, String::new())
                .child(word("Again"))
                .disabled(up.slide == c.slide)
                .on_click(go(up.song.clone(), c.slide))
        });
        let others: Vec<_> = up
            .others
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                button(
                    ids::choice(i).into(),
                    c.key.as_deref(),
                    &c.label,
                    String::new(),
                )
                .child(word(&c.label))
                .on_click(go(up.song.clone(), c.slide))
            })
            .collect();
        Some(
            h_flex()
                .id(ids::UP_NEXT)
                .test_support()
                .role(Role::Group)
                .aria_label("Up next")
                .flex_none()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .h(px(44.))
                .gap_1()
                .px_3p5()
                .border_t_1()
                .border_color(k.ink(0.085))
                .when(self.song.width.get() >= TIGHT_HEADER, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .mr_1()
                            .text_size(text::LABEL.size)
                            .text_color(k.text(TextStep::T500))
                            .child("Up next"),
                    )
                })
                .child(next)
                .children(again)
                .children(others)
                .into_any_element(),
        )
    }
}

/// A section's colour as a small square beside its words.
pub(crate) fn section_swatch(kind: LyricsSectionType) -> impl IntoElement {
    div()
        .flex_none()
        .size_2()
        .rounded(px(2.))
        .bg(section_color(rows::section_kind(kind)))
}

/// Right-click on a slide (`SlideContextMenu`).
fn slide_menu(
    menu: PopupMenu,
    model: &Entity<Lyrics>,
    page: &Entity<LyricsWorkspace>,
    slide: usize,
    section: usize,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let m = model.read(cx);
    let targets = m.menu_slides(slide);
    let many = targets.len() > 1;
    let song = m.selected_song();
    let hotkey = song
        .and_then(|s| s.sections.get(section))
        .and_then(|s| s.hotkey.clone());
    let used: Vec<String> = song
        .map(|s| {
            s.sections
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != section)
                .filter_map(|(_, s)| s.hotkey.clone())
                .collect()
        })
        .unwrap_or_default();
    let song_id = m.selected_id().map(str::to_owned).unwrap_or_default();
    let k = *cx.kairo();
    let (live, quick, copy, select) = (model.clone(), model.clone(), model.clone(), model.clone());
    let edit = model.clone();
    let (group_model, key_model) = (model.clone(), model.clone());
    let delete_page = page.clone();
    let group_targets = targets.clone();
    let delete_targets = targets.clone();
    let mut menu = menu.item(PopupMenuItem::new("Go live").on_click(move |_, _, cx| {
        let song = song_id.clone();
        live.update(cx, |m, cx| m.push_slide(song, slide, cx))
    }));
    if !many {
        menu = menu.item(
            PopupMenuItem::new("Quick edit")
                .on_click(move |_, _, cx| quick.update(cx, |m, cx| m.start_quick_edit(slide, cx))),
        );
    }
    menu.item(
        PopupMenuItem::new("Edit song…")
            .on_click(move |_, _, cx| edit.update(cx, |m, cx| m.edit(cx))),
    )
    .separator()
    .submenu(
        if many {
            format!("Group {} slides", targets.len())
        } else {
            "Group".into()
        },
        window,
        cx,
        move |mut menu, _, _| {
            for choice in grid::label_choices() {
                let (m, t, c) = (group_model.clone(), group_targets.clone(), choice.clone());
                let swatch = section_color(rows::section_kind(choice.kind));
                let label = choice.label.clone();
                menu = menu.item(
                    PopupMenuItem::element(move |_, _| {
                        h_flex()
                            .gap_2()
                            .child(div().size_3p5().rounded(radius::sm()).bg(swatch))
                            .child(label.clone())
                    })
                    .on_click(move |_, _, cx| {
                        m.update(cx, |m, cx| m.label_slides(t.clone(), c.clone(), cx))
                    }),
                );
            }
            menu
        },
    )
    .submenu(
        match &hotkey {
            Some(key) => format!("Hotkey ({key})"),
            None => "Hotkey".into(),
        },
        window,
        cx,
        move |mut menu, _, _| {
            menu = menu
                .label("Press the key in the song view to put this section live.")
                .scrollable(true)
                .max_h(px(320.));
            for key in grid::HOTKEYS.chars().map(String::from) {
                let m = key_model.clone();
                let elsewhere = used.contains(&key);
                let current = hotkey.as_deref() == Some(key.as_str());
                let shown = if current {
                    format!("{key}  ✓")
                } else if elsewhere {
                    format!("{key}  (moves here)")
                } else {
                    key.clone()
                };
                menu = menu.item(PopupMenuItem::new(shown).on_click(move |_, _, cx| {
                    m.update(cx, |m, cx| m.set_hotkey(section, Some(key.clone()), cx))
                }));
            }
            if hotkey.is_some() {
                let m = key_model.clone();
                menu = menu
                    .separator()
                    .item(
                        PopupMenuItem::new("Remove hotkey").on_click(move |_, _, cx| {
                            m.update(cx, |m, cx| m.set_hotkey(section, None, cx))
                        }),
                    );
            }
            menu
        },
    )
    .separator()
    .item(PopupMenuItem::new("Copy text").on_click(move |_, _, cx| {
        if let Some(text) = copy.read(cx).slide_text(slide) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }))
    .item(PopupMenuItem::new("Select").on_click(move |_, _, cx| {
        select.update(cx, |m, cx| m.pick_slide(slide, PickGesture::Toggle, cx))
    }))
    .separator()
    .item(
        PopupMenuItem::element(move |_, _| {
            div().text_color(k.danger_text).child(if many {
                format!("Delete {} slides", delete_targets.len())
            } else {
                "Delete slide".into()
            })
        })
        .on_click(move |_, window, cx| {
            let t = targets.clone();
            delete_page.update(cx, |p, cx| p.delete_slides(t, window, cx))
        }),
    )
}

/// Whether a card is one the search found, and the one it shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    No,
    Match,
    Current,
}

/// How long a scroll glides, in seconds.
const GLIDE_SECS: f32 = 0.35;

/// What a canvas needs to start a glide: the scroll, and the view that
/// runs the glide once this frame is drawn.
#[derive(Clone)]
struct Scroller {
    scroll: ScrollHandle,
    view: WeakEntity<LyricsWorkspace>,
}

/// Where a glide ends: an offset, or the top of a playlist song, read again
/// on every step as the grid may still be settling.
#[derive(Clone)]
enum Aim {
    Offset(Pixels),
    Song(String),
}

/// Asks the view to glide the scroll after this frame.
fn glide_to(c: &Scroller, aim: Aim, window: &mut Window) {
    let view = c.view.clone();
    window.on_next_frame(move |_, cx| {
        let _ = view.update(cx, |this, cx| this.glide(aim, cx));
    });
}

/// Brings a card the search shows into view, centred, when it is not in
/// full view already.
fn reveal_in(c: &Scroller, card: Bounds<Pixels>, window: &mut Window) {
    let view = c.scroll.bounds();
    let top = card.top() - view.top();
    if top >= px(0.) && top + card.size.height <= view.size.height {
        return;
    }
    let centre = ((view.size.height - card.size.height) / 2.).max(px(0.));
    glide_to(c, Aim::Offset(c.scroll.offset().y - (top - centre)), window);
}

impl LyricsWorkspace {
    fn scroller(&self, cx: &mut Context<Self>) -> Scroller {
        Scroller {
            scroll: self.song.scroll.clone(),
            view: cx.entity().downgrade(),
        }
    }

    /// Glides the scroll to an offset, easing out, or moves at once with
    /// reduced motion; then lets the list follow. A newer glide or the wheel
    /// stops this one where it is.
    fn glide(&mut self, aim: Aim, cx: &mut Context<Self>) {
        let scroll = self.song.scroll.clone();
        let Some(to) = self.aim(&aim) else {
            return;
        };
        let from = scroll.offset().y;
        self.song.glide = None;
        if (from - to).abs() < px(0.5) {
            return;
        }
        if cx.reduced_motion() {
            scroll.set_offset(point(scroll.offset().x, to));
            cx.notify();
            self.spy(cx);
            return;
        }
        let start = Instant::now();
        self.song.glide = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let done = this
                    .update(cx, |this, cx| {
                        let t = (start.elapsed().as_secs_f32() / GLIDE_SECS).min(1.);
                        let to = this.aim(&aim).unwrap_or(to);
                        let eased = 1. - (1. - t).powi(3);
                        let y = from + (to - from) * eased;
                        scroll.set_offset(point(scroll.offset().x, y));
                        cx.notify();
                        if t >= 1. {
                            this.spy(cx);
                        }
                        t >= 1.
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        }));
    }

    /// The offset a glide aims at, kept within the scroll.
    fn aim(&self, aim: &Aim) -> Option<Pixels> {
        let to = match aim {
            Aim::Offset(to) => *to,
            Aim::Song(id) => {
                let bands = self.song.bands.borrow();
                -px(bands.iter().find(|(b, _)| b == id)?.1)
            }
        };
        Some(to.clamp(-self.song.scroll.max_offset().y, px(0.)))
    }

    /// Notes where a playlist song starts, and brings it to the top when it
    /// was just chosen in the list.
    fn band_mark(&self, id: String, scroller: Scroller) -> impl IntoElement {
        let (bands, band) = (self.song.bands.clone(), self.song.band.clone());
        canvas(
            move |bounds, window, _| {
                let s = &scroller.scroll;
                let top = bounds.top() - s.bounds().top() - s.offset().y;
                bands.borrow_mut().push((id.clone(), f32::from(top)));
                if band.borrow().as_deref() == Some(id.as_str()) {
                    band.borrow_mut().take();
                    glide_to(&scroller, Aim::Song(id.clone()), window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// Opens the playlist song at the top of the view, so the list follows
    /// the scroll. Leaves the song alone while slides are picked or edited.
    fn spy(&mut self, cx: &mut Context<Self>) {
        let bands = self.song.bands.borrow().clone();
        if bands.len() < 2 {
            return;
        }
        let scroll = &self.song.scroll;
        let down = -f32::from(scroll.offset().y);
        let at_end = down >= f32::from(scroll.max_offset().y) - 1.;
        let probe = down + 48.;
        let Some(id) = (if at_end {
            bands.last().map(|(id, _)| id.clone())
        } else {
            bands
                .iter()
                .rfind(|(_, top)| *top <= probe)
                .or(bands.first())
                .map(|(id, _)| id.clone())
        }) else {
            return;
        };
        let m = self.model.read(cx);
        let busy = m.selecting()
            || !m.slide_picks().is_empty()
            || m.quick_edit().is_some()
            || m.paint().is_some();
        if busy || m.selected_id() == Some(id.as_str()) {
            return;
        }
        *self.song.spied.borrow_mut() = Some(id.clone());
        self.model.update(cx, |m, cx| m.select_song(id, cx));
    }
}
