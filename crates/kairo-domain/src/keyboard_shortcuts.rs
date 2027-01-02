//! Operator shortcut matching and display labels.

use crate::settings::{ShortcutBindings, ShortcutCommand};

pub struct ShortcutDefinition {
    pub id: ShortcutCommand,
    pub label: &'static str,
    pub group: &'static str,
    pub defaults: &'static [&'static str],
}

pub const SHORTCUT_COMMANDS: [ShortcutDefinition; 7] = [
    ShortcutDefinition {
        id: ShortcutCommand::Search,
        label: "Focus search",
        group: "Navigation",
        defaults: &["Mod+k"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Previous,
        label: "Previous suggestion / page",
        group: "Navigation",
        defaults: &["ArrowLeft", "ArrowUp", "PageUp"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Next,
        label: "Next suggestion / page",
        group: "Navigation",
        defaults: &["ArrowRight", "ArrowDown", "PageDown"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Approve,
        label: "Present selected suggestion",
        group: "Live commands",
        defaults: &["Space", "Enter"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Dismiss,
        label: "Dismiss top suggestion",
        group: "Live commands",
        defaults: &["Escape"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Clear,
        label: "Clear live text",
        group: "Live commands",
        defaults: &["Backspace", "Delete"],
    },
    ShortcutDefinition {
        id: ShortcutCommand::Auto,
        label: "Toggle auto mode",
        group: "Live commands",
        defaults: &["Mod+a"],
    },
];

/// The browser `KeyboardEvent.key` for a GPUI key name, so presses match the
/// strings stored in `display.shortcuts`.
pub fn browser_key(key: &str) -> String {
    match key {
        "left" => "ArrowLeft".into(),
        "right" => "ArrowRight".into(),
        "up" => "ArrowUp".into(),
        "down" => "ArrowDown".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "space" => " ".into(),
        "enter" => "Enter".into(),
        "escape" => "Escape".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "tab" => "Tab".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        key if is_function_key(key, 'f') => key.to_uppercase(),
        key => key.into(),
    }
}

fn is_function_key(key: &str, prefix: char) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Whether any command is bound to F1, F2 and so on.
pub fn uses_function_keys(bindings: &ShortcutBindings) -> bool {
    SHORTCUT_COMMANDS
        .iter()
        .flat_map(|command| bindings_for(command.id, bindings))
        .any(|shortcut| {
            shortcut
                .rsplit('+')
                .next()
                .is_some_and(|key| is_function_key(key, 'F'))
        })
}

pub struct ShortcutKeyEvent<'a> {
    pub key: &'a str,
    pub meta_key: bool,
    pub ctrl_key: bool,
    pub alt_key: bool,
    pub shift_key: bool,
}

pub fn shortcut_from_event(event: &ShortcutKeyEvent<'_>) -> Option<String> {
    let key = match event.key {
        "Meta" | "Control" | "Alt" | "Shift" | "Dead" | "Unidentified" => return None,
        " " => "Space".into(),
        key if key.encode_utf16().count() == 1 => key.to_lowercase(),
        key => key.to_owned(),
    };
    Some(
        [
            if event.meta_key || event.ctrl_key {
                "Mod"
            } else {
                ""
            },
            if event.alt_key { "Alt" } else { "" },
            if event.shift_key { "Shift" } else { "" },
            &key,
        ]
        .into_iter()
        .filter(|key| !key.is_empty())
        .collect::<Vec<_>>()
        .join("+"),
    )
}

pub fn bindings_for(id: ShortcutCommand, bindings: &ShortcutBindings) -> Vec<&str> {
    let custom = match id {
        ShortcutCommand::Search => &bindings.search,
        ShortcutCommand::Previous => &bindings.previous,
        ShortcutCommand::Next => &bindings.next,
        ShortcutCommand::Approve => &bindings.approve,
        ShortcutCommand::Dismiss => &bindings.dismiss,
        ShortcutCommand::Clear => &bindings.clear,
        ShortcutCommand::Auto => &bindings.auto,
    };
    match custom {
        Some(keys) => keys.iter().map(String::as_str).collect(),
        None => SHORTCUT_COMMANDS
            .iter()
            .find(|command| command.id == id)
            .unwrap()
            .defaults
            .to_vec(),
    }
}

pub fn command_for_shortcut(
    shortcut: &str,
    bindings: &ShortcutBindings,
) -> Option<ShortcutCommand> {
    // Search comes last: its default moved to Mod+k, which an operator may
    // already have given to another command.
    SHORTCUT_COMMANDS
        .iter()
        .rev()
        .find(|command| bindings_for(command.id, bindings).contains(&shortcut))
        .map(|command| command.id)
}

pub fn shortcut_label(shortcut: &str) -> String {
    shortcut
        .split('+')
        .map(|key| match key {
            "Mod" => "⌘ / Ctrl".into(),
            "ArrowLeft" => "←".into(),
            "ArrowRight" => "→".into(),
            "ArrowUp" => "↑".into(),
            "ArrowDown" => "↓".into(),
            "PageUp" => "Page Up".into(),
            "PageDown" => "Page Down".into(),
            key if key.encode_utf16().count() == 1 => key.to_uppercase(),
            key => key.into(),
        })
        .collect::<Vec<String>>()
        .join(" + ")
}
