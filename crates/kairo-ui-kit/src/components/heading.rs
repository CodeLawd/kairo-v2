//! The one heading over a group of rows or controls in a sidebar or panel.

use gpui_kit::{App, Div, FontWeight, ParentElement, SharedString, Styled, div};

use crate::KairoThemeExt;
use crate::tokens::{TextStep, text};

/// Small semibold capitals. Pass the words in normal case; the caller adds
/// padding and any trailing buttons.
pub fn section_heading(label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(text::LABEL.size)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.kairo().text(TextStep::T400))
        .child(label.into().to_uppercase())
}
