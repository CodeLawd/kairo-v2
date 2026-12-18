//! "Also add to" and a playlist: the choice beside a song import.

use std::rc::Rc;

use gpui_kit::component::Disableable;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable, h_flex};
use gpui_kit::{App, Div, ParentElement, SharedString, Styled, div, px};

use crate::components::PopoverTriggerExt;
use crate::tokens::{TextStep, text};
use crate::{KairoIcon, KairoThemeExt};

/// Where imported songs go besides the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PlaylistPick {
    #[default]
    None,
    New,
    /// A playlist's id.
    List(String),
}

/// `lists` are ids and names.
pub fn playlist_picker(
    id: &'static str,
    lists: Vec<(String, SharedString)>,
    picked: &PlaylistPick,
    disabled: bool,
    on_pick: impl Fn(PlaylistPick, &mut App) + 'static,
    cx: &App,
) -> Div {
    let label: SharedString = match picked {
        PlaylistPick::None => "No playlist".into(),
        PlaylistPick::New => "New playlist".into(),
        PlaylistPick::List(id) => lists
            .iter()
            .find(|(list, _)| list == id)
            .map_or_else(|| "No playlist".into(), |(_, name)| name.clone()),
    };
    let picked = picked.clone();
    let on_pick = Rc::new(on_pick);
    h_flex()
        .min_w_0()
        .gap_2()
        .child(
            div()
                .flex_none()
                .text_size(text::SM.size)
                .text_color(cx.kairo().text(TextStep::T300))
                .child("Also add to"),
        )
        .child(
            Button::new(id)
                .cursor_pointer()
                .small()
                .max_w(px(220.))
                .label(label.clone())
                .child(Icon::new(KairoIcon::ChevronDown).size_3p5())
                .accessibility_label(SharedString::from(format!("Also add to: {label}")))
                .disabled(disabled)
                .popover_trigger()
                .dropdown_menu(move |mut menu, _, _| {
                    let item = |name: SharedString, pick: PlaylistPick| {
                        let on_pick = on_pick.clone();
                        PopupMenuItem::new(name)
                            .checked(pick == picked)
                            .on_click(move |_, _, cx| on_pick(pick.clone(), cx))
                    };
                    menu = menu
                        .scrollable(true)
                        .max_h(px(320.))
                        .item(item("No playlist".into(), PlaylistPick::None))
                        .item(item("New playlist".into(), PlaylistPick::New));
                    if !lists.is_empty() {
                        menu = menu.separator();
                    }
                    for (id, name) in &lists {
                        menu = menu.item(item(name.clone(), PlaylistPick::List(id.clone())));
                    }
                    menu
                }),
        )
}
