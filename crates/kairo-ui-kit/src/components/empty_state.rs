//! What a list or page shows when it holds nothing: what is missing, how it
//! fills up, and the command that fills it.

use crate::KairoThemeExt;
use crate::icons::KairoIcon;
use crate::tokens::{TextStep, text};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

/// An empty page (centred, with an icon) or, when `compact`, an empty list in
/// a sidebar or panel.
#[derive(IntoElement)]
pub struct EmptyState {
    id: &'static str,
    title: SharedString,
    icon: Option<KairoIcon>,
    body: Option<SharedString>,
    actions: Vec<AnyElement>,
    compact: bool,
}

impl EmptyState {
    /// A page's empty state.
    pub fn new(id: &'static str, title: impl Into<SharedString>) -> Self {
        Self {
            id,
            title: title.into(),
            icon: None,
            body: None,
            actions: Vec::new(),
            compact: false,
        }
    }

    /// The icon of what is missing.
    pub fn icon(mut self, icon: KairoIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// One sentence on what to do next.
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Adds a button. The main one comes last.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// For a sidebar or panel: smaller, and only as tall as its words.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = *cx.kairo();
        let compact = self.compact;
        let label = match &self.body {
            Some(body) => format!("{}. {body}", self.title),
            None => self.title.to_string(),
        };
        v_flex()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(label)
            .w_full()
            .items_center()
            .text_center()
            .map(|d| {
                if compact {
                    d.px_4().py_5()
                } else {
                    d.flex_1().h_full().min_h_0().justify_center().p_8()
                }
            })
            .children(self.icon.map(|icon| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(k.ink(0.07))
                    .text_color(k.text(TextStep::T300))
                    .map(|d| {
                        if compact {
                            d.size_9().mb_2().child(Icon::new(icon).size_4())
                        } else {
                            d.size_12().mb_4().child(Icon::new(icon).size_5())
                        }
                    })
            }))
            .child(
                div()
                    .max_w_full()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(k.text(TextStep::T200))
                    .text_size(if compact {
                        text::XS.size
                    } else {
                        text::SM.size
                    })
                    .child(self.title),
            )
            .children(self.body.map(|body| {
                div()
                    .mt_1()
                    .w_full()
                    .max_w(px(if compact { 240. } else { 340. }))
                    .text_color(k.text(TextStep::T400))
                    .text_size(if compact {
                        text::LABEL.size
                    } else {
                        text::XS.size
                    })
                    .child(body)
            }))
            .when(!self.actions.is_empty(), |d| {
                d.child(
                    h_flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .map(|d| if compact { d.mt_3() } else { d.mt_4() })
                        .children(self.actions),
                )
            })
    }
}
