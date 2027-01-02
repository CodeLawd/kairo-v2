# Kairo design system

Kairo is run by volunteers and professionals while a congregation watches the
result. The interface exists to answer three questions at a glance: what is on
the screens, what goes next, and did my last press work. Everything else stays
quiet.

The system is called **Clear signal**. Its rules live in code, in
`crates/kairo-ui-kit`; this file explains them. When the two disagree, the code
is right and this file needs a fix. General desktop rules come from the GPUI Kit
design guides; this file covers what is particular to Kairo.

See it live: `cargo run -p kairo-ui-kit --bin kairo-gallery`.

## Principles

1. **Red means live.** Nothing else is red-filled. Not delete, not recording,
   not errors.
2. **One accent.** Blue is for what you picked and what you can do. Pages do not
   have their own colours.
3. **Say it in words.** Every state has a word or a shape as well as a colour.
4. **Never claim what has not happened.** "Live" appears when the screens took
   it. Until then it says "Sending…"; if it failed, "Not sent".
5. **Live controls answer now.** Going live, clearing and selecting have no
   animation. Nothing waits for one.
6. **Structure from alignment, not boxes.** Panels, headings and hairlines
   before cards. No box inside a box.
7. **Every element earns its place.** No decorative badge, no repeated title, no
   sentence explaining a control that is already clear.

## States

Use the pieces in `components::status`. Do not draw these by hand.

| State | Looks like | Code |
| --- | --- | --- |
| Live | Red 2 px frame (`live_edge`), `live_tint()` fill, solid "Live" badge | `live_badge` |
| Selected | Blue fill, `row_selected()` | |
| Live and selected | Red frame and badge; live wins the fill | |
| Next | Neutral outline tag "Next", with the key that sends it | `next_tag`, `key_cap` |
| Sending | "Sending…" in grey | `sending` |
| Not sent | Amber triangle and "Not sent", with Retry | `not_sent` |
| Fault | Amber triangle, what is wrong, and what to do | `warning_label` |
| On / off | Filled dot / hollow ring, with the word | |
| Disabled | Lower opacity, and a tooltip if the reason is not obvious | |

The frame around a thing that can go live is always drawn, transparent when it
is not live, so going live moves nothing.

Whether a screen is really showing comes from the output manager
(`GetOutputState`), never from the engine alone: the engine calls a screen with no
display ready, because it still draws the operator's preview.

"Next" marks exactly the item the next key press sends. If a press would do
nothing, nothing is marked.

## Colour

Read colours from `cx.kairo()`. No hex or `rgb()` outside `tokens.rs`.

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `surface_header`, `surface_rail` | `#0f1114` | `#e6e8ec` | Header, workspace rail, live panel |
| `surface` | `#181b20` | `#f7f8fa` | The page |
| `surface_secondary` | `#23262d` | `#ffffff` | Raised: dialogs, a panel beside the page |
| `surface_tertiary`, `surface_elevated` | steps up | steps up | Controls and their hover |
| `ink(a)` | white at `a` | black at `a` | Hairlines (.085), hover (.05), pressed (.10) |
| `text_primary`, `text(T200…T600)` | `#eceef2` down | `#15171b` up | Body T300, secondary T400, quiet T500 |
| `control_accent` | `#3d6fc4` | `#2f62b8` | Fill under white text |
| `accent(S300)` | `#8ab4ff` | `#1f57b8` | Accent words and icons |
| `live` | `#d6301f` | `#cf2a1a` | Live badge fill, under white text only |
| `live_edge` | `#f04438` | red | Live frame, dot and bar |
| `live_text` | `#ff9a8f` | `#b3200f` | Live words on a surface |
| `warning` | `#f0b849` | `#8a5a00` | Something to act on |

Text reads at 4.5:1 or better and the live frame at 3:1 in both appearances;
tests in `tokens.rs` hold this. `accent(S500)` under white text does not pass:
use `control_accent`.

Hues (`k.hue(..)`) are for content that is itself coloured: lyric sections, file
kinds, chart series. Never for chrome.

Destructive actions are neutral buttons with `danger_text` words. The confirm
dialog names the thing: **Delete "Roadmap"?** with a **Delete** button.

## Type

Inter, bundled. Sentence case everywhere, including section headings.

| Role | Token | Size / line | Use |
| --- | --- | --- | --- |
| Caption | `MICRO`, `LABEL` | 12 / 14–16 | Badges, counts, metadata |
| Body | `XS` | 13 / 18 | Most of the interface, panel titles (semibold) |
| Emphasis | `SM` | 14 / 21 | Verse and lyric text in lists |
| Title | `BASE` | 16 / 24 | References, dialog titles |
| Display | `XL` | 20 / 26 | Empty pages, onboarding |

Nothing is smaller than 12 px. Weights are regular, medium and semibold. Times
and counts that change use fixed-width digits where the column would jump.

## Space and size

4 px grid. Padding inside a panel is 12 or 14 px; between related controls 4 or
8; between groups 16.

| Thing | Size | Code |
| --- | --- | --- |
| Header | 52 | `metrics::header_height()` |
| Workspace rail | 72 | `metrics::rail_width()` |
| Panel header | 40 | `status::panel_header` |
| Section heading | 30 | `metrics::section_header_height()` |
| Control | 24, 28, 32 | `compact_size()`, `small()`, `kairo_size()` |
| Live panel | 380, 340 to 680 | `PanelSide::Right` |
| Transcript | 248, 180 to 420 | `PanelSide::Left` |

Radius: 4 small (tags, rows), 6 controls, 8 popovers, 12 dialogs. Round only for
dots, switches and avatars.

Shadow only for what floats: menus, popovers, dialogs. Panels are separated by a
surface step or a hairline, not both.

A page sidebar is the page's own colour with a hairline on its right, 200 to 480
wide and 280 by default. Every page shares the width (`PageSidebar`).

The window goes down to 960 × 600. Side panels give way before the content does.
A page sidebar narrows to keep 360 px for the page (`PageWidth`), and the chosen
width comes back with the room. A toolbar drops words before it drops controls.
On the Operator page the transcript becomes one line below the verses when they
would be narrower than 380 px.

## Icons

Kairo keeps its current set: Hugeicons for commands, Phosphor for navigation and
transport. Arrow up, arrow down, lock and loader are drawn by hand to match, in
`tools/generate-icons.cjs`. One icon means one thing. Sizes are 14 in a small button, 16 in the
header and in rows, 18 in the workspace rail, 20 to 28 in an empty state. Filled
icons are for the selected navigation item and transport.

An icon alone needs an accessible label and a tooltip. Live actions have words.

Iconsax was assessed and not adopted: its site and its packages state different
licence terms, and 36 of the 133 icons Kairo uses have no full match.

## Components

- **Commands** use `Button`. One `primary` per view, for what people came to do.
  `outline` for an action that must be found, `ghost` for the rest.
- **Cursor**: the arrow. The pointing hand is for links that leave the app.
- **Rows**: hairline between them, `ink(.05)` on hover, `row_selected()` when
  picked. Actions used in every service stay visible; rare ones may wait for the
  pointer, but must also be in a menu or on a key.
- **Header tools** use `ToolbarButton`: icon and word on one line. The one that
  clears the screens is outlined.
- **Tabs and short choices** use `SegmentedControl`.
- **Empty states** use `EmptyState`: a quiet icon with no circle, a few words,
  and the action if there is one.
- **Dialogs** use the modal frame: header, content, footer with the main action
  on the right. Escape closes and gives focus back.
- **Errors** go next to what failed and say what to do. An error must stay
  visible if its panel is folded.

## Motion

Durations are in `motion.rs`.

| Moment | In | Out |
| --- | --- | --- |
| Go live, clear, select, type | 0 | 0 |
| Hover, press | 90 ms | 90 ms |
| Menu, popover, tooltip | 150 ms | 100 ms |
| Dialog, sheet, panel | 200 ms | 150 ms |

Ease out on the way in. No bounce. No scale on hover. Animations can be
interrupted and never hold back input. With reduced motion, movement goes and a
short fade may stay.

Nothing loops while the app is idle. A pulsing dot redraws the whole page sixty
times a second for a whole service; a still dot says the same. A looping
indicator is allowed only while the operator is waiting for it.

## Performance

- A value that changes many times a second (input level, playback time, time on
  screen) lives in its own small view. It must not `notify` a page or the booth.
- Compare before `notify`. Same state, no redraw.
- Lists that can pass about a hundred rows are virtual.
- No file, network or database work in `render`.

## Words

Sentence case. Name the object and the verb. `…` when a dialog follows and while
work runs. Use these names and no others:

| Say | Not |
| --- | --- |
| Live | On air, On screen, Presenting |
| Next, on one item; “Up next” names a list of choices | Queued next |
| Sending… / Not sent | Pushing, Failed |
| Clear | Blank, Remove from screen |
| Queue | Up next list, Playlist (a playlist is a saved thing) |
| Screens | Outputs, Displays (in the interface) |

## Access

- Every command works from the keyboard and shows a focus ring
  (`focus_ring()`).
- Single-key shortcuts belong to the page that shows them. They do nothing while
  a field, dialog or another page has the focus.
- A held key acts once.
- Targets are at least 24 × 24.
- Roles and labels are set on everything that is not a stock component.

## Before you call it done

Look at the running app, not the code: dark and light, 960 × 600 and a large
window, keyboard only, something live, something failed, and an empty list.
