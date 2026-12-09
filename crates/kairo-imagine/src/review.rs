//! Local composition checks use the same typesetter and painted background as the preview.
use kairo_scene::color::Rgba;
use kairo_scene::{Rect, SlideScene, analyse, rasterize};
use serde::{Deserialize, Serialize};
use tiny_skia::{Paint, Pixmap, Transform};

use crate::ImagineError;
use crate::deck::{self, Content, DeckTheme, Frame, HEIGHT, Mark, WIDTH};

const CANVAS: Rect = Rect {
    x: 0.,
    y: 0.,
    width: WIDTH as f32,
    height: HEIGHT as f32,
};
const BLACK: Rgba = Rgba::new(0, 0, 0, 255);
const WHITE: Rgba = Rgba::new(255, 255, 255, 255);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    corrections: Vec<Correction>,
    issues: Vec<Issue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Correction {
    text: usize,
    rect: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<f32>,
    backdrop: Option<Backdrop>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Backdrop {
    rect: [f32; 4],
    dark: bool,
}

impl Backdrop {
    fn color(&self) -> Rgba {
        if self.dark { BLACK } else { WHITE }
    }

    fn mark(&self) -> Mark {
        Mark::Rect {
            rect: unpack(self.rect),
            fill: self.color(),
            radius: 0.,
        }
    }

    fn paint(&self, canvas: &mut Pixmap) {
        let [x, y, width, height] = self.rect;
        if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, width, height) {
            let c = self.color();
            let mut paint = Paint::default();
            paint.set_color_rgba8(c.r, c.g, c.b, c.a);
            canvas.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Overflow,
    Collision,
    Contrast,
}

impl Issue {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overflow => "Some text may be clipped.",
            Self::Collision => "Some text overlaps other text or artwork.",
            Self::Contrast => "Some text is difficult to read against its background.",
        }
    }
}

impl Review {
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.corrections.is_empty() && self.issues.is_empty()
    }

    /// Reuse the preview's composition adjustments for editable PowerPoint.
    pub(crate) fn apply(&self, marks: &mut Vec<Mark>) {
        for correction in &self.corrections {
            let frame = marks
                .iter_mut()
                .filter_map(text_frame_mut)
                .nth(correction.text);
            if let Some(frame) = frame {
                if let Some(rect) = correction.rect {
                    frame.rect = unpack(rect);
                }
                if let Some(size) = correction.size {
                    frame.size = size;
                }
            }
        }
        // The compositor paints all text above shapes and pictures. Write
        // backdrops in that same order, just before the editable text.
        if self.corrections.iter().any(|c| c.backdrop.is_some()) {
            let (graphics, text): (Vec<_>, Vec<_>) = std::mem::take(marks)
                .into_iter()
                .partition(|mark| !matches!(mark, Mark::Text(_)));
            *marks = graphics;
            marks.extend(
                self.corrections
                    .iter()
                    .filter_map(|c| c.backdrop.as_ref().map(Backdrop::mark)),
            );
            marks.extend(text);
        }
    }
}

fn text_frame(mark: &Mark) -> Option<&Frame> {
    match mark {
        Mark::Text(frame) => Some(frame),
        _ => None,
    }
}

fn text_frame_mut(mark: &mut Mark) -> Option<&mut Frame> {
    match mark {
        Mark::Text(frame) => Some(frame),
        _ => None,
    }
}

fn pack(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.width, r.height]
}

fn unpack([x, y, width, height]: [f32; 4]) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn right(r: Rect) -> f32 {
    r.x + r.width
}
fn bottom(r: Rect) -> f32 {
    r.y + r.height
}

fn contains(outer: Rect, inner: Rect, slack: f32) -> bool {
    inner.x >= outer.x - slack
        && inner.y >= outer.y - slack
        && right(inner) <= right(outer) + slack
        && bottom(inner) <= bottom(outer) + slack
}

fn overlaps(a: Rect, b: Rect) -> bool {
    right(a).min(right(b)) - a.x.max(b.x) > 2. && bottom(a).min(bottom(b)) - a.y.max(b.y) > 2.
}

fn scene(frame: &Frame) -> SlideScene {
    SlideScene {
        frame: (WIDTH, HEIGHT),
        boxes: vec![deck::text_box(frame)],
    }
}

struct Measured {
    size: f32,
    lines: Vec<Rect>,
    overflow: bool,
    contrast: bool,
}

fn measure(frame: &Frame, canvas: &Pixmap) -> Measured {
    let scene = scene(frame);
    let layout = analyse(&scene).remove(0);
    let overflow = layout.overflows
        || layout
            .line_bounds
            .iter()
            .any(|&line| !contains(CANVAS, line, 2.) || !contains(frame.rect, line, 2.));
    let mut opaque = 0_usize;
    let mut dim = 0_usize;
    let minimum = if layout.size >= 48. { 3. } else { 4.5 };
    if let Some(raster) = rasterize(&scene) {
        for (i, glyph) in raster.pixels.as_chunks::<4>().0.iter().enumerate() {
            if glyph[3] == 0 || u16::from(glyph[3]) * 255 < u16::from(frame.color.a) * 230 {
                continue;
            }
            let x = raster.x as usize + i % raster.width as usize;
            let y = raster.y as usize + i / raster.width as usize;
            let bg = canvas.pixels()[y * WIDTH as usize + x];
            let background = Rgba::new(bg.red(), bg.green(), bg.blue(), 255);
            if deck::contrast(visible_ink(frame.color, background), background) < minimum {
                dim += 1;
            }
            opaque += 1;
        }
    }
    // Ignore a few pixels of incidental texture or decoration.
    Measured {
        size: layout.size,
        lines: layout.line_bounds,
        overflow,
        contrast: dim > 0 && dim * 20 >= opaque,
    }
}

fn visible_ink(ink: Rgba, background: Rgba) -> Rgba {
    let alpha = u16::from(ink.a);
    let blend =
        |fg, bg| ((u16::from(fg) * alpha + u16::from(bg) * (255 - alpha) + 127) / 255) as u8;
    Rgba::new(
        blend(ink.r, background.r),
        blend(ink.g, background.g),
        blend(ink.b, background.b),
        255,
    )
}

fn collision(lines: &[Rect], obstacles: &[Rect]) -> bool {
    lines
        .iter()
        .any(|&line| obstacles.iter().any(|&obstacle| overlaps(line, obstacle)))
}

fn obstacles(art: &[Rect], measures: &[Measured], text: usize) -> Vec<Rect> {
    art.iter()
        .copied()
        .chain(
            measures
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != text)
                .flat_map(|(_, m)| m.lines.iter().copied()),
        )
        .collect()
}

fn backdrop(lines: &[Rect], blocked: &[Rect], ink: Rgba) -> Option<Backdrop> {
    let left = lines.iter().map(|r| r.x).reduce(f32::min)?;
    let top = lines.iter().map(|r| r.y).reduce(f32::min)?;
    let right = lines.iter().copied().map(right).reduce(f32::max)?;
    let bottom = lines.iter().copied().map(bottom).reduce(f32::max)?;
    let x = (left - 8.).floor().max(0.);
    let y = (top - 6.).floor().max(0.);
    let rect = Rect {
        x,
        y,
        width: (right + 8.).ceil().min(CANVAS.width) - x,
        height: (bottom + 6.).ceil().min(CANVAS.height) - y,
    };
    (!collision(&[rect], blocked)).then_some(Backdrop {
        rect: pack(rect),
        dark: deck::contrast(visible_ink(ink, BLACK), BLACK)
            >= deck::contrast(visible_ink(ink, WHITE), WHITE),
    })
}

/// Try a small local reflow or backdrop once and review the resulting slide.
pub(crate) fn render(
    theme: &DeckTheme,
    content: &Content,
    background: Option<&[u8]>,
    art: Option<&[u8]>,
) -> Result<(Vec<u8>, Review), ImagineError> {
    let (page, mut marks) = deck::compose(theme, content);
    let mut canvas = deck::paint_background(page, &marks, background, art)?;
    let review = inspect(&mut marks, &mut canvas);
    let png = deck::draw_text(canvas, &marks)?;
    Ok((png, review))
}

fn inspect(marks: &mut [Mark], canvas: &mut Pixmap) -> Review {
    // A full-slide picture is a background. A smaller picture has its own
    // content area, whereas shapes and cards may intentionally sit behind text.
    let art: Vec<_> = marks
        .iter()
        .filter_map(|m| match m {
            Mark::Picture { rect, .. } if *rect != CANVAS => Some(*rect),
            _ => None,
        })
        .collect();
    let mut review = Review::default();
    let mut applied_backdrops = Vec::new();
    let mut measures: Vec<_> = marks
        .iter()
        .filter_map(text_frame)
        .map(|frame| measure(frame, canvas))
        .collect();

    for (text, frame) in marks.iter_mut().filter_map(text_frame_mut).enumerate() {
        let blocked = obstacles(&art, &measures, text);
        let measured = &mut measures[text];
        let mut rect = None;
        if measured.overflow || collision(&measured.lines, &blocked) {
            let original = frame.rect;
            for candidate in local_boxes(original) {
                if !contains(CANVAS, candidate, 0.) {
                    continue;
                }
                frame.rect = candidate;
                let reflow = measure(frame, canvas);
                if !reflow.overflow
                    && !collision(&reflow.lines, &blocked)
                    && !collision(&reflow.lines, &applied_backdrops)
                {
                    *measured = reflow;
                    rect = Some(pack(candidate));
                    break;
                }
            }
            if rect.is_none() {
                frame.rect = original;
            }
        }
        let backdrop = if measured.contrast && !measured.overflow {
            backdrop(&measured.lines, &blocked, frame.color)
                .filter(|backdrop| !collision(&[unpack(backdrop.rect)], &applied_backdrops))
        } else {
            None
        };
        if let Some(backdrop) = &backdrop {
            backdrop.paint(canvas);
            applied_backdrops.push(unpack(backdrop.rect));
        }
        // Start editable PowerPoint text at the same fitted size as the preview.
        // PowerPoint can continue to fit it when an operator changes the copy.
        let size = (measured.size + 0.5 < frame.size).then_some(measured.size);
        if let Some(size) = size {
            frame.size = size;
        }
        if rect.is_some() || size.is_some() || backdrop.is_some() {
            review.corrections.push(Correction {
                text,
                rect,
                size,
                backdrop,
            });
        }
    }

    let results = if review.corrections.is_empty() {
        measures
    } else {
        marks
            .iter()
            .filter_map(text_frame)
            .map(|frame| measure(frame, canvas))
            .collect()
    };
    if results.iter().any(|m| m.overflow) {
        review.issues.push(Issue::Overflow);
    }
    if results
        .iter()
        .enumerate()
        .any(|(i, m)| collision(&m.lines, &obstacles(&art, &results, i)))
    {
        review.issues.push(Issue::Collision);
    }
    if results.iter().any(|m| m.contrast) {
        review.issues.push(Issue::Contrast);
    }
    review
}

fn local_boxes(r: Rect) -> [Rect; 4] {
    [
        Rect {
            height: r.height + 40.,
            ..r
        },
        Rect {
            y: r.y - 40.,
            height: r.height + 40.,
            ..r
        },
        Rect { y: r.y + 48., ..r },
        Rect { y: r.y - 48., ..r },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_scene::{Align, Vertical};

    fn frame(rect: Rect, color: Rgba, text: &str) -> Frame {
        Frame {
            rect,
            paragraphs: vec![text.into()],
            size: 54.,
            weight: 750.,
            font: "Source Sans 3".into(),
            color,
            align: Align::Left,
            vertical: Vertical::Top,
            letter_spacing: 0.,
            line_height: 1.15,
        }
    }

    #[test]
    fn contrast_is_checked_on_the_painted_surface_and_corrected_in_export() {
        let area = Rect {
            x: 100.,
            y: 100.,
            width: 900.,
            height: 160.,
        };
        let text = Mark::Text(frame(area, WHITE, "Name the giver"));
        // An intentional card beneath the text is not a collision.
        let card = Mark::Rect {
            rect: area,
            fill: BLACK,
            radius: 0.,
        };
        let mut good = vec![card, text.clone()];
        let mut canvas = deck::paint_background(WHITE, &good, None, None).unwrap();
        let review = inspect(&mut good, &mut canvas);
        assert_eq!(review, Review::default());

        let mut bad = vec![text.clone()];
        let mut canvas = deck::paint_background(WHITE, &bad, None, None).unwrap();
        assert!(measure(text_frame(&text).unwrap(), &canvas).contrast);
        let review = inspect(&mut bad, &mut canvas);
        assert!(review.issues().is_empty());
        let mut exported = vec![text.clone()];
        review.apply(&mut exported);
        assert!(matches!(exported[0], Mark::Rect { fill: BLACK, .. }));
        assert_eq!(exported[1], text);
        let exported_canvas = deck::paint_background(WHITE, &exported, None, None).unwrap();
        assert_eq!(canvas.data(), exported_canvas.data());
    }

    #[test]
    fn an_overfull_title_can_reflow_but_persistent_overflow_and_overlap_are_reported() {
        let area = Rect {
            x: 100.,
            y: 100.,
            width: 250.,
            height: 26.,
        };
        let text = frame(area, WHITE, "The gift");
        let mut marks = vec![Mark::Text(text.clone())];
        let mut canvas = deck::paint_background(BLACK, &marks, None, None).unwrap();
        let review = inspect(&mut marks, &mut canvas);
        assert!(review.issues().is_empty());
        let mut replay = vec![Mark::Text(text)];
        review.apply(&mut replay);
        assert_eq!(replay, marks);

        let long = "One line much longer than this text box can display. ".repeat(25);
        let frame = frame(area, WHITE, &long);
        assert!(measure(&frame, &canvas).overflow);
        let issues = inspect(
            &mut [Mark::Text(frame.clone()), Mark::Text(frame)],
            &mut canvas,
        );
        assert!(issues.issues().contains(&Issue::Overflow));
        assert!(issues.issues().contains(&Issue::Collision));
    }
}
