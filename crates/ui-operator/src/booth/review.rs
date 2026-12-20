//! A short, session-local review queue. It owns no presentation hotkeys
//! until the operator explicitly selects a review.
use super::widgets::{icon_button, primary_button, secondary_button};
use super::*;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use kairo_ui_kit::{
    KairoIcon, KairoThemeExt,
    tokens::{Step, TextStep, text},
};

#[derive(Default)]
pub(super) struct Reviews {
    items: Vec<Item>,
    // Corrections belong to this service. Never turn a correction into an
    // automatic presentation, even when the same wording recurs.
    resolved: Vec<(String, Instant)>,
    learned: HashMap<String, (String, u32)>,
    armed: bool,
    generation: u64,
    pub(super) missed: Option<Task<()>>,
}
#[derive(Default)]
struct Item {
    heard: String,
    evidence: Option<String>,
    ids: Vec<String>,
    choices: Vec<ScriptureResult>,
    selected: usize,
    editing: bool,
    busy: bool,
    error: Option<String>,
    corrected: bool,
    reason: &'static str,
}
fn key(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
impl Reviews {
    pub(super) fn visible(&self) -> bool {
        !self.items.is_empty()
    }
    fn advance(&mut self) {
        self.armed = false;
        self.generation += 1;
        self.items.remove(0);
    }
    pub(super) fn retract(&mut self, id: &str) {
        if let Some(i) = self
            .items
            .iter()
            .position(|r| r.ids.iter().any(|s| s == id))
        {
            if i == 0 {
                self.advance()
            } else {
                self.items.remove(i);
            }
        }
    }
    pub(super) fn resolved_by(&mut self, reference: &str, heard: &str) {
        let should_remove = |r: &Item| {
            !r.busy
                && !r.editing
                && !r.corrected
                && ((!heard.is_empty() && r.heard.eq_ignore_ascii_case(heard))
                    || r.choices.iter().any(|c| c.reference == reference))
        };

        if self.items.first().is_some_and(should_remove) {
            self.armed = false;
        }
        self.items.retain(|r| !should_remove(r));
    }
    pub(super) fn offer(&mut self, s: &ScriptureSuggestion, live: Option<&str>) -> bool {
        if s.ambiguous != Some(true)
            || s.source != SuggestionSource::Auto
            || s.provisional == Some(true)
        {
            return false;
        }
        let name = s.passage_reference.as_ref().unwrap_or(&s.reference);
        if self
            .resolved
            .iter()
            .any(|(n, at)| n == name && at.elapsed() < Duration::from_secs(15))
        {
            return true;
        }
        let found = self.items.iter().position(|r| {
            (s.quote_evidence.is_some() && r.evidence == s.quote_evidence)
                || (r.heard == s.trigger_text && !r.heard.is_empty())
                || r.choices
                    .iter()
                    .any(|c| c.reference == *name && c.translation == s.translation)
        });
        let i = found.unwrap_or_else(|| {
            if self.items.len() >= 4 {
                self.items.pop();
            }
            self.items.push(Item {
                heard: s.trigger_text.clone(),
                evidence: s.quote_evidence.clone(),
                reason: if s.quote_evidence.is_some() {
                    "Similar wording"
                } else {
                    "Possible reference"
                },
                ..Default::default()
            });
            self.items.len() - 1
        });
        let item = &mut self.items[i];
        if item.busy || item.corrected || item.ids.contains(&s.id) {
            return true;
        }
        if item.ids.len() < 200 {
            item.ids.push(s.id.clone());
        }
        if let Some(hit) = item
            .choices
            .iter_mut()
            .find(|c| c.reference == *name && c.translation == s.translation)
        {
            for v in &s.verses {
                if !hit.verses.contains(v) {
                    hit.verses.push(v.clone())
                }
            }
        } else if item.choices.len() < 5 {
            let hit = ScriptureResult {
                reference: name.clone(),
                verses: s.verses.clone(),
                translation: s.translation.clone(),
            };
            let same = live
                .and_then(|v| v.rsplit_once(':'))
                .is_some_and(|(ch, _)| {
                    s.reference
                        .rsplit_once(':')
                        .is_some_and(|(other, _)| other == ch)
                });
            if same && !item.editing && !(i == 0 && self.armed) {
                item.choices.insert(0, hit);
                item.reason = "Current chapter";
            } else {
                item.choices.push(hit)
            }
        }
        true
    }
}
impl Booth {
    pub(super) fn check_missed(&mut self, result: &TranscriptResult, cx: &mut Context<Self>) {
        if !self.service_open()
            || matches!(
                self.automation.context_speech,
                kairo_domain::settings::ContextSpeech::Off
                    | kairo_domain::settings::ContextSpeech::Observe
            )
        {
            return;
        }
        let text = result.text.trim().to_lowercase();
        if ![
            "give me ",
            "turn to ",
            "please read ",
            "show me ",
            "let me start from ",
            "verse ",
            "read from ",
        ]
        .iter()
        .any(|s| text.starts_with(s))
            || !(text.contains("verse ") || text.contains("chapter ") || text.contains(':'))
        {
            return;
        }
        let heard = result.text.clone();
        let id = result.id.clone();
        self.reviews.missed = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let _ = this.update(cx, |b, cx| {
                if b.service_open()
                    && b.segments
                        .iter()
                        .rev()
                        .take(6)
                        .any(|s| s.id == id && s.highlights.is_empty())
                    && !b.reviews.visible()
                {
                    b.reviews.items.push(Item {
                        heard,
                        reason: "Check reference",
                        ..Default::default()
                    });
                    cx.notify();
                }
            });
        }));
    }
    pub(super) fn review_line(&mut self, heard: String, cx: &mut Context<Self>) {
        if self
            .reviews
            .items
            .first()
            .is_some_and(|r| r.busy || r.editing)
        {
            return;
        }
        self.reviews.missed = None;
        if let Some(i) = self.reviews.items.iter().position(|r| r.heard == heard) {
            self.reviews.items.swap(0, i);
        } else {
            self.reviews.items.insert(
                0,
                Item {
                    heard: heard.clone(),
                    reason: "From transcript",
                    ..Default::default()
                },
            );
            self.reviews.items.truncate(4);
        }
        self.reviews.armed = true;
        cx.emit(BoothEvent::FocusReview);
        self.search_review(heard, false, cx);
    }
    pub(super) fn search_review(&mut self, query: String, editing: bool, cx: &mut Context<Self>) {
        let Some(item) = self.reviews.items.first_mut() else {
            return;
        };
        if query.trim().is_empty() {
            item.error = Some("Enter a reference or a few words.".into());
            cx.notify();
            return;
        }
        if item.busy {
            return;
        }
        let learned = self
            .reviews
            .learned
            .get(&key(&item.heard))
            .filter(|(_, n)| *n >= 2 && !editing && !item.heard.trim().is_empty());
        let recalled = learned.is_some();
        let query = learned.map(|(q, _)| q.clone()).unwrap_or(query);
        item.busy = true;
        item.error = None;
        item.editing = false;
        self.reviews.generation += 1;
        let token = self.reviews.generation;
        let call = BoothCall::ReviewSearch {
            query: query.clone(),
            translation: self.default_translation.clone(),
            current: self.projection.as_ref().map(|p| p.0.clone()),
            editing,
        };
        self.call(call, cx, move |b, result, cx| {
            if token != b.reviews.generation {
                return;
            }
            let Some(r) = b.reviews.items.first_mut() else {
                return;
            };
            r.busy = false;
            let failed = result.is_err();
            let mut hits = match result {
                Ok(BoothAnswer::Results(v)) => v,
                _ => vec![],
            };
            hits.retain(|v| !v.verses.is_empty());
            hits.truncate(5);
            if hits.is_empty() {
                r.error = Some(
                    if failed {
                        "Search failed. Try again."
                    } else {
                        "No match. Edit the reference to try again."
                    }
                    .into(),
                );
                r.editing = true;
                cx.emit(BoothEvent::EditReview(query));
            } else {
                r.choices = hits;
                r.selected = 0;
                r.corrected = editing;
                cx.emit(BoothEvent::FocusReview);
                b.reviews.armed = true;
                r.reason = if recalled {
                    "Previous correction"
                } else if editing {
                    "Edited reference"
                } else {
                    "Search results"
                };
            }
        });
        cx.notify();
    }
    fn edit_review(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.reviews.items.first_mut() else {
            return;
        };
        if r.busy {
            return;
        }
        self.reviews.armed = true;
        r.editing = true;
        cx.emit(BoothEvent::EditReview(
            r.choices
                .get(r.selected)
                .map(|c| c.reference.clone())
                .unwrap_or_else(|| r.heard.clone()),
        ));
        cx.notify()
    }
    fn finish_review(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let Some(r) = self.reviews.items.first() else {
            return;
        };
        if confirmed
            && r.corrected
            && let Some(hit) = r.choices.get(r.selected)
        {
            let entry = self.reviews.learned.entry(key(&r.heard)).or_default();
            if entry.0 != hit.reference {
                *entry = (hit.reference.clone(), 0)
            }
            entry.1 += 1;
        }
        for c in &r.choices {
            if self.reviews.resolved.len() >= 16 {
                self.reviews.resolved.remove(0);
            }
            self.reviews
                .resolved
                .push((c.reference.clone(), Instant::now()));
        }
        for id in &r.ids {
            self.fire(BoothCall::Dismiss(id.clone()), cx);
        }
        self.reviews.advance();
        cx.notify();
    }
    fn accept_review(&mut self, queue: bool, cx: &mut Context<Self>) {
        let Some(r) = self.reviews.items.first_mut() else {
            return;
        };
        if r.busy || r.editing {
            return;
        }
        let Some(hit) = r.choices.get(r.selected).cloned() else {
            return;
        };
        if hit.verses.is_empty() {
            return;
        }
        if queue {
            self.enqueue_results(vec![hit], cx);
            self.finish_review(true, cx);
            return;
        }
        r.busy = true;
        let token = self.reviews.generation;
        let s = manual_suggestion(
            format!("review-{}", self.next_stamp()),
            hit.reference,
            hit.verses,
            hit.translation,
        );
        let slide = single_verse_suggestion(&s);
        self.call(
            BoothCall::PresentDirectly(slide.clone()),
            cx,
            move |b, answer, cx| {
                if token != b.reviews.generation {
                    return;
                }
                if answer.is_ok() {
                    b.go_live(&slide.reference, &joined(&slide));
                    if s.verses.len() > 1 {
                        b.enqueue_results(
                            vec![ScriptureResult {
                                reference: s.reference,
                                verses: s.verses,
                                translation: s.translation,
                            }],
                            cx,
                        )
                    }
                    b.finish_review(true, cx)
                } else if let Some(r) = b.reviews.items.first_mut() {
                    r.busy = false;
                    r.error = Some("Couldn’t present. Try again.".into())
                }
            },
        );
        cx.notify()
    }
    fn cycle_review(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(r) = self.reviews.items.first_mut()
            && !r.busy
            && !r.choices.is_empty()
        {
            let len = r.choices.len();
            r.selected = (r.selected + if back { len - 1 } else { 1 }) % len;
            self.reviews.armed = true;
            cx.emit(BoothEvent::FocusReview);
            cx.notify()
        }
    }
    fn select_review(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(r) = self.reviews.items.first_mut()
            && !r.busy
            && i < r.choices.len()
        {
            r.selected = i;
            self.reviews.armed = true;
            cx.emit(BoothEvent::FocusReview);
            cx.notify()
        }
    }
    fn review_key(&mut self, key: &str, m: &KeyModifiers, cx: &mut Context<Self>) -> bool {
        if !self.reviews.visible() {
            return false;
        }
        if !self.reviews.armed || m.meta || m.ctrl || m.shift || m.alt {
            return false;
        }
        if self.reviews.items[0].busy || m.repeat {
            return matches!(key, "enter" | "escape" | "e" | "up" | "down");
        }
        match key {
            "up" | "down" => self.cycle_review(key == "up", cx),
            "enter" => self.accept_review(false, cx),
            "e" => self.edit_review(cx),
            "escape" => self.finish_review(false, cx),
            _ => return false,
        }
        true
    }
}
impl Booth {
    pub(super) fn reset_reviews(&mut self) {
        self.reviews = Reviews {
            generation: self.reviews.generation + 1,
            ..Default::default()
        };
    }
}

pub(super) fn panel(
    booth: &Entity<Booth>,
    input: &Entity<InputState>,
    focus: &gpui_kit::FocusHandle,
    compact: bool,
    cx: &App,
) -> Option<AnyElement> {
    let b = booth.read(cx);
    let r = b.reviews.items.first()?;
    let k = *cx.kairo();
    let hit = r.choices.get(r.selected);
    let count = b.reviews.items.len();
    let title = if count > 1 {
        format!("Needs review · {count}")
    } else {
        "Needs review".into()
    };
    let close = booth.clone();
    let edit = booth.clone();
    let cancel = booth.clone();
    let cycle = booth.clone();
    let present = booth.clone();
    let queue = booth.clone();
    let search = booth.clone();
    let field = input.clone();
    let heard = r.heard.clone();
    let editing = r.editing;
    let armed = b.reviews.armed;
    // Side by side there is room to compare every match; stacked, step through them.
    let list = !compact && !editing && r.choices.len() > 1;
    let choices: Vec<AnyElement> = if list {
        r.choices
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let pick = booth.clone();
                let on = i == r.selected;
                h_flex()
                    .id(gpui_kit::SharedString::from(format!("review-choice-{i}")))
                    .test_support()
                    .min_w_0()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |s| s.bg(k.accent(Step::S500)).text_color(k.on_accent))
                    .when(!on, |s| s.hover(|s| s.bg(k.surface_line)))
                    .on_click(move |_, _, cx| pick.update(cx, |b, cx| b.select_review(i, cx)))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(c.reference.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(text::MICRO.size)
                            .child(c.translation.clone()),
                    )
                    .into_any_element()
            })
            .collect()
    } else {
        Vec::new()
    };
    let activate = booth.clone();
    let keys = booth.clone();
    let target = focus.clone();
    let pane = v_flex()
        .id("scripture-review")
        .test_support()
        .key_context("ScriptureReview")
        .track_focus(focus)
        .on_key_down(move |e, window, cx| {
            if target.is_focused(window)
                && keys.update(cx, |b, cx| {
                    b.review_key(&e.keystroke.key, &KeyModifiers::from(e), cx)
                })
            {
                cx.stop_propagation();
                window.prevent_default();
            }
        })
        .focus(|s| s.border_color(k.accent(Step::S400)))
        .flex_shrink_0()
        .w_full()
        .min_w_0()
        .gap_3()
        .px_4()
        .py_3()
        .when(compact, |s| s.gap_1().px_3().py_2())
        .bg(k.surface_rail)
        .border_b_1()
        .border_color(k.surface_line)
        .text_size(px(12.))
        .text_color(k.text_primary)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_color(k.text(TextStep::T400))
                        .child(r.reason),
                )
                .child(
                    icon_button("review-dismiss", KairoIcon::X, "Dismiss review", cx)
                        .disabled(r.busy)
                        .on_click(move |_, _, cx| {
                            close.update(cx, |b, cx| b.finish_review(false, cx))
                        }),
                ),
        )
        .child(
            div()
                .id("review-heard")
                .test_support()
                .min_w_0()
                .line_clamp(if compact { 2 } else { 3 })
                .text_ellipsis()
                .text_size(text::SM.size)
                .line_height(text::SM.line_height)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    activate.update(cx, |b, cx| {
                        b.reviews.armed = true;
                        cx.emit(BoothEvent::FocusReview);
                        cx.notify()
                    })
                })
                .text_color(k.text(TextStep::T400))
                .tooltip(super::widgets::tip(r.heard.clone()))
                .child(format!("“{}”", r.heard)),
        )
        .when_some(r.error.clone(), |s, e| s.child(div().child(e)))
        .when(editing, |s| s.child(Input::new(input).small()))
        .when(!editing, |s| {
            s.when_some(hit, |s, h| {
                let preview = h.verses.first().map(|v| v.text.clone()).unwrap_or_default();
                s.when(!list, |s| {
                    s.child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.))
                                    .child(h.reference.clone()),
                            )
                            .child(
                                div()
                                    .text_size(text::MICRO.size)
                                    .text_color(k.accent(Step::S300))
                                    .child(h.translation.clone()),
                            )
                            .when(!list && r.choices.len() > 1, |s| {
                                s.child(
                                    secondary_button(
                                        "review-next",
                                        format!("{} of {} ›", r.selected + 1, r.choices.len()),
                                        cx,
                                    )
                                    .xsmall()
                                    .tooltip("Next possible match")
                                    .disabled(r.busy)
                                    .on_click(
                                        move |_, _, cx| {
                                            cycle.update(cx, |b, cx| b.cycle_review(false, cx))
                                        },
                                    ),
                                )
                            }),
                    )
                })
                .when(list, |s| s.child(v_flex().gap_0p5().children(choices)))
                .child(
                    div()
                        .id("review-preview")
                        .min_w_0()
                        .text_size(text::BASE.size)
                        .line_height(text::BASE.line_height)
                        .line_clamp(if compact { 2 } else { 6 })
                        .text_ellipsis()
                        .tooltip(super::widgets::tip(preview.clone()))
                        .child(preview),
                )
            })
        })
        .child(
            h_flex()
                .mt_1()
                .gap_1()
                .items_center()
                .when(editing, |s| {
                    s.child(
                        secondary_button("review-cancel", "Cancel", cx)
                            .small()
                            .on_click(move |_, _, cx| {
                                cancel.update(cx, |b, cx| {
                                    if let Some(r) = b.reviews.items.first_mut() {
                                        r.editing = false;
                                        r.error = None;
                                    }
                                    cx.emit(BoothEvent::FocusReview);
                                    cx.notify()
                                })
                            }),
                    )
                })
                .when(!editing, |s| {
                    s.child(
                        secondary_button("review-edit", "Edit", cx)
                            .small()
                            .disabled(r.busy)
                            .on_click(move |_, _, cx| edit.update(cx, |b, cx| b.edit_review(cx))),
                    )
                })
                .child(div().flex_1())
                .map(|s| {
                    if editing || hit.is_none() {
                        s.child(
                            primary_button(
                                "review-find",
                                if r.busy {
                                    "Searching…"
                                } else {
                                    "Find scripture"
                                },
                                cx,
                            )
                            .small()
                            .disabled(r.busy)
                            .on_click(move |_, _, cx| {
                                let q = if editing {
                                    field.read(cx).value().to_string()
                                } else {
                                    heard.clone()
                                };
                                search.update(cx, |b, cx| b.search_review(q, editing, cx))
                            }),
                        )
                    } else {
                        s.child(
                            secondary_button("review-queue", "Queue", cx)
                                .small()
                                .disabled(r.busy)
                                .on_click(move |_, _, cx| {
                                    queue.update(cx, |b, cx| b.accept_review(true, cx))
                                }),
                        )
                        .child(
                            primary_button("review-present", "Present", cx)
                                .small()
                                .disabled(r.busy || hit.is_none_or(|h| h.verses.is_empty()))
                                .on_click(move |_, _, cx| {
                                    present.update(cx, |b, cx| b.accept_review(false, cx))
                                }),
                        )
                    }
                }),
        )
        // Shortcuts only work once the review is selected, so only say so then.
        .when(armed && !editing && !compact && hit.is_some(), |s| {
            s.child(
                div()
                    .id("review-keys")
                    .test_support()
                    .text_size(text::MICRO.size)
                    .text_color(k.text(TextStep::T600))
                    .child(if r.choices.len() > 1 {
                        "↑↓ Choose · Return Present · E Edit · Esc Dismiss"
                    } else {
                        "Return Present · E Edit · Esc Dismiss"
                    }),
            )
        });
    Some(kairo_ui_kit::motion::pop_in(
        pane,
        "review-arrival",
        kairo_ui_kit::motion::From::Above,
        cx,
    ))
}
