//! Lyrics as one scrolling column (`TextEffect::Scroll`): the slide on screen
//! where the theme puts it, the slide before it above and the one after it
//! below, both dimmed. The compositor glides one column into the next,
//! so what matters here is that two slides of a song are always the same
//! distance apart, whichever of them is current.

use crate::text::{TextRequest, TextTile};
use kairo_compositor::{Block, Content, Fill, Rect};
use kairo_domain::lyrics::slides::{LyricColumn, LyricSlide};
use kairo_scene::{BoxKind, ColoredLine, Fit, SlideScene, analyse};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Opacity by distance from the current slide; further ones are not drawn.
/// One slide either side: three on screen at most.
const DIM: [f32; 2] = [1.0, 0.45];
/// Space between two slides, in multiples of the font size.
const GAP: f32 = 0.8;

fn id(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// Everything the column draws, or `None` when the theme cannot be read.
pub fn blocks(
    request: &TextRequest,
    column: &LyricColumn,
    draw: &dyn Fn(&SlideScene) -> Option<TextTile>,
) -> Option<Vec<Block>> {
    let theme = request.theme()?;
    let verse = |slide: &LyricSlide| {
        let lines: Vec<ColoredLine> = slide
            .lines
            .iter()
            .enumerate()
            .map(|(i, text)| ColoredLine {
                text: text.clone(),
                color: slide.line_colors.get(i).cloned().flatten(),
            })
            .collect();
        SlideScene::build(&theme, "", &slide.lines.join("\n"), request.frame, &lines)
    };
    let mut scenes: Vec<SlideScene> = column.slides.iter().map(verse).collect();
    // A fitted verse fills its box. A column needs one size for the whole
    // song, small enough to leave room for a slide on either side.
    if theme.layout.auto_fit_text {
        let size = scenes
            .iter()
            .filter_map(|scene| {
                let mut scene = scene.clone();
                let b = scene.boxes.first_mut()?;
                let padding = 2.0 * b.padding;
                let third = padding + request.frame.1 as f32 / 3.0;
                b.rect.height = b.rect.height.min(third);
                analyse(&scene).first().map(|laid| laid.size)
            })
            .reduce(f32::min);
        for b in scenes.iter_mut().flat_map(|scene| &mut scene.boxes) {
            b.size = size.map_or(b.size, Fit::Fixed);
        }
    }

    let mut out = Vec::new();
    // What does not travel: the box behind the words and the reference line.
    let backdrop = scenes[column.index]
        .boxes
        .first()
        .and_then(|b| Some((b.rect, b.backdrop?)));
    if let Some((rect, color)) = backdrop {
        let a = f32::from(color.a) / 255.0;
        let channel = |c: u8| f32::from(c) / 255.0 * a;
        let content = Content {
            rect: Some(Rect::new(rect.x, rect.y, rect.width, rect.height)),
            ..Content::new(Fill::Solid([
                channel(color.r),
                channel(color.g),
                channel(color.b),
                a,
            ]))
        };
        out.push(Block::new(id("backdrop"), content, false));
    }
    let mut reference = SlideScene::build(&theme, &request.slide.reference, "", request.frame, &[]);
    reference.boxes.retain(|b| b.kind == BoxKind::Reference);
    if let Some(tile) = draw(&reference) {
        let key = id(("reference", &request.slide.reference));
        out.push(Block::new(key, tile.content(), false));
    }

    for b in scenes.iter_mut().flat_map(|scene| &mut scene.boxes) {
        b.backdrop = None;
    }
    // Where each slide's own layout has its words: top, bottom, font size.
    let laid = |index: usize| {
        let laid = analyse(&scenes[index]).into_iter().next()?;
        let top = laid.line_bounds.iter().map(|r| r.y).reduce(f32::min)?;
        let bottom = laid
            .line_bounds
            .iter()
            .map(|r| r.y + r.height)
            .reduce(f32::max)?;
        Some((top, bottom, laid.size))
    };
    let mut place = |index: usize, shift: f32, away: usize| {
        if let Some(tile) = draw(&scenes[index]) {
            let mut content = tile.content();
            content.opacity = DIM[away];
            if let Some(rect) = content.rect.as_mut() {
                rect.y += shift;
            }
            out.push(Block::new(id((&column.song, index)), content, true));
        }
    };
    let Some(current) = laid(column.index) else {
        return Some(out);
    };
    place(column.index, 0.0, 0);
    for down in [true, false] {
        let (mut top, mut bottom, mut size) = current;
        for away in 1..DIM.len() {
            let index = if down {
                column.index.checked_add(away)
            } else {
                column.index.checked_sub(away)
            };
            let Some(index) = index.filter(|i| *i < scenes.len()) else {
                break;
            };
            let Some(own) = laid(index) else {
                continue;
            };
            let gap = GAP * (size + own.2) / 2.0;
            let shift = if down {
                bottom + gap - own.0
            } else {
                top - gap - own.1
            };
            place(index, shift, away);
            (top, bottom, size) = (own.0 + shift, own.1 + shift, own.2);
        }
    }
    Some(out)
}
