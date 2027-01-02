//! Detected verses (`Operator.tsx`, centre column): the recovery prompt,
//! notices, the Automation switch, and one row per passage, newest on top,
//! each dropping in as it arrives (`detect-card-in`).
//!
//! The latency trace closes here: after a frame that paints a new card, the
//! booth stamps `markRendered` from a frame callback.

use kairo_ui_kit::components::EmptyState;
use kairo_ui_kit::components::PopoverTriggerExt;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use super::BoothEvent;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledText,
    Subscription, TextRun as GpuiRun, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{AppContext, canvas};
use kairo_domain::scripture::ScriptureSuggestion;
use kairo_domain::scripture::live_progress::ScriptureSuggestionGroup;
use kairo_domain::scripture::query::Direction;
use kairo_domain::scripture::small::spoken_verse_text;
use kairo_domain::settings::{ContextSpeech, ScriptureAutomation};
use kairo_domain::status::{AutoPresentDelaySec, DetectorFallbackKind};
use kairo_ui_kit::coach::coach_anchor;
use kairo_ui_kit::components::segmented::{SegmentOption, SegmentedControl};
use kairo_ui_kit::components::status;
use kairo_ui_kit::motion::{self, DETECT_CARD_IN, DETECT_STATE_IN};
use kairo_ui_kit::tokens::{Step, TextStep, radius, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt, KeyHeld};

use super::text::{
    DetectionState, detected_chip_label, detection_source, detection_state, quote_match,
};
use super::widgets::{icon_button, row_action_button};
use super::{Booth, KeyModifiers};
use crate::scroll::{Edge, PinnedScroll};

/// Element ids, for tests.
pub mod ids {
    pub const AUTOMATION: &str = "detected-automation";
    pub const AUTOMATION_OPTIONS: &str = "detected-automation-options";
    pub const AUTOMATION_POPOVER: &str = "detected-automation-popover";
    pub const AUTO_DELAY: &str = "automation-delay";
    pub const AUTO_CONFIDENCE: &str = "automation-confidence";
    pub const AUTO_PASSAGES: &str = "automation-passages";
    pub const AUTO_FOLLOW: &str = "automation-follow";
    pub const AUTO_SPEED: &str = "automation-speed";
    pub const AUTO_CLEAR: &str = "automation-clear";
    pub const AUTO_INSTRUCTIONS: &str = "automation-instructions";
    pub const AUTO_CONTEXT: &str = "automation-context";
    pub const CLEAR: &str = "detected-clear";
    pub const FOLLOW_READING: &str = "reading-yes";
    pub const STAY: &str = "reading-stay";
    pub const CLEAR_READING: &str = "reading-clear";
    pub const LOOKUP: &str = "detected-lookup";
    pub const EMPTY: &str = "detected-empty";
    pub const RESTORE: &str = "recovery-restore";
    pub const DISCARD: &str = "recovery-discard";
    pub const ERROR: &str = "detected-error";
    pub const FALLBACK: &str = "detected-fallback";
    /// `detected-row-<group id>`.
    pub fn row(group: &str) -> String {
        format!("detected-row-{group}")
    }
    /// `detected-text-<suggestion id>`: the verse text inside the row.
    pub fn verse_text(id: &str) -> String {
        format!("detected-text-{id}")
    }
    /// `detected-chip-<suggestion id>`.
    pub fn chip(id: &str) -> String {
        format!("detected-chip-{id}")
    }
    pub fn queue(group: &str) -> String {
        format!("detected-queue-{group}")
    }
    /// Sends a card that did not reach the screens again.
    pub fn retry(group: &str) -> String {
        format!("detected-retry-{group}")
    }
    pub fn dismiss(group: &str) -> String {
        format!("detected-dismiss-{group}")
    }
    pub fn previous(group: &str) -> String {
        format!("detected-previous-{group}")
    }
    pub fn next(group: &str) -> String {
        format!("detected-next-{group}")
    }
    pub fn translation(group: &str) -> String {
        format!("detected-translation-{group}")
    }
}

pub struct DetectedPanel {
    booth: Entity<Booth>,
    review_input: Entity<InputState>,
    review_focus: gpui_kit::FocusHandle,
    available: gpui_kit::Pixels,
    scroll: PinnedScroll,
    /// Card ids already painted, so only new ones play the drop-in.
    painted: HashSet<String>,
    _subscriptions: Vec<Subscription>,
}

impl DetectedPanel {
    pub fn new(booth: Entity<Booth>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = window.window_handle();
        let keys = booth.clone();
        // The operator's shortcuts work wherever the focus is on the Operator
        // page (`Booth::set_keys_on`). Text fields, dialogs and menus stand
        // them down, and a key an action already used is left alone.
        let shortcuts = cx.observe_keystrokes(move |_, event, window, cx| {
            if window.window_handle() != home
                || !window.is_window_active()
                || event.action.is_some()
            {
                return;
            }
            let stack = &event.context_stack;
            let typing = stack.iter().any(|c| c.contains("Input"));
            let modal = window.has_active_dialog(cx)
                || window.has_active_sheet(cx)
                || stack.iter().any(|c| {
                    c.contains("MovableDialog") || c.contains("PopupMenu") || c.contains("Popover")
                });
            let m = event.keystroke.modifiers;
            let modifiers = KeyModifiers {
                meta: m.platform,
                ctrl: m.control,
                alt: m.alt,
                shift: m.shift,
                repeat: cx.try_global::<KeyHeld>().is_some_and(|held| held.0),
            };
            let key = event.keystroke.key.clone();
            keys.update(cx, |b, cx| {
                if stack.iter().any(|c| c.contains("ScriptureReview"))
                    && matches!(key.as_str(), "up" | "down" | "enter" | "escape" | "e")
                {
                    return true;
                }
                b.handle_key(&key, modifiers, typing || modal, cx)
            });
        });
        let review_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Reference or words from the verse"));
        let review_focus = cx.focus_handle();
        let subscriptions =
            vec![
                cx.subscribe_in(
                    &review_input,
                    window,
                    |this, input, event: &InputEvent, _, cx| {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            let query = input.read(cx).value().to_string();
                            this.booth
                                .update(cx, |b, cx| b.search_review(query, true, cx))
                        }
                    },
                ),
                cx.subscribe_in(&booth, window, |this, _, event: &BoothEvent, window, cx| {
                    match event {
                        BoothEvent::FocusReview => this.review_focus.focus(window, cx),
                        BoothEvent::EditReview(text) => this.review_input.update(cx, |i, cx| {
                            i.set_value(text.clone(), window, cx);
                            i.focus(window, cx);
                        }),
                        _ => {}
                    }
                }),
                cx.observe(&booth, |_, _, cx| cx.notify()),
                shortcuts,
            ];
        Self {
            booth,
            review_input,
            review_focus,
            available: px(0.),
            scroll: PinnedScroll::new(Edge::Top),
            painted: HashSet::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The reading as a rail: the live verse, then the verses Kairo will move
    /// to. While following, the live verse fills as the preacher reads it, so
    /// the operator sees the next step coming. Never takes keyboard focus.
    fn reading_prompt(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let booth = self.booth.read(cx);
        let offer = booth.reading.as_ref()?;
        let k = *cx.kairo();
        let following = offer.approved;
        let live_text = booth
            .projection()
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        // The verse on screen precedes the first upcoming one.
        let live_number = offer
            .upcoming
            .first()
            .map(|v| format!("{}:{}", v.chapter, v.verse - 1.))
            .unwrap_or_else(|| {
                offer
                    .reference
                    .rsplit_once(' ')
                    .map_or(offer.reference.clone(), |(_, n)| n.to_owned())
            });
        let read = booth
            .follow()
            .filter(|f| following && f.passage_id == offer.passage_id)
            .and_then(|f| f.read_to)
            .map(|to| {
                let words = kairo_domain::scripture::live_progress::tokenize(&live_text).len();
                (to as f32 / words.max(1) as f32).clamp(0., 1.)
            });
        let choose = |follow: bool| {
            let passage = offer.passage_id.clone();
            cx.listener(move |this: &mut Self, _: &gpui_kit::ClickEvent, _, cx| {
                this.booth.update(cx, |b, cx| {
                    b.fire(
                        super::BoothCall::ChooseReading {
                            passage: passage.clone(),
                            follow,
                        },
                        cx,
                    )
                });
            })
        };

        let step = |number: String, words: String, tone: TextStep| {
            h_flex()
                .min_w_0()
                .gap_1p5()
                .items_baseline()
                .text_size(text::LABEL.size)
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(k.text(TextStep::T200))
                        .child(number),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(k.text(tone))
                        .child(words),
                )
        };
        let live = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(6.))
                            .rounded_full()
                            .bg(k.live_edge),
                    )
                    .child(step(live_number, live_text, TextStep::T300)),
            )
            .child(
                // The track is there only while Kairo is following.
                div()
                    .h(px(2.))
                    .w_full()
                    .rounded_full()
                    .when(following, |d| d.bg(k.surface_border))
                    .when_some(read, |d, f| {
                        d.child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui_kit::relative(f))
                                .bg(k.accent(Step::S500)),
                        )
                    }),
            );
        let chevron = || {
            Icon::new(KairoIcon::ChevronRight)
                .size_3()
                .flex_shrink_0()
                .text_color(k.text(TextStep::T600))
        };
        let mut rail = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .items_start()
            .child(live);
        for (i, v) in offer.upcoming.iter().take(2).enumerate() {
            rail = rail.child(div().pt(px(2.)).child(chevron())).child(
                div().flex_1().min_w_0().child(step(
                    format!("{}:{}", v.chapter, v.verse),
                    v.text.clone(),
                    if i == 0 {
                        TextStep::T400
                    } else {
                        TextStep::T600
                    },
                )),
            );
        }

        let actions = h_flex().flex_shrink_0().items_center().gap_1();
        let actions = if following {
            actions
                .child(
                    Button::new(ids::STAY)
                        .small()
                        .ghost()
                        .icon(Icon::new(KairoIcon::Stop).size_3())
                        .label("Following")
                        .accessibility_label("Stop following")
                        .tooltip("Stop following")
                        .on_click(choose(false)),
                )
                .child(
                    super::widgets::icon_button(
                        ids::CLEAR_READING,
                        KairoIcon::Eraser,
                        "Clear screen",
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.booth.update(cx, |b, cx| b.clear_text(cx));
                    })),
                )
        } else {
            actions
                .child(
                    Button::new(ids::FOLLOW_READING)
                        .small()
                        .primary()
                        .icon(Icon::new(KairoIcon::Play).size_3())
                        .label("Follow")
                        .tooltip("Move to each verse as it is read")
                        .on_click(choose(true)),
                )
                .child(
                    super::widgets::icon_button(ids::STAY, KairoIcon::X, "Stay on this verse", cx)
                        .on_click(choose(false)),
                )
        };

        Some(
            h_flex()
                .id("reading-offer")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(if following {
                    format!("Following {}", offer.reference)
                } else {
                    format!("Reading {}", offer.reference)
                })
                .flex_shrink_0()
                .mx_4()
                .mt_1()
                .px_3()
                .py_2()
                .gap_3()
                .items_center()
                .rounded(radius::lg())
                .bg(k.surface_secondary)
                .child(rail)
                .child(actions)
                .into_any_element(),
        )
    }

    fn banners(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let mut out = Vec::new();
        if booth
            .resilience
            .as_ref()
            .is_some_and(|r| r.recovery_session_available)
        {
            let actions = h_flex()
                .gap_2()
                .child(
                    super::widgets::primary_button(ids::RESTORE, "Restore Session", cx).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.booth.update(cx, |b, cx| b.restore_session(cx))
                        }),
                    ),
                )
                .child(
                    Button::new(ids::DISCARD)
                        .ghost()
                        .small()
                        .label("Discard")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.booth.update(cx, |b, cx| b.discard_session(cx))
                        })),
                )
                .into_any_element();
            out.push(kairo_ui_kit::motion::pop_in(
                notice(
                    "recovery-banner",
                    gpui_kit::Role::Status,
                    (KairoIcon::RotateCcw, k.accent(Step::S400)),
                    "Restore your last session?".into(),
                    "Kairo closed before this session ended. Restore the transcript, settings and queue as they were.".into(),
                    Some(actions),
                    cx,
                ),
                "recovery-notice-in",
                kairo_ui_kit::motion::From::Above,
                cx,
            ));
        }
        if !booth.service_error.is_empty() {
            out.push(kairo_ui_kit::motion::pop_in(
                notice(
                    ids::ERROR,
                    gpui_kit::Role::Alert,
                    (KairoIcon::AlertCircle, k.danger_text),
                    "Something went wrong".into(),
                    booth.service_error.clone().into(),
                    None,
                    cx,
                ),
                "error-notice-in",
                kairo_ui_kit::motion::From::Above,
                cx,
            ));
        }
        if let Some(r) = booth
            .resilience
            .as_ref()
            .filter(|r| r.claude_fallback_active)
        {
            let reason = r.detector_fallback_reason.as_ref();
            let offline = reason.is_some_and(|r| r.kind == DetectorFallbackKind::Offline);
            let (title, body): (SharedString, SharedString) = if offline {
                (
                    "No internet".into(),
                    "Kairo is finding verses on this computer until you're back online.".into(),
                )
            } else {
                (
                    "AI detection unavailable".into(),
                    reason
                        .map(|r| SharedString::from(r.message.clone()))
                        .unwrap_or_else(|| "Kairo is finding verses on this computer.".into()),
                )
            };
            out.push(kairo_ui_kit::motion::pop_in(
                notice(
                    ids::FALLBACK,
                    gpui_kit::Role::Status,
                    (KairoIcon::AlertTriangle, k.warning),
                    title,
                    body,
                    None,
                    cx,
                ),
                "fallback-notice-in",
                kairo_ui_kit::motion::From::Above,
                cx,
            ));
        }
        out
    }

    fn header(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let groups = booth.groups().len();
        let auto = booth.auto_mode;
        let any = !booth.suggestions.is_empty();
        h_flex()
            .min_h(kairo_ui_kit::tokens::metrics::panel_header_height())
            .flex_wrap()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_x_2()
            .pl_3p5()
            .pr_2()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(text::XS.size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(k.text_primary)
                            .child("Detected"),
                    )
                    .when(groups > 0, |this| {
                        this.child(
                            div()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T500))
                                .child(groups.to_string()),
                        )
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_3()
                    .when(compact, |s| s.gap_1())
                    .child(
                        h_flex()
                            .id("automation-label")
                            .relative()
                            .items_center()
                            .gap_2()
                            .text_size(text::LABEL.size)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(k.text(TextStep::T400))
                            .tooltip(super::widgets::tip(
                                "Show likely verses after a countdown · Ctrl+A".to_owned(),
                            ))
                            .child(coach_anchor("automation"))
                            .child(if compact { "Auto" } else { "Automation" })
                            .child(
                                Switch::new(ids::AUTOMATION)
                                    .checked(auto)
                                    .accessibility_label("Toggle automation")
                                    .on_change(cx.listener(|this, _: &bool, _, cx| {
                                        this.booth.update(cx, |b, cx| b.toggle_auto_mode(cx))
                                    })),
                            ),
                    )
                    .child(self.automation_options(cx))
                    .when(any, |this| {
                        this.child(
                            Button::new(ids::CLEAR)
                                .ghost()
                                .xsmall()
                                .label("Clear list")
                                .tooltip("Empty this list. The screens keep what they show.")
                                .text_color(k.text(TextStep::T500))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.booth.update(cx, |b, cx| b.clear_detections(cx))
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Every automation option, editable mid-service. The switch beside it
    /// stays the master for auto-present; follow-along and auto-clear act on
    /// whatever is on screen, however it got there.
    fn automation_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let booth = self.booth.downgrade();
        Popover::new(ids::AUTOMATION_POPOVER)
            .anchor(gpui_kit::Anchor::TopRight)
            .trigger(
                icon_button(
                    ids::AUTOMATION_OPTIONS,
                    KairoIcon::SlidersHorizontal,
                    "Automation options",
                    cx,
                )
                .popover_trigger(),
            )
            .content(move |_, _, cx| {
                let Some(entity) = booth.upgrade() else {
                    return div().into_any_element();
                };
                let a = entity.read(cx).automation;
                automation_panel(entity, a, cx)
            })
            .into_any_element()
    }

    fn row(
        &mut self,
        group: &ScriptureSuggestionGroup,
        projected: &HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let k = *cx.kairo();
        let booth = self.booth.read(cx);
        let follow = booth.follow.clone();
        let selected = booth.selected.clone();
        let retranslating = booth.retranslating.as_deref() == Some(group.id.as_str());
        let adjacent = booth.adjacent_loading.clone();
        let translations: Vec<_> = booth
            .translations
            .iter()
            .filter(|o| o.available)
            .cloned()
            .collect();
        let live_card = group.suggestions.iter().find(|s| projected.contains(&s.id));
        let group_live = live_card.is_some();
        let following = group_live && follow.as_ref().is_some_and(|f| f.passage_id == group.id);
        let flags = |item: &ScriptureSuggestion| {
            let index = item.passage_index;
            let reading = following
                && follow
                    .as_ref()
                    .is_some_and(|f| Some(f.current_index) == index);
            let up_next = following
                && follow
                    .as_ref()
                    .is_some_and(|f| Some(f.current_index + 1.0) == index);
            let live = projected.contains(&item.id);
            (live, reading, detection_state(live, reading, up_next))
        };
        let shown = group
            .suggestions
            .iter()
            .find(|s| Some(&s.id) == selected.as_ref())
            .or_else(|| group.suggestions.iter().find(|s| flags(s).0))
            .or_else(|| group.suggestions.iter().find(|s| flags(s).1))
            .or_else(|| group.suggestions.first())?
            .clone();
        let (_, _, state) = flags(&shown);
        let passage = group.suggestions.len() > 1;
        let source = detection_source(&shown);
        let gid = group.id.clone();
        let fresh = self.painted.insert(group.id.clone());
        let picked_card = group
            .suggestions
            .iter()
            .any(|s| Some(&s.id) == selected.as_ref());
        let next = booth
            .next_up()
            .filter(|(id, _)| group.suggestions.iter().any(|s| &s.id == id))
            .map(|(_, command)| booth.key_for(command));
        let sending = group
            .suggestions
            .iter()
            .find_map(|s| booth.sending(&s.id).cloned());

        let translation_button = {
            let booth = self.booth.downgrade();
            let cards = group.suggestions.clone();
            let gid = group.id.clone();
            let current = shown.translation.clone();
            Button::new(SharedString::from(ids::translation(&group.id)))
                .ghost()
                .xsmall()
                .when(retranslating, |b| b.loading(true))
                .label(shown.translation.clone())
                .dropdown_caret(true)
                .text_color(k.text(TextStep::T400))
                .disabled(retranslating)
                .accessibility_label(format!(
                    "{} in {}. Change translation",
                    group.reference, shown.translation
                ))
                .tooltip("Show this passage in another translation")
                .popover_trigger()
                .dropdown_menu(move |mut menu, _, cx| {
                    // Opening refreshes the list, so newly licensed Bibles show.
                    let _ = booth.update(cx, |b, cx| b.refresh_translations(cx));
                    for option in &translations {
                        let booth = booth.clone();
                        let cards = cards.clone();
                        let gid = gid.clone();
                        let id = option.id.clone();
                        menu = menu.item(
                            PopupMenuItem::new(format!("{}  {}", option.id, option.name))
                                .disabled(option.id == current)
                                .on_click(move |_, _, cx| {
                                    let _ = booth.update(cx, |b, cx| {
                                        b.retranslate(gid.clone(), cards.clone(), id.clone(), cx)
                                    });
                                }),
                        );
                    }
                    menu
                })
        };

        let state_chip: Option<AnyElement> = if let Some(live) = live_card {
            Some(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(status::live_badge(cx))
                    .when(passage, |this| {
                        this.child(
                            div()
                                .text_size(text::LABEL.size)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(k.live_text)
                                .child(live.reference.clone()),
                        )
                    })
                    .into_any_element(),
            )
        } else if state == Some(DetectionState::Reading) {
            Some(
                div()
                    .text_size(text::LABEL.size)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(k.accent(Step::S300))
                    .child("Reading")
                    .into_any_element(),
            )
        } else {
            source.map(|s| {
                div()
                    .truncate()
                    .text_size(text::LABEL.size)
                    .text_color(k.text(TextStep::T500))
                    .child(s)
                    .into_any_element()
            })
        };
        let state_key = format!("{gid}-state-{state:?}");
        let state_chip = state_chip.map(|chip| {
            motion::animate(
                h_flex().flex_shrink_0().items_center().child(chip),
                SharedString::from(state_key),
                DETECT_STATE_IN,
                cx,
            )
        });

        // What pressing Space does, and how the last send went.
        let next_marks: Option<AnyElement> = match &sending {
            Some(super::Sending::Waiting(_)) => Some(status::sending(cx).into_any_element()),
            Some(super::Sending::Failed(id)) => {
                let id = id.clone();
                Some(
                    h_flex()
                        .gap_1()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(status::not_sent(cx))
                        .child(
                            Button::new(SharedString::from(ids::retry(&gid)))
                                .outline()
                                .xsmall()
                                .label("Retry")
                                .accessibility_label(format!("Send {} again", shown.reference))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let id = id.clone();
                                    this.booth.update(cx, |b, cx| b.approve(&id, cx))
                                })),
                        )
                        .into_any_element(),
                )
            }
            None => next.map(|key| {
                h_flex()
                    .gap_2()
                    .child(status::next_tag(cx))
                    .children(key.map(|key| status::key_cap(key, cx)))
                    .into_any_element()
            }),
        };

        let loading = |dir: &str| adjacent.as_deref() == Some(&format!("{gid}:{dir}"));
        // Rare, so only under the pointer; queue and dismiss are always there.
        let neighbours = h_flex()
            .gap_0p5()
            .opacity(0.)
            .group_hover("detected-row", |s| s.opacity(1.))
            .child({
                let gid = gid.clone();
                row_action_button(
                    SharedString::from(ids::previous(&gid)),
                    if loading("previous") {
                        KairoIcon::Loader
                    } else {
                        KairoIcon::ChevronLeft
                    },
                    format!("Preload verse before {}", group.reference),
                    cx,
                )
                .disabled(adjacent.is_some())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let gid = gid.clone();
                    this.booth
                        .update(cx, |b, cx| b.load_adjacent(&gid, Direction::Previous, cx))
                }))
            })
            .child({
                let gid = gid.clone();
                row_action_button(
                    SharedString::from(ids::next(&gid)),
                    if loading("next") {
                        KairoIcon::Loader
                    } else {
                        KairoIcon::ChevronRight
                    },
                    format!("Preload verse after {}", group.reference),
                    cx,
                )
                .disabled(adjacent.is_some())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let gid = gid.clone();
                    this.booth
                        .update(cx, |b, cx| b.load_adjacent(&gid, Direction::Next, cx))
                }))
            });
        let actions = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_0p5()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(neighbours)
            .child({
                let entry = shown.clone();
                row_action_button(
                    SharedString::from(ids::queue(&gid)),
                    KairoIcon::Plus,
                    format!("Add {} to queue", shown.reference),
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let entry = entry.clone();
                    this.booth.update(cx, |b, cx| b.add_to_queue(&entry, cx))
                }))
            })
            .child({
                let all: Vec<String> = group.suggestions.iter().map(|s| s.id.clone()).collect();
                row_action_button(
                    SharedString::from(ids::dismiss(&gid)),
                    KairoIcon::X,
                    format!("Dismiss {}", group.reference),
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let all = all.clone();
                    this.booth.update(cx, |b, cx| {
                        for id in &all {
                            b.dismiss(id, cx);
                        }
                    })
                }))
            });

        let chips = passage.then(|| {
            let first = group.suggestions.first().map(|s| s.reference.clone());
            h_flex()
                .id(SharedString::from(format!("detected-chips-{}", group.id)))
                .mt_1p5()
                .flex_wrap()
                .gap_1()
                .aria_label(format!("Verses of {}", group.reference))
                .children(group.suggestions.iter().map(|item| {
                    let (live, _, _) = flags(item);
                    let picked = item.id == shown.id;
                    let id = item.id.clone();
                    let label = detected_chip_label(&item.reference, first.as_deref());
                    div()
                        .id(SharedString::from(ids::chip(&item.id)))
                        .test_support()
                        .role(gpui_kit::Role::Button)
                        .aria_label(format!(
                            "Present {}{}",
                            item.reference,
                            if live { ", on screen" } else { "" }
                        ))
                        .tooltip(super::widgets::tip(format!("Present {}", item.reference)))
                        .h_6()
                        .min_w_6()
                        .px_1p5()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .text_size(text::LABEL.size)
                        .font_weight(FontWeight::MEDIUM)
                        .map(|s| {
                            if live {
                                s.bg(k.live).text_color(k.white)
                            } else if picked {
                                s.bg(k.control_accent).text_color(k.on_accent)
                            } else {
                                s.text_color(k.text(TextStep::T400))
                                    .hover(|s| s.bg(k.surface_border).text_color(k.text_primary))
                            }
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.booth.update(cx, |b, _| b.cards_in_control = true)
                            }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let id = id.clone();
                            this.booth.update(cx, |b, cx| b.approve(&id, cx))
                        }))
                        .child(label)
                }))
        });

        let verse_text = shown
            .verses
            .first()
            .map(|v| spoken_verse_text(&v.text))
            .unwrap_or_else(|| "Text unavailable in this translation.".into());
        // A quote card marks the words that were said, so it is clear why
        // it matched; references explain themselves.
        let quoted =
            !group_live && (shown.quote_evidence.is_some() || shown.suggestion_only == Some(true));
        let verse_body: AnyElement = match quoted
            .then(|| quote_match(&verse_text, &shown.trigger_text))
            .flatten()
        {
            Some(m) => {
                let font = |weight: FontWeight| gpui_kit::Font {
                    weight,
                    ..gpui_kit::font(text::FAMILY)
                };
                let base = k.text(TextStep::T300);
                let mut runs = Vec::new();
                let mut at = 0;
                let mut push = |len: usize, said: bool| {
                    if len > 0 {
                        runs.push(GpuiRun {
                            len,
                            font: font(FontWeight::NORMAL),
                            color: if said { k.accent(Step::S200) } else { base },
                            background_color: said.then_some(k.tints.teal),
                            underline: None,
                            strikethrough: None,
                        });
                    }
                };
                for span in &m.spans {
                    push(span.start - at, false);
                    push(span.end - span.start, true);
                    at = span.end;
                }
                push(m.text.len() - at, false);
                StyledText::new(m.text).with_runs(runs).into_any_element()
            }
            None => verse_text.clone().into_any_element(),
        };
        let card_id = shown.id.clone();
        let card = v_flex()
            .id(SharedString::from(ids::row(&group.id)))
            .test_support()
            .group("detected-row")
            .role(gpui_kit::Role::Button)
            .aria_label(format!(
                "Present {} {}",
                shown.reference, shown.translation
            ))
            .relative()
            .w_full()
            .min_w_0()
            .rounded(radius::base())
            // The frame is always there, so going live moves nothing.
            .border_2()
            .border_color(if group_live {
                k.live_edge
            } else {
                gpui_kit::transparent_black()
            })
            .px_3()
            .py_2()
            .map(|s| {
                if group_live {
                    s.bg(k.live_tint())
                } else if picked_card {
                    s.bg(k.row_selected())
                } else {
                    s.hover(|s| s.bg(k.ink(0.05)))
                }
            })
            .when(!passage, |s| {
                s.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.booth.update(cx, |b, _| b.cards_in_control = true)
                    }),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let id = card_id.clone();
                this.booth.update(cx, |b, cx| b.approve(&id, cx))
            }))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap().items_center().gap_x_2().gap_y_1()
                    .child(
                        div()
                            .flex_shrink_0().max_w_full()
                            .truncate()
                            .text_size(text::BASE.size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(k.text_primary)
                            // A passage is named whole ("Malachi 2:7-16");
                            // its chips show the verse.
                            .child(
                                shown
                                    .passage_reference
                                    .clone()
                                    .filter(|_| passage)
                                    .unwrap_or_else(|| shown.reference.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(translation_button),
                    )
                    .when_some(shown.requested_translation.clone(), |this, asked| {
                        this.child(
                            div()
                                .id("requested-translation")
                                .flex_shrink_0()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T500))
                                .tooltip(super::widgets::tip(format!(
                                    "The preacher asked for {asked}, which isn't available here. Download it or add an API.Bible key in Settings → Scripture."
                                )))
                                .child(format!("{asked} not available")),
                        )
                    })
                    .children(state_chip)
                    .child(div().flex_1())
                    .children(next_marks)
                    .child(actions),
            )
            .children(chips)
            .child(
                div()
                    .id(SharedString::from(ids::verse_text(&shown.id)))
                    .test_support()
                    .mt_0p5()
                    .w_full()
                    .text_size(text::SM.size)
                    .line_height(text::SM.line_height)
                    .line_clamp(3)
                    .text_color(k.text(if group_live {
                        TextStep::T200
                    } else {
                        TextStep::T300
                    }))
                    .child(verse_body),
            );
        let card = if fresh {
            motion::animate(
                card,
                SharedString::from(format!("card-in-{gid}")),
                DETECT_CARD_IN,
                cx,
            )
        } else {
            card.into_any_element()
        };
        Some(
            div()
                .px_0p5()
                .py_0p5()
                .border_b_1()
                .border_color(k.ink(0.085))
                .child(card)
                .into_any_element(),
        )
    }
}

impl Render for DetectedPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = *cx.kairo();
        let lookup = self.booth.read(cx).lookup.clone();
        let (groups, projected, empty, transcribing) = {
            let booth = self.booth.read(cx);
            (
                booth.visible_groups(),
                booth.projected(),
                booth.suggestions.is_empty() && lookup.is_none(),
                booth.transcribing,
            )
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for g in &groups {
            for s in &g.suggestions {
                (&s.id, &s.reference).hash(&mut hasher);
            }
        }
        self.scroll.follow(hasher.finish());
        // Forget cards that left, so a re-detected verse drops in again.
        let ids: HashSet<String> = groups.iter().map(|g| g.id.clone()).collect();
        self.painted.retain(|id| ids.contains(id));
        let rows: Vec<AnyElement> = groups
            .iter()
            .filter_map(|g| self.row(g, &projected, cx))
            .collect();
        // This frame paints the new cards: close the latency trace after it.
        self.booth.update(cx, |b, cx| b.flush_marks(window, cx));
        let banners = self.banners(cx);
        // Measure the centre, since both neighbouring panels are resizable.
        let available = f32::from(self.available);
        let split = available >= 564.;
        let review = super::review::panel(
            &self.booth,
            &self.review_input,
            &self.review_focus,
            !split,
            cx,
        );
        let width = if split && review.is_some() {
            (available * 0.39).clamp(266., 380.)
        } else {
            0.
        };
        let compact = available - width < 380.;
        let column = v_flex()
            .id("detected-panel")
            .test_support()
            .relative()
            .min_h_0()
            .flex_1()
            .min_w_0()
            .bg(k.surface)
            // A press anywhere but a verse card hands the clicker back to selection.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.booth.update(cx, |b, _| b.cards_in_control = false)
            }))
            .child(div().relative().child(coach_anchor("detected")))
            .children(banners)
            .child(self.header(compact, cx))
            .children(self.reading_prompt(cx))
            .when_some(lookup, |column, label| {
                column.child(
                    h_flex()
                        .id(ids::LOOKUP)
                        .test_support()
                        .px_4()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .flex_shrink_0()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(text::SM.size)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(k.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T400))
                                .child("Loading…"),
                        ),
                )
            })
            .child(
                v_flex()
                    .id("detected-scroll")
                    .track_scroll(self.scroll.handle())
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(v_flex().w_full().min_w_0().children(rows))
                    .when(empty, |this| {
                        this.child(
                            EmptyState::new(
                                ids::EMPTY,
                                if transcribing {
                                    "Listening for scripture"
                                } else {
                                    "Nothing detected yet"
                                },
                            )
                            .icon(KairoIcon::BookOpen)
                            .body(if transcribing {
                                "Quoted verses land here as slides. Click one to send it live."
                            } else {
                                "Start listening to detect verses as they are read."
                            }),
                        )
                    }),
            );
        let handle = cx.entity().downgrade();
        h_flex()
            .size_full()
            .relative()
            .items_stretch()
            .min_w_0()
            .min_h_0()
            .when(!split, |s| s.flex_col_reverse())
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let changed = handle
                            .update(cx, |this, _| {
                                let old = this.available;
                                this.available = bounds.size.width;
                                old != this.available
                            })
                            .unwrap_or(false);
                        if changed {
                            window.on_next_frame(move |_, cx| {
                                let _ = handle.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(column)
            .when_some(review, |s, panel| {
                s.child(
                    v_flex()
                        .id("review-split")
                        .test_support()
                        .min_w_0()
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(k.surface_rail)
                        .when(split, |v| v.w(px(width)).flex_shrink_0().border_l_1())
                        .when(!split, |v| {
                            v.w_full().max_h(gpui_kit::relative(0.48)).border_b_1()
                        })
                        .border_color(k.surface_line)
                        .child(panel),
                )
            })
    }
}

/// One option on one line: its name on the left, its control on the right.
fn option_row(label: &'static str, control: impl IntoElement, cx: &gpui_kit::App) -> gpui_kit::Div {
    h_flex()
        .w_full()
        .h_8()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .text_size(text::SM.size)
                .text_color(cx.kairo().text_primary)
                .child(label),
        )
        .child(div().flex_shrink_0().child(control))
}

/// A group of options under a short heading, with an optional state note.
fn option_group(
    title: &'static str,
    note: Option<&'static str>,
    rows: impl IntoIterator<Item = gpui_kit::Div>,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    let k = cx.kairo();
    v_flex()
        .gap_1()
        .child(
            h_flex()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .text_size(text::LABEL.size)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(k.text(TextStep::T400))
                        .child(title),
                )
                .children(note.map(|note| {
                    div()
                        .text_size(text::LABEL.size)
                        .text_color(k.text(TextStep::T500))
                        .child(note)
                })),
        )
        .children(rows)
}

/// Confidence as the operator thinks of it: how strict a match must be.
const MATCHING: [(&str, &str, f64); 3] = [
    ("loose", "Loose", 0.6),
    ("normal", "Normal", 0.7),
    ("strict", "Strict", 0.85),
];
/// How soon the next verse goes up, as words of this one still to be read.
const FOLLOWING: [(&str, &str, f64); 3] = [
    ("slow", "Slow", 0.0),
    ("normal", "Normal", 2.0),
    ("fast", "Fast", 4.0),
];
/// Off, or the pause after the last verse before scripture clears.
const CLEARING: [(&str, &str); 4] = [("off", "Off"), ("2", "2s"), ("5", "5s"), ("10", "10s")];

/// What happens on "not yet", "we'll come to that later" and "sorry, 17".
/// Test only writes to the log what would have happened.
const INSTRUCTIONS: [(&str, &str, ContextSpeech); 4] = [
    ("off", "Off", ContextSpeech::Off),
    ("observe", "Test", ContextSpeech::Observe),
    ("suggest", "Suggest", ContextSpeech::Suggest),
    ("on", "On", ContextSpeech::On),
];

fn matching_key(threshold: f64) -> &'static str {
    MATCHING
        .iter()
        .min_by(|a, b| (a.2 - threshold).abs().total_cmp(&(b.2 - threshold).abs()))
        .map_or("normal", |m| m.0)
}

fn following_key(words_left: f64) -> &'static str {
    FOLLOWING
        .iter()
        .min_by(|a, b| {
            (a.2 - words_left)
                .abs()
                .total_cmp(&(b.2 - words_left).abs())
        })
        .map_or("normal", |f| f.0)
}

fn clearing_key(a: &ScriptureAutomation) -> &'static str {
    if !a.auto_clear {
        return "off";
    }
    CLEARING[1..]
        .iter()
        .min_by(|x, y| {
            let d = |key: &str| (key.parse::<f64>().unwrap_or(0.0) - a.auto_clear_delay_sec).abs();
            d(x.0).total_cmp(&d(y.0))
        })
        .map_or("5", |c| c.0)
}

fn automation_panel(
    booth: Entity<Booth>,
    a: ScriptureAutomation,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let k = *cx.kairo();
    let save = move |booth: &Entity<Booth>, next: ScriptureAutomation, cx: &mut gpui_kit::App| {
        booth.update(cx, |b, cx| b.set_automation(next, cx));
    };
    let presenting = a.auto_mode;
    let segmented =
        |id: &'static str, label: &'static str, options: Vec<SegmentOption>, selected: &str| {
            SegmentedControl::new(id, label)
                .fit()
                .compact(true)
                .options(options)
                .selected(SharedString::from(selected.to_owned()))
        };
    let countdown = segmented(
        ids::AUTO_DELAY,
        "Countdown",
        vec![
            SegmentOption::new("0", "None"),
            SegmentOption::new("1", "1s"),
            SegmentOption::new("2", "2s"),
            SegmentOption::new("3", "3s"),
        ],
        &(a.auto_present_delay_sec as u8).to_string(),
    )
    .on_change({
        let booth = booth.clone();
        move |key, _, cx| {
            if !presenting {
                return;
            }
            let delay = match key.as_ref() {
                "0" => AutoPresentDelaySec::Zero,
                "2" => AutoPresentDelaySec::Two,
                "3" => AutoPresentDelaySec::Three,
                _ => AutoPresentDelaySec::One,
            };
            save(
                &booth,
                ScriptureAutomation {
                    auto_present_delay_sec: delay,
                    ..a
                },
                cx,
            );
        }
    });
    let matching = segmented(
        ids::AUTO_CONFIDENCE,
        "Matching",
        MATCHING
            .iter()
            .map(|m| SegmentOption::new(m.0, m.1))
            .collect(),
        matching_key(a.confidence_threshold),
    )
    .on_change({
        let booth = booth.clone();
        move |key, _, cx| {
            if !presenting {
                return;
            }
            if let Some(m) = MATCHING.iter().find(|m| m.0 == key.as_ref()) {
                save(
                    &booth,
                    ScriptureAutomation {
                        confidence_threshold: m.2,
                        ..a
                    },
                    cx,
                );
            }
        }
    });
    let passages = Switch::new(ids::AUTO_PASSAGES)
        .checked(a.auto_present_passages)
        .disabled(!presenting)
        .accessibility_label("Include passages")
        .on_change({
            let booth = booth.clone();
            move |on: &bool, _, cx| {
                save(
                    &booth,
                    ScriptureAutomation {
                        auto_present_passages: *on,
                        ..a
                    },
                    cx,
                )
            }
        });
    let follow = Switch::new(ids::AUTO_FOLLOW)
        .checked(a.follow_along)
        .accessibility_label("Follow the reading")
        .on_change({
            let booth = booth.clone();
            move |on: &bool, _, cx| {
                save(
                    &booth,
                    ScriptureAutomation {
                        follow_along: *on,
                        ..a
                    },
                    cx,
                )
            }
        });
    let following = a.follow_along;
    let speed = segmented(
        ids::AUTO_SPEED,
        "Next verse speed",
        FOLLOWING
            .iter()
            .map(|f| SegmentOption::new(f.0, f.1))
            .collect(),
        following_key(a.follow_words_left),
    )
    .on_change({
        let booth = booth.clone();
        move |key, _, cx| {
            if !following {
                return;
            }
            if let Some(f) = FOLLOWING.iter().find(|f| f.0 == key.as_ref()) {
                save(
                    &booth,
                    ScriptureAutomation {
                        follow_words_left: f.2,
                        ..a
                    },
                    cx,
                );
            }
        }
    });
    let clearing = segmented(
        ids::AUTO_CLEAR,
        "Clear when finished",
        CLEARING
            .iter()
            .map(|c| SegmentOption::new(c.0, c.1))
            .collect(),
        clearing_key(&a),
    )
    .on_change({
        let booth = booth.clone();
        move |key, _, cx| {
            let next = match key.parse::<f64>() {
                Ok(delay) => ScriptureAutomation {
                    auto_clear: true,
                    auto_clear_delay_sec: delay,
                    ..a
                },
                Err(_) => ScriptureAutomation {
                    auto_clear: false,
                    ..a
                },
            };
            save(&booth, next, cx);
        }
    });
    let instructions = segmented(
        ids::AUTO_INSTRUCTIONS,
        "Spoken instructions",
        INSTRUCTIONS
            .iter()
            .map(|i| SegmentOption::new(i.0, i.1))
            .collect(),
        INSTRUCTIONS
            .iter()
            .find(|i| i.2 == a.context_speech)
            .map_or("on", |i| i.0),
    )
    .on_change({
        let booth = booth.clone();
        move |key, _, cx| {
            if let Some(i) = INSTRUCTIONS.iter().find(|i| i.0 == key.as_ref()) {
                save(
                    &booth,
                    ScriptureAutomation {
                        context_speech: i.2,
                        ..a
                    },
                    cx,
                );
            }
        }
    });
    let context = Switch::new(ids::AUTO_CONTEXT)
        .checked(a.context_requests)
        .accessibility_label("Send recent readings to AI")
        .on_change({
            let booth = booth.clone();
            move |on: &bool, _, cx| {
                save(
                    &booth,
                    ScriptureAutomation {
                        context_requests: *on,
                        ..a
                    },
                    cx,
                )
            }
        });
    let preacher = option_group(
        "Following the preacher",
        None,
        [
            option_row("Spoken instructions", instructions, cx),
            option_row("Send recent readings to AI", context, cx),
        ],
        cx,
    );
    let show = option_group(
        "Show detected verses",
        (!presenting).then_some("Automation is off"),
        [
            option_row("Countdown", countdown, cx),
            option_row("Matching", matching, cx),
            option_row("Include passages", passages, cx),
        ]
        .map(|row| row.when(!presenting, |r| r.opacity(0.45))),
        cx,
    );
    let on_screen = option_group(
        "While a verse is on screen",
        None,
        [
            option_row("Follow the reading", follow, cx),
            option_row("Next verse speed", speed, cx).when(!following, |r| r.opacity(0.45)),
            option_row("Clear when finished", clearing, cx),
        ],
        cx,
    );
    v_flex()
        .id("automation-options-panel")
        .w(px(300.))
        .gap_3()
        .child(show)
        .child(div().h_px().w_full().bg(k.surface_menu_line))
        .child(on_screen)
        .child(div().h_px().w_full().bg(k.surface_menu_line))
        .child(preacher)
        .into_any_element()
}

/// A quiet notice card: a tinted icon, a title and one line of detail on the
/// panel's own surface, so a status reads without shouting.
fn notice(
    id: &'static str,
    role: gpui_kit::Role,
    (icon, tone): (KairoIcon, gpui_kit::Hsla),
    title: SharedString,
    body: SharedString,
    actions: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement + Styled + 'static {
    let k = *cx.kairo();
    h_flex()
        .id(id)
        .test_support()
        .role(role)
        .aria_label(title.clone())
        .flex_shrink_0()
        .items_start()
        .gap_3()
        .mx_4()
        .my_2()
        .px_4()
        .py_3()
        .rounded(radius::lg())
        .bg(k.surface_secondary)
        .border_1()
        .border_color(k.ink(0.1))
        .child(
            Icon::new(icon)
                .size_4()
                .mt_0p5()
                .flex_none()
                .text_color(tone),
        )
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .gap_0p5()
                .child(
                    div()
                        .text_size(text::SM.size)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(k.text_primary)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(text::XS.size)
                        .line_height(text::XS.line_height)
                        .text_color(k.text(TextStep::T400))
                        .child(body),
                )
                .when_some(actions, |this, actions| {
                    this.child(h_flex().mt_2().gap_2().flex_wrap().child(actions))
                }),
        )
}
