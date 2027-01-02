//! Small pieces of the header and rail.

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::h_flex;
use gpui_kit::{
    AccessibleAction, AnyElement, App, ClickEvent, ElementId, Hsla, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder,
};
use kairo_ui_kit::KairoThemeExt;
use kairo_ui_kit::tokens::{TextStep, radius, text};
use std::rc::Rc;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Toggle = Rc<dyn Fn(&mut Window, &mut App)>;

/// How a header tool reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Ordinary.
    #[default]
    Default,
    /// Turned on.
    On,
}

/// A header tool: its icon and a short label on one line, the detail in the
/// tooltip and accessible name. Quiet until it is used.
#[derive(IntoElement)]
pub struct ToolbarButton {
    id: ElementId,
    coach: Option<&'static str>,
    label: SharedString,
    title: SharedString,
    icon: AnyElement,
    badge: Option<Hsla>,
    tone: Tone,
    disabled: bool,
    on_click: Option<Handler>,
    /// Opens a popover that handles the pointer itself; this toggles it for
    /// assistive technology, which presses without a pointer.
    popover: Option<Toggle>,
    selected: bool,
    outlined: bool,
    key_hint: Option<&'static str>,
}

impl ToolbarButton {
    /// A tool with an icon element.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        title: impl Into<SharedString>,
        icon: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            coach: None,
            label: label.into(),
            title: title.into(),
            icon: icon.into_any_element(),
            badge: None,
            tone: Tone::Default,
            disabled: false,
            on_click: None,
            popover: None,
            selected: false,
            outlined: false,
            key_hint: None,
        }
    }

    /// An outline, for the one tool that must be found at a glance.
    pub fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// The key that does the same, shown as a cap.
    pub fn key_hint(mut self, key: &'static str) -> Self {
        self.key_hint = Some(key);
        self
    }

    /// The trigger of a popover: a button whose click the popover handles.
    ///
    /// The popover opens on a mouse press, which VoiceOver and Narrator do
    /// not make, so `toggle` opens or closes it when they press the button.
    pub fn opens_popover(mut self, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.popover = Some(Rc::new(toggle));
        self
    }

    /// Marks the button as a coach-tour target.
    pub fn coach_anchor(mut self, name: &'static str) -> Self {
        self.coach = Some(name);
        self
    }

    /// A status dot on the icon's corner.
    pub fn badge(mut self, color: Hsla) -> Self {
        self.badge = Some(color);
        self
    }

    /// The tone.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Disables the tool.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The click handler. Without one the tool is a status.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl gpui_kit::component::Selectable for ToolbarButton {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for ToolbarButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = *cx.kairo();
        let interactive = (self.on_click.is_some() || self.popover.is_some()) && !self.disabled;
        let lifted = self.selected || self.tone == Tone::On;
        h_flex()
            .id(self.id)
            .test_support()
            .relative()
            .when_some(self.coach, |this, name| {
                this.child(kairo_ui_kit::coach::coach_anchor(name))
            })
            // Pressing a tool never drags the window. A popover trigger is
            // wrapped by its popover, which takes the press and stops it
            // before the drag layer; occluding here would hide the press from
            // the popover too, and the button would never open.
            .when(self.popover.is_none(), |this| this.occlude())
            .role(if self.on_click.is_some() || self.popover.is_some() {
                Role::Button
            } else {
                Role::Status
            })
            .aria_label(self.title.clone())
            .when(self.popover.is_some(), |this| {
                this.aria_expanded(self.selected)
            })
            .when(interactive, |this| this.tab_index(0))
            .flex_shrink_0()
            .items_center()
            .gap_1p5()
            .h_7()
            .px_2()
            .rounded(radius::base())
            .border_1()
            .border_color(if self.outlined {
                k.ink(0.14)
            } else {
                gpui_kit::transparent_black()
            })
            .text_color(k.text(if lifted {
                TextStep::T200
            } else {
                TextStep::T400
            }))
            .when(lifted, |this| this.bg(k.ink(0.1)))
            .when(self.disabled, |this| this.opacity(0.4))
            .when(interactive, |this| {
                this.hover(move |s| {
                    s.bg(k.ink(if lifted { 0.14 } else { 0.07 }))
                        .text_color(k.text(TextStep::T200))
                })
                .active(move |s| s.bg(k.ink(0.16)))
            })
            .focus_visible(move |s| s.border_color(k.focus_ring()))
            // Its open popover hangs right below; a tooltip would cover it.
            .when(!self.selected, |this| {
                let title = self.title.clone();
                this.tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                })
            })
            .child(div().relative().flex_none().child(self.icon).when_some(
                self.badge,
                |this, color| {
                    this.child(
                        div()
                            .absolute()
                            .top(gpui_kit::px(-3.))
                            .right(gpui_kit::px(-3.))
                            .size_2()
                            .rounded_full()
                            .bg(color)
                            .border_1()
                            .border_color(k.surface_header),
                    )
                },
            ))
            .child(
                div()
                    .max_w_40()
                    .truncate()
                    .text_size(text::XS.size)
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(self.label),
            )
            .when_some(self.key_hint, |this, key| {
                this.child(kairo_ui_kit::components::status::key_cap(key, cx))
            })
            .when_some(self.on_click.filter(|_| interactive), |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .when_some(self.popover.filter(|_| interactive), |this, toggle| {
                this.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                    toggle(window, cx)
                })
            })
    }
}
