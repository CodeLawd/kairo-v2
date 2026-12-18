//! The keyframe animations in `index.css`, `onboarding.css` and
//! `tailwind.config.js`, as data.
//!
//! Each [`Keyframes`] keeps the CSS name, duration, timing function and
//! stops. [`Keyframes::sample`] gives the frame at any time; [`animate`]
//! applies opacity and translation to an element. GPUI elements have no
//! general `transform`, `filter` or `background-position`, so scale, blur,
//! brightness and gradient sweeps are exposed in the [`Frame`] for elements
//! that can use them (SVG transforms, sized boxes) and are otherwise left
//! out. DECISIONS.md lists those. With reduced motion, [`animate`] renders
//! the final frame and nothing moves.

use crate::theme::KairoThemeExt;
use gpui_kit::base::Easing;
use gpui_kit::{
    Animation, AnimationExt, App, ElementId, IntoElement, SpringConfig, Styled, px, relative,
};
use std::time::Duration;

/// One keyframe's values. Defaults are the element at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// `opacity`.
    pub opacity: f32,
    /// `translateX` in pixels.
    pub x: f32,
    /// `translateY` in pixels.
    pub y: f32,
    /// `translateX` as a fraction of the element's width (`100%` is 1).
    pub x_fraction: f32,
    /// `translateY` as a fraction of the element's height.
    pub y_fraction: f32,
    /// `scale`.
    pub scale: f32,
    /// `scaleX`.
    pub scale_x: f32,
    /// `scaleY`.
    pub scale_y: f32,
    /// `rotate` in degrees.
    pub rotate: f32,
    /// `filter: blur()` in pixels.
    pub blur: f32,
    /// `filter: brightness()`.
    pub brightness: f32,
    /// `height` as a fraction (the listening bars).
    pub height: f32,
    /// `background-position` x as a fraction (glint, boot shimmer, drift).
    pub background_x: f32,
}

/// The element at rest.
pub const REST: Frame = Frame {
    opacity: 1.0,
    x: 0.0,
    y: 0.0,
    x_fraction: 0.0,
    y_fraction: 0.0,
    scale: 1.0,
    scale_x: 1.0,
    scale_y: 1.0,
    rotate: 0.0,
    blur: 0.0,
    brightness: 1.0,
    height: 1.0,
    background_x: 0.0,
};

const fn rest() -> Frame {
    REST
}

impl Frame {
    fn lerp(self, other: Frame, t: f32) -> Frame {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Frame {
            opacity: l(self.opacity, other.opacity),
            x: l(self.x, other.x),
            y: l(self.y, other.y),
            x_fraction: l(self.x_fraction, other.x_fraction),
            y_fraction: l(self.y_fraction, other.y_fraction),
            scale: l(self.scale, other.scale),
            scale_x: l(self.scale_x, other.scale_x),
            scale_y: l(self.scale_y, other.scale_y),
            rotate: l(self.rotate, other.rotate),
            blur: l(self.blur, other.blur),
            brightness: l(self.brightness, other.brightness),
            height: l(self.height, other.height),
            background_x: l(self.background_x, other.background_x),
        }
    }
}

/// Short interactions and sliding panels.
pub const POPUP_MS: u64 = 150;
/// Dialog and scrim opening duration.
pub const DIALOG_MS: u64 = 220;
/// Cubic deceleration, with linear time and no overshoot.
pub const SETTLE: Timing = Timing::Bezier(1.0 / 3.0, 1.0, 2.0 / 3.0, 1.0);

/// A CSS timing function.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Timing {
    /// `linear`.
    Linear,
    /// `ease-out`.
    EaseOut,
    /// `ease-in-out`.
    EaseInOut,
    /// `cubic-bezier(x1, y1, x2, y2)`.
    Bezier(f32, f32, f32, f32),
    /// `steps(1)` (end).
    Step,
}

/// `cubic-bezier(.16, 1, .3, 1)`: the shared `--ease` and `ease-out-expo`.
pub const OUT_EXPO: Timing = Timing::Bezier(0.16, 1.0, 0.3, 1.0);

impl Timing {
    pub(crate) fn easing(self) -> Easing {
        match self {
            Timing::Linear => Easing::Linear,
            Timing::EaseOut => Easing::EaseOut,
            Timing::EaseInOut => Easing::EaseInOut,
            Timing::Bezier(x1, y1, x2, y2) => {
                Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or(Easing::Linear)
            }
            Timing::Step => Easing::Linear,
        }
    }

    /// Eased progress for linear progress `t` in `0..=1`.
    pub fn sample(self, t: f32) -> f32 {
        match self {
            Timing::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            _ => self.easing().sample(t.clamp(0.0, 1.0)),
        }
    }
}

/// One `@keyframes` rule with the timing its class uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframes {
    /// The CSS name.
    pub name: &'static str,
    /// Duration of one cycle.
    pub duration_ms: u64,
    /// The timing function, applied per interval as CSS does.
    pub timing: Timing,
    /// Whether it loops (`infinite`).
    pub repeat: bool,
    /// Whether it plays forwards then backwards (`alternate`).
    pub alternate: bool,
    /// Offsets in `0..=1` with their frames, ascending, first at 0 and last
    /// at 1.
    pub stops: &'static [(f32, Frame)],
}

impl Keyframes {
    /// The frame at linear progress `t` through one cycle.
    pub fn sample(&self, t: f32) -> Frame {
        let t = t.clamp(0.0, 1.0);
        let stops = self.stops;
        let Some(last) = stops.last() else {
            return REST;
        };
        if t >= last.0 {
            return last.1;
        }
        for pair in stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t >= a.0 && t <= b.0 {
                let span = (b.0 - a.0).max(f32::EPSILON);
                let local = self.timing.sample((t - a.0) / span);
                return a.1.lerp(b.1, local);
            }
        }
        stops[0].1
    }

    /// The final frame (what reduced motion shows).
    pub fn end(&self) -> Frame {
        self.stops.last().map_or(REST, |s| s.1)
    }

    /// The GPUI animation for one cycle (or a loop).
    pub fn animation(&self) -> Animation {
        let animation = Animation::new(Duration::from_millis(self.duration_ms));
        if self.repeat {
            animation.repeat()
        } else {
            animation
        }
    }
}

macro_rules! f {
    ($($field:ident: $value:expr),* $(,)?) => {
        Frame { $($field: $value,)* ..rest() }
    };
}

// ── index.css ────────────────────────────────────────────────────────────

/// A detected verse drops into place.
pub const DETECT_CARD_IN: Keyframes = Keyframes {
    name: "detect-card-in",
    duration_ms: 350,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: -8.0, scale: 0.97)), (1.0, REST)],
};
/// A detected verse's state swaps in softly.
pub const DETECT_STATE_IN: Keyframes = Keyframes {
    name: "detect-state-in",
    duration_ms: 300,
    timing: Timing::EaseOut,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 2.0)), (1.0, REST)],
};
/// The transcript waiting for speech: four bars breathing in turn.
pub const LISTENING: Keyframes = Keyframes {
    name: "listening",
    duration_ms: 1100,
    timing: Timing::EaseInOut,
    repeat: true,
    alternate: false,
    stops: &[
        (0.0, f!(height: 0.3)),
        (0.5, f!(height: 1.0)),
        (1.0, f!(height: 0.3)),
    ],
};
/// The launch mark.
pub const SPLASH_MARK_IN: Keyframes = Keyframes {
    name: "splash-mark-in",
    duration_ms: 600,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, scale: 0.9)), (1.0, REST)],
};
/// The launch copy (0.12s delay in its class).
pub const SPLASH_COPY_IN: Keyframes = Keyframes {
    name: "splash-copy-in",
    duration_ms: 500,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 6.0)), (1.0, REST)],
};
/// A launch step.
pub const SPLASH_STEP_IN: Keyframes = Keyframes {
    name: "splash-step-in",
    duration_ms: 280,
    timing: Timing::EaseOut,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 3.0)), (1.0, REST)],
};
/// The caustic drifting across the launch glass.
pub const SPLASH_GLASS_DRIFT: Keyframes = Keyframes {
    name: "splash-glass-drift",
    duration_ms: 3200,
    timing: Timing::EaseInOut,
    repeat: true,
    alternate: true,
    stops: &[
        (0.0, f!(background_x: 0.0)),
        (0.5, f!(background_x: 0.6)),
        (1.0, f!(background_x: 1.0)),
    ],
};
/// "Booting up": a light band running through muted text.
pub const SPLASH_BOOT: Keyframes = Keyframes {
    name: "splash-boot",
    duration_ms: 1400,
    timing: Timing::Linear,
    repeat: true,
    alternate: false,
    stops: &[(0.0, f!(background_x: 1.0)), (1.0, f!(background_x: 0.0))],
};
/// The audience-message ticker (`overlay.html`). Its duration depends on
/// the message: use [`ticker_duration`].
pub const PA_TICKER: Keyframes = Keyframes {
    name: "pa-ticker",
    duration_ms: 8_000,
    timing: Timing::Linear,
    repeat: true,
    alternate: false,
    stops: &[(0.0, REST), (1.0, f!(x_fraction: -1.0))],
};

// ── tailwind.config.js ───────────────────────────────────────────────────

/// `animate-fade-in`.
pub const FADE_IN: Keyframes = Keyframes {
    name: "fadeIn",
    duration_ms: DIALOG_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0)), (1.0, REST)],
};
/// `animate-slide-in`.
pub const SLIDE_IN: Keyframes = Keyframes {
    name: "slideIn",
    duration_ms: POPUP_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, x: -6.0)), (1.0, REST)],
};
/// `animate-spring-in`: menus and the row context menu.
pub const SPRING_IN: Keyframes = Keyframes {
    name: "springIn",
    duration_ms: POPUP_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, scale: 0.98, y: 4.0)), (1.0, REST)],
};
/// `animate-caret-blink`: the fake caret in the code boxes.
pub const CARET_BLINK: Keyframes = Keyframes {
    name: "caretBlink",
    duration_ms: 1250,
    timing: Timing::EaseOut,
    repeat: true,
    alternate: false,
    stops: &[
        (0.0, REST),
        (0.2, f!(opacity: 0.0)),
        (0.5, f!(opacity: 0.0)),
        (0.7, REST),
        (1.0, REST),
    ],
};

// ── onboarding.css ───────────────────────────────────────────────────────

/// `ob-fade`: the scrim and coach root.
pub const OB_FADE: Keyframes = Keyframes {
    name: "ob-fade",
    duration_ms: DIALOG_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0)), (1.0, REST)],
};
/// `ob-dialog`: the dialog scales in.
pub const OB_DIALOG: Keyframes = Keyframes {
    name: "ob-dialog",
    duration_ms: DIALOG_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 4.0, scale: 0.95)), (1.0, REST)],
};
/// `ob-in`: a slide enters in the direction of travel (28px, `--dir` 1).
/// Use [`ob_in_frame`] for the other direction or distance.
pub const OB_IN: Keyframes = Keyframes {
    name: "ob-in",
    duration_ms: 600,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, x: 28.0)), (1.0, REST)],
};
/// `ob-out`: the leaving slide.
pub const OB_OUT: Keyframes = Keyframes {
    name: "ob-out",
    duration_ms: 300,
    timing: Timing::Bezier(0.4, 0.0, 1.0, 1.0),
    repeat: false,
    alternate: false,
    stops: &[(0.0, REST), (1.0, f!(opacity: 0.0, x: -40.0))],
};
/// `ob-rise`.
pub const OB_RISE: Keyframes = Keyframes {
    name: "ob-rise",
    duration_ms: 500,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 10.0)), (1.0, REST)],
};
/// `ob-pop`.
pub const OB_POP: Keyframes = Keyframes {
    name: "ob-pop",
    duration_ms: 450,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, scale: 0.9)), (1.0, REST)],
};
/// `ob-line`: callout lines draw in.
pub const OB_LINE: Keyframes = Keyframes {
    name: "ob-line",
    duration_ms: 500,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(scale_y: 0.0)), (1.0, REST)],
};
/// `ob-fill`: the progress bar fills.
pub const OB_FILL: Keyframes = Keyframes {
    name: "ob-fill",
    duration_ms: 800,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(scale_x: 0.0)), (1.0, REST)],
};
/// `ob-select`: a choice's fill arrives (the fill is the element's own).
pub const OB_SELECT: Keyframes = Keyframes {
    name: "ob-select",
    duration_ms: 400,
    timing: Timing::EaseOut,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0)), (1.0, REST)],
};
/// `ob-blink`: the typing caret.
pub const OB_BLINK: Keyframes = Keyframes {
    name: "ob-blink",
    duration_ms: 1000,
    timing: Timing::Step,
    repeat: true,
    alternate: false,
    stops: &[(0.0, REST), (0.5, f!(opacity: 0.0)), (1.0, REST)],
};
/// `ob-shake`: an error shakes once.
pub const OB_SHAKE: Keyframes = Keyframes {
    name: "ob-shake",
    duration_ms: 350,
    timing: Timing::EaseInOut,
    repeat: false,
    alternate: false,
    stops: &[
        (0.0, REST),
        (0.25, f!(x: -4.0)),
        (0.75, f!(x: 4.0)),
        (1.0, REST),
    ],
};
/// `ob-focus`: the welcome mark comes into focus.
pub const OB_FOCUS: Keyframes = Keyframes {
    name: "ob-focus",
    duration_ms: 1100,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[
        (0.0, f!(opacity: 0.0, scale: 0.88, blur: 12.0)),
        (1.0, REST),
    ],
};
/// `ob-glint`: one glint of light crosses the mark (0.75s delay).
pub const OB_GLINT: Keyframes = Keyframes {
    name: "ob-glint",
    duration_ms: 1100,
    timing: Timing::Bezier(0.45, 0.0, 0.2, 1.0),
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(background_x: 1.0)), (1.0, f!(background_x: 0.0))],
};
/// `ob-letter-in`: "Welcome to Kairo" rises in letter by letter.
pub const OB_LETTER_IN: Keyframes = Keyframes {
    name: "ob-letter-in",
    duration_ms: 900,
    timing: OUT_EXPO,
    repeat: false,
    alternate: false,
    stops: &[
        (
            0.0,
            f!(opacity: 0.0, y_fraction: 1.05, rotate: 6.0, blur: 4.0),
        ),
        (1.0, REST),
    ],
};
/// `ob-letter-wave`: the letters brighten in a wave.
pub const OB_LETTER_WAVE: Keyframes = Keyframes {
    name: "ob-letter-wave",
    duration_ms: 600,
    timing: Timing::EaseInOut,
    repeat: false,
    alternate: false,
    stops: &[
        (0.0, REST),
        (0.5, f!(brightness: 1.45, y_fraction: -0.05)),
        (1.0, REST),
    ],
};

/// A modal or palette entering: fades in while rising a few pixels.
pub const MODAL_ENTER: Keyframes = Keyframes {
    name: "modal-enter",
    duration_ms: DIALOG_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, y: 4.0)), (1.0, REST)],
};
/// A modal or palette leaving: fades out while settling slightly.
pub const MODAL_EXIT: Keyframes = Keyframes {
    name: "modal-exit",
    duration_ms: EXIT_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, REST), (1.0, f!(opacity: 0.0, y: 2.0))],
};
/// A side flyout (such as a preview pane) sliding out from the main panel.
pub const FLYOUT_IN: Keyframes = Keyframes {
    name: "flyout-in",
    duration_ms: POPUP_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, x: -6.0)), (1.0, REST)],
};
/// A gentle breathing pulse for loading skeletons and pending indicators.
pub const PULSE: Keyframes = Keyframes {
    name: "pulse",
    duration_ms: 1100,
    timing: Timing::EaseInOut,
    repeat: true,
    alternate: false,
    stops: &[
        (0.0, f!(opacity: 0.45)),
        (0.5, REST),
        (1.0, f!(opacity: 0.45)),
    ],
};
/// Inline controls sliding gently into place on the active row.
pub const ACTION_IN: Keyframes = Keyframes {
    name: "action-in",
    duration_ms: POPUP_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0, x: 6.0)), (1.0, REST)],
};
/// Backdrop scrim fade in.
pub const SCRIM_IN: Keyframes = Keyframes {
    name: "scrim-in",
    duration_ms: DIALOG_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, f!(opacity: 0.0)), (1.0, REST)],
};
/// Backdrop scrim fade out.
pub const SCRIM_OUT: Keyframes = Keyframes {
    name: "scrim-out",
    duration_ms: EXIT_MS,
    timing: SETTLE,
    repeat: false,
    alternate: false,
    stops: &[(0.0, REST), (1.0, f!(opacity: 0.0))],
};

/// Every keyframe rule, for the gallery and tests.
pub const ALL: &[Keyframes] = &[
    DETECT_CARD_IN,
    DETECT_STATE_IN,
    LISTENING,
    SPLASH_MARK_IN,
    SPLASH_COPY_IN,
    SPLASH_STEP_IN,
    SPLASH_GLASS_DRIFT,
    SPLASH_BOOT,
    PA_TICKER,
    FADE_IN,
    SLIDE_IN,
    SPRING_IN,
    CARET_BLINK,
    OB_FADE,
    OB_DIALOG,
    OB_IN,
    OB_OUT,
    OB_RISE,
    OB_POP,
    OB_LINE,
    OB_FILL,
    OB_SELECT,
    OB_BLINK,
    OB_SHAKE,
    OB_FOCUS,
    OB_GLINT,
    OB_LETTER_IN,
    OB_LETTER_WAVE,
    MODAL_ENTER,
    MODAL_EXIT,
    FLYOUT_IN,
    PULSE,
    ACTION_IN,
    SCRIM_IN,
    SCRIM_OUT,
];

/// The ticker's cycle for a message (`program.ts`: at least 8 s, else
/// 0.22 s per character, rounded).
pub fn ticker_duration(message: &str) -> Duration {
    let chars = message.chars().count() as f64;
    Duration::from_secs((chars * 0.22).round().max(8.0) as u64)
}

/// The `ob-in` start frame for a direction (`--dir`, 1 or -1) and distance.
pub fn ob_in_frame(direction: f32, distance: f32) -> Frame {
    f!(opacity: 0.0, x: direction.signum() * distance)
}

/// The stagger delay for the `i`th item (`--base + --i * 55ms`; `ob-pop`
/// uses 60ms).
pub fn stagger(base_ms: u64, index: u64, step_ms: u64) -> Duration {
    Duration::from_millis(base_ms + index * step_ms)
}

/// Plays `keyframes` on `element`, applying opacity and pixel translation.
/// With reduced motion the element is drawn at its final frame.
pub fn animate<E>(
    element: E,
    id: impl Into<ElementId>,
    keyframes: Keyframes,
    cx: &App,
) -> gpui_kit::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if cx.reduced_motion() {
        return apply(element, keyframes.end()).into_any_element();
    }
    element
        .with_animation(id, keyframes.animation(), move |el, delta| {
            let t = if keyframes.alternate {
                let doubled = delta * 2.0;
                if doubled > 1.0 {
                    2.0 - doubled
                } else {
                    doubled
                }
            } else {
                delta
            };
            apply(el, keyframes.sample(t))
        })
        .into_any_element()
}

/// Fade a positioned overlay without changing its layout or hit bounds.
pub fn enter<E>(element: E, id: impl Into<ElementId>, cx: &App) -> gpui_kit::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    reveal(element, id, DIALOG_MS, cx)
}

pub(crate) fn reveal<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    duration_ms: u64,
    cx: &App,
) -> gpui_kit::AnyElement {
    if cx.reduced_motion() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(duration_ms)),
            |el, t| el.opacity(dialog_progress(t)),
        )
        .into_any_element()
}

/// Sample both directions under one identity. GPUI carries the current
/// opacity into a reversal and stops requesting frames once settled.
pub fn dialog_visibility(
    id: &'static str,
    present: bool,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> f32 {
    let duration = if cx.reduced_motion() {
        Duration::ZERO
    } else if present {
        DIALOG_IN
    } else {
        Duration::from_millis(EXIT_MS)
    };
    gpui_kit::base::Presence::new(id, present)
        .transition(gpui_kit::base::Transition::new(duration).easing(SETTLE.easing()))
        .sample(window, cx)
        .progress
}

/// Retarget a navigation highlight from its current opacity, including on
/// rapid reversals. The identity belongs to the item, not its list position.
pub fn selection(
    id: impl Into<gpui_kit::base::TransitionId>,
    selected: bool,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> gpui_kit::Hsla {
    let target = if selected { 0.09_f32 } else { 0.0 };
    let opacity = if cx.reduced_motion() {
        target
    } else {
        gpui_kit::base::transition(
            id,
            target,
            gpui_kit::base::Transition::new(Duration::from_millis(POPUP_MS))
                .easing(SETTLE.easing()),
            window,
            cx,
        )
    };
    cx.kairo().ink(opacity)
}

/// A separate scrim for dialogs whose foreground is mounted independently.
pub fn backdrop(id: impl Into<ElementId>, cx: &App) -> gpui_kit::AnyElement {
    enter(
        gpui_kit::div().absolute().inset_0().bg(cx.kairo().scrim()),
        id,
        cx,
    )
}

/// A calmer spring for a highlight moving between items (the rail's
/// current workspace, a step coming on).
pub const SPRING_SOFT: SpringConfig = SpringConfig::new(300.0, 30.0, 1.0);

/// How far a popover or panel travels as it lands.
pub const POP_DISTANCE: f32 = 4.0;

/// Dialog chrome and scrim share a single clock.
pub const DIALOG_IN: Duration = Duration::from_millis(DIALOG_MS);

pub(crate) fn dialog_progress(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// How long a closing overlay takes to fade.
pub const EXIT_MS: u64 = 150;

/// Where an entering surface comes from: the side of its trigger it opens
/// away from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// It rises (a dialog, a page).
    Below,
    /// It drops (a menu under a toolbar button).
    Above,
    /// It slides out from its leading edge (a menu beside the rail).
    Leading,
}

impl From {
    fn offset(self, distance: f32) -> (f32, f32) {
        match self {
            From::Below => (0.0, distance),
            From::Above => (0.0, -distance),
            From::Leading => (-distance, 0.0),
        }
    }
}

/// A popover, menu or panel landing: it fades in while travelling
/// [`POP_DISTANCE`] from its anchor. The element becomes
/// `relative`, so use it on in-flow elements only. Reduced motion shows it at
/// rest at once.
pub fn pop_in<E>(element: E, id: impl Into<ElementId>, from: From, cx: &App) -> gpui_kit::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    travel_in(element, id, from, POP_DISTANCE, cx)
}

/// [`pop_in`] with a chosen distance.
pub fn travel_in<E>(
    element: E,
    id: impl Into<ElementId>,
    from: From,
    distance: f32,
    cx: &App,
) -> gpui_kit::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if cx.reduced_motion() {
        return element.into_any_element();
    }
    let (dx, dy) = from.offset(distance);
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(POPUP_MS)),
            move |el, t| {
                let p = dialog_progress(t);
                el.opacity(p)
                    .relative()
                    .left(px(dx * (1.0 - p)))
                    .top(px(dy * (1.0 - p)))
            },
        )
        .into_any_element()
}

/// A layer leaving: it fades out over [`EXIT_MS`]. Opacity only, so absolute
/// layers keep their place. The caller keeps it mounted that long.
pub fn fade_out<E>(element: E, id: impl Into<ElementId>, cx: &App) -> gpui_kit::AnyElement
where
    E: IntoElement + Styled + 'static,
{
    if cx.reduced_motion() {
        return element.opacity(0.0).into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(EXIT_MS)),
            move |el, t| el.opacity(1.0 - dialog_progress(t)),
        )
        .into_any_element()
}

fn apply<E: Styled>(element: E, frame: Frame) -> E {
    element
        .opacity(frame.opacity.clamp(0.0, 1.0))
        .relative()
        .left(px(frame.x))
        .top(px(frame.y))
        .when_fraction(frame)
}

trait FractionExt: Styled + Sized {
    fn when_fraction(self, frame: Frame) -> Self {
        if frame.x_fraction == 0.0 && frame.y_fraction == 0.0 {
            return self;
        }
        self.left(relative(frame.x_fraction))
            .top(relative(frame.y_fraction))
    }
}

impl<E: Styled> FractionExt for E {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_share_the_dialog_clock() {
        for (panel, scrim, duration) in [
            (MODAL_ENTER, SCRIM_IN, DIALOG_MS),
            (MODAL_EXIT, SCRIM_OUT, EXIT_MS),
        ] {
            assert_eq!(panel.duration_ms, duration);
            assert_eq!(scrim.duration_ms, duration);
            for step in 0..=20 {
                let t = step as f32 / 20.;
                assert_eq!(panel.sample(t).opacity, scrim.sample(t).opacity);
                assert!((panel.timing.sample(t) - dialog_progress(t)).abs() < 0.001);
            }
        }
    }

    #[test]
    fn dialog_settles_without_overshoot() {
        assert_eq!(dialog_progress(0.), 0.);
        assert_eq!(dialog_progress(0.5), 0.875);
        assert_eq!(dialog_progress(1.), 1.);
        assert_eq!(dialog_progress(1.2), 1.);
    }

    #[test]
    fn every_rule_starts_at_zero_and_ends_at_one() {
        for k in ALL {
            assert!(k.stops.len() >= 2, "{}", k.name);
            assert_eq!(k.stops[0].0, 0.0, "{}", k.name);
            assert_eq!(k.stops.last().unwrap().0, 1.0, "{}", k.name);
            assert!(k.stops.windows(2).all(|w| w[0].0 < w[1].0), "{}", k.name);
        }
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = ALL.iter().map(|k| k.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn sampling_hits_the_stops() {
        assert_eq!(DETECT_CARD_IN.sample(0.0).y, -8.0);
        assert_eq!(DETECT_CARD_IN.sample(1.0), REST);
        assert_eq!(OB_SHAKE.sample(0.25).x, -4.0);
        assert_eq!(OB_SHAKE.sample(0.75).x, 4.0);
        assert!((LISTENING.sample(0.5).height - 1.0).abs() < 1e-6);
        assert_eq!(CARET_BLINK.sample(0.35).opacity, 0.0);
        // steps(1): stays at the start value until the stop.
        assert_eq!(OB_BLINK.sample(0.49).opacity, 1.0);
        assert_eq!(OB_BLINK.sample(0.5).opacity, 0.0);
    }

    #[test]
    fn out_expo_front_loads_the_motion() {
        assert!(OUT_EXPO.sample(0.2) > 0.6);
        assert_eq!(OUT_EXPO.sample(0.0), 0.0);
        assert!((OUT_EXPO.sample(1.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn ob_in_follows_direction() {
        assert_eq!(ob_in_frame(-1.0, 28.0).x, -28.0);
        assert_eq!(stagger(100, 3, 55), Duration::from_millis(265));
        assert_eq!(ticker_duration("short"), Duration::from_secs(8));
        assert_eq!(ticker_duration(&"x".repeat(100)), Duration::from_secs(22));
    }
}
