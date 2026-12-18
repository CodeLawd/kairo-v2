//! `.pref-group` (`index.css`): grouped rows as in macOS System Settings.
//! One rounded box per group, rows split by a faint line inset from both
//! sides. Used by Settings, Screens and the operator's program panels.

use crate::theme::KairoThemeExt;
use crate::tokens::{TextStep, metrics, radius, text};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

/// A settings box: rows divided by inset hairlines.
#[derive(IntoElement, Default)]
pub struct PrefGroup {
    rows: Vec<AnyElement>,
    dim: bool,
}

impl PrefGroup {
    /// An empty group.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a row.
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// Adds rows.
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows
            .extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// `.pref-group-dim`: the group sits on the darker workspace surface, so
    /// its fill is `surface` and the line drops a step to stay faint.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }
}

impl RenderOnce for PrefGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = cx.kairo();
        let fill = if self.dim {
            k.surface
        } else {
            k.surface_secondary
        };
        let line = k.pref_line(self.dim);
        v_flex()
            .rounded(radius::xl())
            .bg(fill)
            .overflow_hidden()
            .children(self.rows.into_iter().enumerate().map(|(ix, row)| {
                div()
                    .relative()
                    .when(ix > 0, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(metrics::pref_line_inset())
                                .right(metrics::pref_line_inset())
                                .h_px()
                                .bg(line),
                        )
                    })
                    .child(row)
            }))
    }
}

/// A titled group: the heading and description above one grouped box.
pub fn group(
    title: Option<&str>,
    description: Option<&str>,
    rows: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let k = cx.kairo();
    v_flex()
        .gap_2()
        .when_some(title, |this, title| {
            this.child(
                v_flex()
                    .px_0p5()
                    .child(
                        div()
                            .id(SharedString::from(format!("pref-group-{title}")))
                            .role(Role::Heading)
                            .text_size(text::LABEL.size)
                            .text_color(k.text(TextStep::T500))
                            .child(title.to_owned()),
                    )
                    .when_some(description, |this, d| {
                        this.child(
                            div()
                                .mt_0p5()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T500))
                                .child(d.to_owned()),
                        )
                    }),
            )
        })
        .child(PrefGroup::new().rows(rows))
        .into_any_element()
}

fn label_block(label: &str, hint: Option<SharedString>, cx: &App) -> AnyElement {
    let k = cx.kairo();
    v_flex()
        .min_w_0()
        .child(
            div()
                .text_size(text::XS.size)
                .line_height(text::XS.line_height)
                .text_color(k.text_primary)
                .child(label.to_owned()),
        )
        .when_some(hint, |this, hint| {
            this.child(
                div()
                    .mt_0p5()
                    .text_size(text::LABEL.size)
                    .line_height(text::XS.line_height)
                    .text_color(k.text(TextStep::T500))
                    .child(hint),
            )
        })
        .into_any_element()
}

/// A row: label and hint on the left, the control on the right.
pub fn row(
    label: &str,
    hint: Option<impl Into<SharedString>>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    h_flex()
        .min_h(px(44.))
        .items_center()
        .justify_between()
        .gap_3()
        .px(px(14.))
        .py_2()
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(label_block(label, hint.map(Into::into), cx)),
        )
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

/// A stacked row: label and hint, then the control under them.
pub fn stacked(
    label: &str,
    hint: Option<impl Into<SharedString>>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    v_flex()
        .gap_2()
        .px(px(14.))
        .py(px(10.))
        .child(label_block(label, hint.map(Into::into), cx))
        .child(control)
        .into_any_element()
}

/// A switch (`Toggle`).
pub fn toggle(
    cx: &App,
    id: impl Into<ElementId>,
    label: &str,
    checked: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    Switch::new(id)
        .when(cx.kairo().appearance.is_dark(), |switch| {
            switch.color(cx.kairo().accent(crate::tokens::Step::S300))
        })
        .checked(checked)
        .accessibility_label(label.to_owned())
        .on_change(move |value, window, cx| on_change(*value, window, cx))
}
