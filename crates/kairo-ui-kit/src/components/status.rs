//! How an item says where it stands with the screens: the Live badge, the
//! Next tag, the key that sends it, and a send under way or failed. Each says
//! it in words, so colour is never the only sign.

use crate::icons::KairoIcon;
use crate::theme::KairoThemeExt;
use crate::tokens::{TextStep, metrics, radius, text};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, Div, FontWeight, ParentElement, SharedString, Styled, div, px};

fn tag(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .gap_1()
        .h(px(18.))
        .px_1p5()
        .rounded(radius::sm())
        .text_size(text::MICRO.size)
        .line_height(text::MICRO.line_height)
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .text_color(cx.kairo().text_primary)
}

/// "Live" on solid red: this is on the screens now. The only red fill.
pub fn live_badge(cx: &App) -> Div {
    let k = cx.kairo();
    tag(cx)
        .bg(k.live)
        .text_color(k.white)
        .child(div().size(px(6.)).rounded_full().bg(k.white))
        .child("Live")
}

/// "Next" in an outline: the item the next press sends.
pub fn next_tag(cx: &App) -> Div {
    tag(cx)
        .border_1()
        .border_color(cx.kairo().text(TextStep::T500))
        .child("Next")
}

/// A key, drawn as its cap.
pub fn key_cap(key: impl Into<SharedString>, cx: &App) -> Div {
    let k = cx.kairo();
    tag(cx)
        .justify_center()
        .min_w(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .bg(k.ink(0.085))
        .text_color(k.text(TextStep::T400))
        .child(key.into())
}

/// "Sending…", until the screens take it.
pub fn sending(cx: &App) -> Div {
    tag(cx)
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.kairo().text(TextStep::T400))
        .child("Sending…")
}

/// "Not sent": the send failed and the screens did not change.
pub fn not_sent(cx: &App) -> Div {
    warning_label("Not sent", cx)
}

/// An amber sign and words, for a fault the operator can act on.
pub fn warning_label(label: impl Into<SharedString>, cx: &App) -> Div {
    let amber = cx.kairo().warning;
    tag(cx)
        .px_0()
        .text_color(amber)
        .child(Icon::new(KairoIcon::AlertTriangle).size_3p5())
        .child(label.into())
}

/// A panel's title line. Panels side by side share its height and baseline.
pub fn panel_header(title: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .flex_none()
        .w_full()
        .h(metrics::panel_header_height())
        .px_3p5()
        .gap_2()
        .items_center()
        .child(
            div()
                .flex_shrink_0()
                .text_size(text::XS.size)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.kairo().text_primary)
                .child(title.into()),
        )
}
