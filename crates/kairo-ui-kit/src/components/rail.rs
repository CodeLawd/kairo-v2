//! A workspace-rail item: the mark with its name underneath, the whole column
//! clickable. Grey at rest so the rail stays quiet; the accent marks the one
//! that is open.

use crate::icons::KairoIcon;
use crate::theme::KairoThemeExt;
use crate::tokens::{Step, TextStep, radius, text};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
    transparent_black,
};
use std::rc::Rc;
use std::sync::Arc;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One rail item.
#[derive(IntoElement)]
pub struct RailItem {
    id: ElementId,
    icon: KairoIcon,
    label: SharedString,
    active: bool,
    open: bool,
    compact: bool,
    on_click: Option<Handler>,
}

impl RailItem {
    /// An item for a tool.
    pub fn new(id: impl Into<ElementId>, icon: KairoIcon, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            active: false,
            open: false,
            compact: false,
            on_click: None,
        }
    }

    /// Icon only, for a rail too short for every name. The name stays the
    /// accessible label; the caller gives it a tooltip.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// The current workspace.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Its popover is open (`data-state=open`).
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The click handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// A rail item can open a popover (a menu): "selected" is "its
/// popover is open", the lifted look `open` gives.
impl gpui_kit::component::Selectable for RailItem {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }
    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for RailItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = *cx.kairo();
        let accent = k.accent(Step::S300);
        let lifted = self.active || self.open;
        let lift_id = ElementId::NamedChild(Arc::new(self.id.clone()), "lift".into());
        let selection = crate::motion::selection(lift_id, lifted, window, cx);
        v_flex()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_selected(self.active)
            .tab_index(0)
            .relative()
            .overflow_hidden()
            .w_full()
            .items_center()
            .justify_center()
            .gap_1()
            .h(px(50.))
            .rounded(radius::lg())
            .border_1()
            .px_0p5()
            .text_color(k.text(if lifted {
                TextStep::T200
            } else {
                TextStep::T500
            }))
            .border_color(transparent_black())
            .bg(selection)
            // Always attached: an item that stops tracking hover while active
            // keeps its hover after another is chosen.
            .hover(move |s| {
                if lifted {
                    s
                } else {
                    s.bg(k.ink(0.05)).text_color(k.text(TextStep::T200))
                }
            })
            .focus_visible(move |s| s.border_2().border_color(k.focus_ring()))
            .child(
                Icon::new(self.icon.fill())
                    .size(px(18.))
                    .when(lifted, |icon| icon.text_color(accent)),
            )
            .when(!self.compact, |this| {
                this.child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(text::MICRO.size)
                        .line_height(text::MICRO.line_height)
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .child(self.label),
                )
            })
            .when_some(self.on_click, |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}
