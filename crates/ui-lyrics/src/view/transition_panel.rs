//! How slides change, screen by screen: a row for each, with a small screen
//! playing its transition, and the length they share.

use std::time::Duration;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::popover::PopoverState;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Div, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use kairo_domain::program::TransitionKind;
use kairo_ui_kit::KairoThemeExt;
use kairo_ui_kit::components::PopoverTriggerExt;
use kairo_ui_kit::tokens::{TextStep, radius, text};

use super::song_view::ids;
use crate::model::{Lyrics, LyricsEvent};

/// How long a preview rests on a line before changing to the next.
const REST_MS: f64 = 1500.;
/// The preview's height, and the space between lines of a lyric scroll.
const HEIGHT: f32 = 50.;
const LINE: f32 = 14.;
const SAMPLE: [&str; 4] = [
    "Amazing grace",
    "How sweet the sound",
    "That saved a soul",
    "Like me",
];

/// A line of a preview: which, how far below the middle, opacity, size.
type Line = (usize, f32, f32, f32);

/// What a preview shows `p` of the way from line `was` to the one after it,
/// as the output engine changes them.
fn frame(kind: TransitionKind, was: usize, p: f32) -> Vec<Line> {
    let mix = |from: f32, to: f32, t: f32| from + (to - from) * t;
    let e = p * p * (3. - 2. * p);
    let now = was + 1;
    match kind {
        TransitionKind::Cut => vec![(now, 0., 1., 1.)],
        TransitionKind::Fade => vec![(was, 0., 1. - p, 1.), (now, 0., p, 1.)],
        TransitionKind::Ease => vec![(was, 0., 1. - e, 1.), (now, mix(8., 0., e), e, 1.)],
        TransitionKind::Slide => vec![
            (was, mix(0., -20., e), 1. - e, 1.),
            (now, mix(20., 0., e), e, 1.),
        ],
        TransitionKind::Zoom => vec![
            (was, 0., 1. - e, mix(1., 1.2, e)),
            (now, 0., e, mix(0.8, 1., e)),
        ],
        TransitionKind::Scroll => {
            let y = |row: f32| (row - e) * LINE;
            vec![
                // Gone by half way; its successor starts there.
                (was + 3, y(-1.), 0.45 * (1. - 2. * e).max(0.), 1.),
                (was, y(0.), mix(1., 0.45, e), 1.),
                (now, y(1.), mix(0.45, 1., e), 1.),
                (was + 2, y(2.), 0.45 * (2. * e - 1.).max(0.), 1.),
            ]
        }
    }
}

/// A small screen playing `kind` over four lines, or resting on one with
/// reduced motion.
fn preview(
    id: String,
    kind: TransitionKind,
    ms: f64,
    lines: [SharedString; 4],
    cx: &App,
) -> AnyElement {
    let k = *cx.kairo();
    let white = k.white;
    let draw = move |screen: Div, was: usize, p: f32| {
        let shown = frame(kind, was, p).into_iter().filter(|l| l.2 > 0.);
        screen.children(shown.map(|(line, y, opacity, scale)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px((HEIGHT - LINE) / 2. + y))
                .h(px(LINE))
                .line_height(px(LINE))
                .px_1()
                .truncate()
                .text_center()
                .text_size(px(7. * scale))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(white)
                .opacity(opacity)
                .child(lines[line % lines.len()].clone())
        }))
    };
    let screen = div()
        .relative()
        .flex_none()
        .w(px(88.))
        .h(px(HEIGHT))
        .overflow_hidden()
        .rounded(radius::base())
        .bg(gpui_kit::black());
    if cx.reduced_motion() {
        return draw(screen, 3, 1.).into_any_element();
    }
    let step = REST_MS + ms;
    let cycle = Animation::new(Duration::from_millis((step * 4.) as u64));
    screen
        .with_animation(
            SharedString::from(format!("{id}-preview-{}-{ms}", kind.as_str())),
            // In step with one another, so screens can be compared.
            cycle.repeat_synced(),
            move |screen, t| {
                let at = f64::from(t) * 4.;
                let p = (at.fract() * step / ms).min(1.) as f32;
                draw(screen, at as usize, p)
            },
        )
        .into_any_element()
}

/// The first lines of the open song, or sample ones.
fn lines(m: &Lyrics) -> [SharedString; 4] {
    let song = m.selected_song();
    let lines: Vec<SharedString> = song
        .iter()
        .flat_map(|s| &s.sections)
        .flat_map(|s| &s.lines)
        .filter(|l| !l.trim().is_empty())
        .take(4)
        .map(|l| l.clone().into())
        .collect();
    lines.try_into().unwrap_or(SAMPLE.map(Into::into))
}

/// One screen: its preview, its name and the menu that sets its transition.
fn row(
    id: String,
    name: &str,
    off: bool,
    kind: TransitionKind,
    preview: AnyElement,
    choose: impl Fn(TransitionKind, &mut App) + Clone + 'static,
    cx: &App,
) -> AnyElement {
    h_flex()
        .items_center()
        .gap_3()
        .child(preview)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(text::SM.size)
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.to_owned()),
                )
                .when(off, |d| {
                    d.child(
                        div()
                            .text_size(text::XS.size)
                            .text_color(cx.kairo().text(TextStep::T500))
                            .child("Off"),
                    )
                }),
        )
        .child(
            Button::new(SharedString::from(id))
                .cursor_pointer()
                .outline()
                .small()
                .label(kind.label())
                .accessibility_label(format!("{name}: {}", kind.label()))
                .dropdown_caret(true)
                .popover_trigger()
                .dropdown_menu(move |menu, _, _| {
                    TransitionKind::ALL.iter().fold(menu, |menu, &next| {
                        let choose = choose.clone();
                        menu.item(
                            PopupMenuItem::new(next.label())
                                .checked(next == kind)
                                .on_click(move |_, _, cx| choose(next, cx)),
                        )
                    })
                }),
        )
        .into_any_element()
}

pub(super) fn render(
    model: &Entity<Lyrics>,
    length: &Entity<SliderState>,
    popover: Entity<PopoverState>,
    cx: &App,
) -> AnyElement {
    let m = model.read(cx);
    let ms = m.transition().duration_ms;
    let lines = lines(m);
    let lone = m.screens().len() < 2;
    let mut kinds = Vec::new();
    let rows: Vec<AnyElement> = if lone {
        // Nothing to tell apart, so the choice is for every screen to come.
        let screen = m.screens().first();
        let kind = screen.map_or(m.transition().kind, |s| m.transition_on(s));
        kinds.push(kind);
        let model = model.clone();
        let id = ids::TRANSITION_ALL.to_owned();
        vec![row(
            id.clone(),
            screen.map_or("Every screen", |s| &s.name),
            screen.is_some_and(|s| !s.on),
            kind,
            preview(id, kind, ms, lines, cx),
            move |kind, cx| model.update(cx, |m, cx| m.use_one_transition(kind, cx)),
            cx,
        )]
    } else {
        let screens = m.screens().iter();
        screens
            .map(|screen| {
                let kind = m.transition_on(screen);
                kinds.push(kind);
                let (model, output) = (model.clone(), screen.id.clone());
                let id = ids::screen_transition(&screen.id);
                row(
                    id.clone(),
                    &screen.name,
                    !screen.on,
                    kind,
                    preview(id, kind, ms, lines.clone(), cx),
                    move |kind, cx| {
                        model.update(cx, |m, cx| {
                            m.set_screen_transition(output.clone(), kind, cx)
                        })
                    },
                    cx,
                )
            })
            .collect()
    };
    let timed = kinds.iter().any(|kind| *kind != TransitionKind::Cut);
    v_flex()
        .w(px(376.))
        .gap_4()
        .p_1()
        .child(
            v_flex()
                .id("lyrics-transition-screens")
                .gap_3()
                .max_h(px(310.))
                .overflow_y_scroll()
                .children(rows),
        )
        .when(timed, |panel| {
            let seconds = length.read(cx).value().start() / 1000.;
            panel.child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .text_size(text::SM.size)
                    .child("Length")
                    .child(
                        div()
                            .id(ids::TRANSITION_LENGTH)
                            .test_support()
                            .flex_1()
                            .child(Slider::new(length).accessibility_label("Transition length")),
                    )
                    .child(
                        div()
                            .w(px(44.))
                            .text_right()
                            .text_color(cx.kairo().text(TextStep::T400))
                            .child(format!("{seconds} s")),
                    ),
            )
        })
        .when(lone, |panel| {
            let model = model.clone();
            panel.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(text::XS.size)
                            .text_color(cx.kairo().text(TextStep::T500))
                            .child("Each screen can have its own transition."),
                    )
                    .child(
                        Button::new(ids::TRANSITION_SCREENS)
                            .cursor_pointer()
                            .outline()
                            .small()
                            .label("Add screen…")
                            .on_click(move |_, window, cx| {
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                                model.update(cx, |_, cx| cx.emit(LyricsEvent::OpenScreens))
                            }),
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preview_ends_where_its_next_change_starts() {
        for &kind in TransitionKind::ALL {
            let seen = |was, p| {
                let mut lines = frame(kind, was, p);
                lines.retain(|l| l.2 > 0.);
                lines.iter_mut().for_each(|l| l.0 %= 4);
                lines.sort_by_key(|l| l.0);
                lines
            };
            if kind != TransitionKind::Cut {
                assert_eq!(seen(0, 1.), seen(1, 0.), "{kind:?}");
            }
            for step in 0..=20 {
                assert!(seen(0, step as f32 / 20.).len() <= 3, "{kind:?}");
            }
        }
    }
}
