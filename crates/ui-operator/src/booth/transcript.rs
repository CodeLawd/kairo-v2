//! The live transcript column (`Operator.tsx`, left column): the input
//! meter, the reconnect notice, highlighted speech, the
//! empty states and the session bar.

use kairo_ui_kit::components::EmptyState;
use std::hash::{Hash, Hasher};

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledText, Subscription, TextRun as GpuiRun, Window, div, prelude::FluentBuilder, px,
    relative,
};
use kairo_ui_kit::coach::coach_anchor;
use kairo_ui_kit::components::status::panel_header;
use kairo_ui_kit::tokens::{Step, TextStep, radius, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt};

use super::service::ServicePanel;
use super::text::{TextRun, build_runs};
use super::{Booth, BoothEvent, ListenState};
use crate::scroll::{Edge, PinnedScroll};

/// Element ids, for tests.
pub mod ids {
    pub const START: &str = "transcript-start";
    pub const LISTEN: &str = "transcript-listen";
    pub const RECONNECTING: &str = "transcript-reconnecting";
    pub const LISTEN_STATE: &str = "transcript-listen-state";
    pub const LISTENING: &str = "transcript-listening";
    pub const METER: &str = "transcript-meter";
    /// Retry now, on the connection notice.
    pub const RETRY: &str = "transcript-retry";
}

const METER_BARS: usize = 12;

/// Which meter segments light, as the audio panel's level strip draws them.
pub fn meter_lit(active: bool, rms: f64) -> [bool; METER_BARS] {
    let value = kairo_ui_kit::meter_fill(rms);
    std::array::from_fn(|i| active && value >= (i as f64 + 0.5) / METER_BARS as f64)
}

pub struct TranscriptPanel {
    booth: Entity<Booth>,
    service: Entity<ServicePanel>,
    meter: Entity<LevelMeter>,
    scroll: PinnedScroll,
    /// One line at the foot of a narrow window instead of a column.
    narrow: bool,
    _subscriptions: Vec<Subscription>,
}

impl TranscriptPanel {
    pub fn new(booth: Entity<Booth>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let service = cx.new(|cx| ServicePanel::new(booth.clone(), window, cx));
        let meter = cx.new(|cx| LevelMeter::new(booth.clone(), cx));
        let subscriptions = vec![cx.observe(&booth, |_, _, cx| cx.notify())];
        Self {
            booth,
            service,
            meter,
            narrow: false,
            scroll: PinnedScroll::new(Edge::Bottom),
            _subscriptions: subscriptions,
        }
    }

    /// Set by the page from the room it has.
    pub fn set_narrow(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if self.narrow != narrow {
            self.narrow = narrow;
            cx.notify();
        }
    }

    pub fn service(&self) -> &Entity<ServicePanel> {
        &self.service
    }

    /// How listening is going: a shape and words, never colour alone.
    fn listen_state(&self, cx: &App) -> Option<AnyElement> {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let state = booth.transcribing.then(|| booth.listen_state())?;
        let ink = if state.is_critical() {
            k.danger_text
        } else if state.notice().is_some() {
            k.warning
        } else {
            k.text(TextStep::T400)
        };
        Some(
            h_flex()
                .id(ids::LISTEN_STATE)
                .test_support()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(self.meter.clone())
                .child(
                    div()
                        .truncate()
                        .text_size(text::LABEL.size)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ink)
                        .child(state.label()),
                )
                .into_any_element(),
        )
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        panel_header("Transcript", cx)
            .justify_between()
            .children(self.listen_state(cx))
            .into_any_element()
    }

    /// The narrow window's transcript: the last words on one line, with the
    /// same controls, so the verses keep the width.
    fn strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let idle = booth.transcript_idle();
        let busy = booth.pipeline_busy;
        let words: SharedString = if !booth.interim.is_empty() {
            booth.interim.clone().into()
        } else if let Some(last) = booth.segments.last() {
            last.text.clone().into()
        } else {
            "".into()
        };
        let retry = booth.transcribing && booth.listen_state().notice().is_some();
        h_flex()
            .id("transcript-strip")
            .test_support()
            .w_full()
            .h(px(40.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_2()
            .border_t_1()
            .border_color(k.surface_line)
            .bg(k.surface)
            .when(idle, |this| {
                this.child(
                    div()
                        .relative()
                        .child(coach_anchor("transcript-start"))
                        .child(
                            super::widgets::primary_button(ids::START, "Start listening", cx)
                                .small()
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.booth.update(cx, |b, cx| b.press_listen(cx))
                                })),
                        ),
                )
            })
            .when(!idle, |this| this.child(self.listen_button(cx)))
            .children(self.listen_state(cx))
            .when(retry, |this| this.child(self.retry_button(cx)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(text::XS.size)
                    .text_color(k.text(TextStep::T300))
                    .child(words),
            )
            .when(!idle, |this| {
                this.child(h_flex().flex_shrink_0().child(self.service.clone()))
            })
            .into_any_element()
    }

    fn retry_button(&self, cx: &mut Context<Self>) -> Button {
        let busy = self.booth.read(cx).pipeline_busy;
        Button::new(ids::RETRY)
            .ghost()
            .xsmall()
            .label(if busy { "Retrying…" } else { "Retry now" })
            .disabled(busy)
            .on_click(
                cx.listener(|this, _, _, cx| this.booth.update(cx, |b, cx| b.retry_listening(cx))),
            )
    }

    fn listen_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let booth = self.booth.read(cx);
        let transcribing = booth.transcribing;
        let button = Button::new(ids::LISTEN);
        div()
            .relative()
            .flex_shrink_0()
            .child(coach_anchor("transcript-start"))
            .child(
                if transcribing {
                    button.outline()
                } else {
                    button.primary()
                }
                .small()
                .label(if transcribing { "Pause" } else { "Resume" })
                .tooltip(if transcribing {
                    "Pause listening"
                } else {
                    "Resume listening"
                })
                .disabled(booth.pipeline_busy)
                .on_click(
                    cx.listener(|this, _, _, cx| this.booth.update(cx, |b, cx| b.press_listen(cx))),
                ),
            )
            .into_any_element()
    }

    fn segment(&self, last: bool, segment: &super::Segment, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let base = if last {
            k.text_primary
        } else {
            k.text(TextStep::T400)
        };
        let (string, runs) = styled_runs(&build_runs(&segment.text, &segment.highlights), base, &k);
        let heard = segment.text.clone();
        div()
            .id(SharedString::from(format!("segment-{}", segment.id)))
            .rounded(radius::sm())
            .px_0p5()
            .py_1()
            .test_support()
            .hover(|s| s.bg(k.ink(0.05)))
            .tooltip(super::widgets::tip(
                "Find scripture from this line".to_owned(),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.booth
                    .update(cx, |b, cx| b.review_line(heard.clone(), cx))
            }))
            .child(StyledText::new(string).with_runs(runs))
            .into_any_element()
    }

    fn empty(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let booth = self.booth.read(cx);
        if !booth.segments.is_empty() || !booth.interim.is_empty() {
            return None;
        }
        if booth.transcript_idle() {
            let busy = booth.pipeline_busy;
            return Some(
                EmptyState::new("transcript-empty", "Ready when you are")
                    .icon(KairoIcon::Mic)
                    .body("Start when the message begins.")
                    .action(
                        div()
                            .relative()
                            .child(coach_anchor("transcript-start"))
                            .child(
                                super::widgets::primary_button(ids::START, "Start listening", cx)
                                    .icon(Icon::new(KairoIcon::Play).size(px(12.)))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.booth.update(cx, |b, cx| b.press_listen(cx))
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if !booth.transcribing {
            return None;
        }
        Some(
            EmptyState::new(ids::LISTENING, "Listening…")
                .icon(KairoIcon::Mic)
                .body("Words appear here as they\u{2019}re spoken.")
                .into_any_element(),
        )
    }

    fn session_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        // The header carries the listening state; this says only paused.
        let paused = booth.active_service().is_none() && !booth.transcribing;
        h_flex()
            .h(px(44.))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .border_t_1()
            .border_color(k.surface_line)
            .child(self.listen_button(cx))
            .when(paused, |this| {
                this.child(
                    div()
                        .text_size(text::LABEL.size)
                        .text_color(k.text(TextStep::T500))
                        .child("Paused"),
                )
            })
            .child(self.service.clone())
            .into_any_element()
    }
}

/// The input level. Its own view, so a level many times a second redraws
/// five bars and not the page.
struct LevelMeter {
    booth: Entity<Booth>,
    lit: ([bool; METER_BARS], bool),
    _follow: Vec<Subscription>,
}

impl LevelMeter {
    fn new(booth: Entity<Booth>, cx: &mut Context<Self>) -> Self {
        let level = cx.subscribe(&booth, |this: &mut Self, _, event: &BoothEvent, cx| {
            if matches!(event, BoothEvent::Level) {
                this.read_level(cx);
            }
        });
        let started = cx.observe(&booth, |this, _, cx| this.read_level(cx));
        Self {
            booth,
            lit: Default::default(),
            _follow: vec![level, started],
        }
    }

    fn read_level(&mut self, cx: &mut Context<Self>) {
        let booth = self.booth.read(cx);
        let lit = (
            meter_lit(booth.transcribing, booth.level.rms),
            booth.level.clipping,
        );
        if self.lit != lit {
            self.lit = lit;
            cx.notify();
        }
    }
}

impl Render for LevelMeter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = *cx.kairo();
        let (lit, clipping) = self.lit;
        // Rising bars: each covers two of the level steps; amber at the top,
        // red when the input clips.
        const BARS: usize = METER_BARS / 2;
        let label = if clipping {
            "Input level, clipping"
        } else {
            "Input level"
        };
        h_flex()
            .id(ids::METER)
            .test_support()
            .aria_label(label)
            .tooltip(super::widgets::tip(label))
            .h(px(12.))
            .flex_shrink_0()
            .items_end()
            .gap(px(2.))
            .children((0..BARS).map(|i| {
                let on = if clipping {
                    k.destructive
                } else if i == BARS - 1 {
                    k.warning
                } else {
                    k.success_text
                };
                div()
                    .w(px(3.))
                    .h(px(4. + i as f32 * 1.5))
                    .rounded_full()
                    .bg(if lit[i * 2] { on } else { k.ink(0.14) })
            }))
    }
}

/// The transcript runs as one string with coloured spans: triggers bold
/// teal, matched quotes in the scripture tint.
fn styled_runs(
    runs: &[TextRun],
    base: Hsla,
    k: &kairo_ui_kit::KairoColors,
) -> (SharedString, Vec<GpuiRun>) {
    let mut string = String::new();
    let mut out = Vec::new();
    let font = |weight: FontWeight| gpui_kit::Font {
        family: text::FAMILY.into(),
        weight,
        ..gpui_kit::font(text::FAMILY)
    };
    for run in runs {
        let (body, color, weight, background) = match run {
            TextRun::Plain(t) => (t, base, FontWeight::NORMAL, None),
            TextRun::Trigger(t) => (t, k.accent(Step::S300), FontWeight::SEMIBOLD, None),
            TextRun::Scripture { text, .. } => (
                text,
                k.accent(Step::S200),
                FontWeight::NORMAL,
                Some(k.tints.teal),
            ),
        };
        string.push_str(body);
        out.push(GpuiRun {
            len: body.len(),
            font: font(weight),
            color,
            background_color: background,
            underline: None,
            strikethrough: None,
        });
    }
    (string.into(), out)
}

impl Render for TranscriptPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.narrow {
            return self.strip(cx);
        }
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let segments = booth.segments.clone();
        let interim = booth.interim.clone();
        let idle = booth.transcript_idle();
        // Only while listening: stopping also reports "disconnected".
        let state = booth.listen_state();
        let notice = booth.transcribing.then(|| state.notice()).flatten();
        let (tint, ink) = if state.is_critical() {
            (k.tints.red, k.danger_text)
        } else {
            (k.tints.amber, k.warning_text)
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for s in &segments {
            s.id.hash(&mut hasher);
        }
        interim.hash(&mut hasher);
        self.scroll.follow(hasher.finish());
        let count = segments.len();
        let rows: Vec<AnyElement> = segments
            .iter()
            .enumerate()
            .map(|(i, s)| self.segment(i + 1 == count, s, cx))
            .collect();
        let empty = self.empty(cx);
        v_flex()
            .id("transcript-panel")
            .relative()
            .size_full()
            .bg(k.surface)
            .border_r_1()
            .border_color(k.surface_line)
            .child(self.header(cx))
            .when_some(notice, |this, (notice, detail)| {
                // A status, not a button: the words say what is happening and
                // what Kairo is doing about it. Retry now is the one action,
                // where retrying can help.
                let retry = matches!(
                    state,
                    ListenState::Stopped | ListenState::Reconnecting | ListenState::MicInterrupted
                );
                this.child(
                    h_flex()
                        .id(ids::RECONNECTING)
                        .test_support()
                        .role(gpui_kit::Role::Status)
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .mx_2()
                        .mb_2()
                        .px_2()
                        .py_2()
                        .rounded(radius::base())
                        .bg(tint)
                        .child(
                            Icon::new(if state.is_critical() {
                                KairoIcon::AlertCircle
                            } else {
                                KairoIcon::AlertTriangle
                            })
                            .size_4()
                            .flex_none()
                            .text_color(ink),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(text::XS.size)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ink)
                                        .child(notice),
                                )
                                .child(
                                    div()
                                        .text_size(text::LABEL.size)
                                        .text_color(k.text(TextStep::T400))
                                        .child(detail),
                                ),
                        )
                        .when(retry, |this| this.child(self.retry_button(cx))),
                )
            })
            .child(
                v_flex()
                    .id("transcript-scroll")
                    .track_scroll(self.scroll.handle())
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .px_3()
                    .py_1()
                    .text_size(text::XS.size)
                    .line_height(relative(1.45))
                    .text_color(k.text(TextStep::T500))
                    .when(count > 0 || !interim.is_empty(), |s| s.gap_1())
                    .children(rows)
                    .when(!interim.is_empty(), |this| {
                        this.child(
                            div()
                                .id("transcript-interim")
                                .test_support()
                                .px_0p5()
                                .text_color(k.text(TextStep::T400))
                                .child(interim.clone()),
                        )
                    })
                    .children(empty),
            )
            .when(!idle, |this| this.child(self.session_bar(cx)))
            .into_any_element()
    }
}
