//! A slide design as a Kairo theme. ProPresenter lists a slide's elements
//! front to back, in pixels of the slide; Kairo lists them back to front, in
//! percent of the frame.

use kairo_domain::overlay::{
    OverlayBackground, OverlayBackgroundType, OverlayBox, OverlayContentKind, OverlayElement,
    OverlayElementKind, OverlayTextAlign, OverlayTextStyle, OverlayTextTransform, OverlayTheme,
    OverlayVerticalAlign,
};
use kairo_domain::overlay_boxes::overlay_box;
use kairo_domain::overlay_defaults::{DEFAULT_OVERLAY_THEME, normalize_overlay_theme};
use kairo_domain::overlay_elements::create_overlay_element;
use serde_json::Value;

use crate::json::{at, list, num, text, words};
use crate::{Assets, Document, Theme};

/// The heights Kairo's pixel sizes are for.
const FRAME_HEIGHT: f64 = 1080.0;
const FRAME_WIDTH: f64 = 1920.0;
/// Room for a reference such as "1 Thessalonians 5:16-18 (KJV)".
const REFERENCE_CHARS: f64 = 24.0;
/// A single line of text, as a multiple of its font size.
const NATURAL_LINE: f64 = 1.2;

/// The slides made for lyrics or scripture. Titles, lists and quotes have
/// boxes Kairo would leave empty, so they stay behind.
pub fn themes(doc: &Document, assets: &Assets) -> Vec<Theme> {
    let path = doc.path.strip_suffix("/Theme").unwrap_or(&doc.path);
    let theme_name = path.replace('/', " ");
    let mut found: Vec<Theme> = Vec::new();
    for slide in list(&doc.root["slides"]) {
        let base = &slide["base_slide"];
        let slide_name = text(&slide["name"]).trim();
        let Some(kind) = kind_of(&theme_name, slide_name, base) else {
            continue;
        };
        let Some(theme) = theme(base, kind, assets) else {
            continue;
        };
        let wanted = match (slide_name, kind) {
            ("", OverlayContentKind::Lyrics) => format!("{theme_name}: Lyrics"),
            ("", OverlayContentKind::Scripture) => format!("{theme_name}: Scripture"),
            (name, _) => format!("{theme_name}: {name}"),
        };
        let mut name = wanted.clone();
        let mut copy = 2;
        while found.iter().any(|t| t.name == name) {
            name = format!("{wanted} {copy}");
            copy += 1;
        }
        found.push(Theme {
            id: format!("pp-{}", text(&base["uuid"]).to_lowercase()),
            name,
            kind,
            theme,
        });
    }
    found
}

fn kind_of(theme: &str, slide: &str, base: &Value) -> Option<OverlayContentKind> {
    let has = |haystack: &str, word: &str| haystack.to_lowercase().contains(word);
    let boxes = text_boxes(base);
    let named = |word: &str| boxes.iter().any(|b| has(text(&b.1["name"]), word));
    let scripture = ["scripture", "passage", "reference"]
        .iter()
        .any(|word| has(slide, word) || named(word));
    if boxes.is_empty() {
        None
    } else if scripture {
        Some(OverlayContentKind::Scripture)
    } else if has(slide, "lyric") || named("lyric") || (has(theme, "lyric") && boxes.len() == 1) {
        Some(OverlayContentKind::Lyrics)
    } else {
        None
    }
}

/// The elements that hold text, with their place in the slide's list.
fn text_boxes(base: &Value) -> Vec<(usize, &Value)> {
    list(&base["elements"])
        .iter()
        .enumerate()
        // Bit 2 marks a text box; a shape can hold words too.
        .filter(|(_, e)| {
            e["info"].as_u64().unwrap_or_default() & 2 != 0 || !words(&e["element"]).is_empty()
        })
        .map(|(i, e)| (i, &e["element"]))
        .filter(|(_, e)| e["hidden"] != true)
        .collect()
}

/// `None` when the slide has no box for the words.
pub fn theme(base: &Value, kind: OverlayContentKind, assets: &Assets) -> Option<OverlayTheme> {
    let frame = Frame {
        width: num(at(base, "size.width")).filter(|w| *w > 0.0)?,
        height: num(at(base, "size.height")).filter(|h| *h > 0.0)?,
    };
    let boxes = text_boxes(base);
    let is_reference = |e: &Value| text(&e["name"]).to_lowercase().contains("reference");
    let largest = |wanted: &dyn Fn(&Value) -> bool| {
        boxes
            .iter()
            .filter(|(_, e)| wanted(e))
            // `rev`: the first of equals.
            .rev()
            .max_by(|a, b| area(a.1).total_cmp(&area(b.1)))
            .copied()
    };
    let scripture = kind == OverlayContentKind::Scripture;
    let reference = if scripture {
        boxes.iter().find(|(_, e)| is_reference(e)).copied()
    } else {
        None
    };
    let named_for_words = |e: &Value| {
        let name = text(&e["name"]).to_lowercase();
        ["verse", "passage", "scripture", "lyric"]
            .iter()
            .any(|word| name.contains(word))
    };
    let (main_index, main) = largest(&|e| !is_reference(e) && named_for_words(e))
        .or_else(|| largest(&|e| !scripture || !is_reference(e)))?;

    let mut theme = DEFAULT_OVERLAY_THEME.clone();
    // ProPresenter's boxes hold the words edge to edge.
    theme.layout.padding_px = 0.0;
    style(&mut theme.verse, main, &frame);
    theme.reference.show = reference.is_some();
    if let Some((_, reference)) = reference {
        style(&mut theme.reference.text, reference, &frame);
    }
    // ProPresenter lets words run over their box, Kairo cuts them off there:
    // give the box room for them. Verses vary too much in length for that
    // alone, so scripture also fits its words, as do boxes out of room.
    let resizes = num(at(main, "text.scale_behavior")).is_some_and(|s| (2.0..=4.0).contains(&s));
    if reference.is_some() {
        widen(&mut theme.reference.text, REFERENCE_CHARS);
        room(&mut theme.reference.text, 1.0);
        stop_above(&mut theme.verse.frame, &theme.reference.text.frame);
    }
    let lines = room(&mut theme.verse, if scripture { 3.0 } else { 4.0 });
    theme.layout.auto_fit_text = scripture || resizes || lines < 2.0;
    theme.background.kind = OverlayBackgroundType::Transparent;
    if base["draws_background_color"] == true
        && let Some((color, alpha)) = color(&base["background_color"])
    {
        theme.background.kind = OverlayBackgroundType::Color;
        theme.background.color = color;
        theme.background.opacity = alpha;
    }

    let elements = list(&base["elements"]);
    let front_words = reference.map_or(main_index, |(i, _)| i.min(main_index));
    let mut drawn = Vec::new();
    for (index, raw) in elements.iter().enumerate().rev() {
        let raw = &raw["element"];
        if raw["hidden"] == true {
            continue;
        }
        // Words other than the verse and its reference are samples.
        let holds_words = boxes.iter().any(|(i, _)| *i == index);
        if holds_words && index != main_index && reference.is_none_or(|(i, _)| i != index) {
            continue;
        }
        if drawn.is_empty() && background(&mut theme.background, raw, &frame, assets) {
            continue;
        }
        if let Some(mut element) = element(raw, &frame, assets, &format!("pp-{index}")) {
            element.above_text = !holds_words && index < front_words;
            // The plate a reference stands on follows it.
            if reference.is_some_and(|(i, _)| i == index)
                && element.kind == OverlayElementKind::Rectangle
            {
                element.frame = theme.reference.text.frame.clone();
            }
            drawn.push(element);
        }
    }
    theme.elements = drawn;
    let raw = serde_json::to_value(&theme).ok()?;
    Some(normalize_overlay_theme(Some(&raw)))
}

/// Grows a box too low for `lines`, keeping the words where they stand.
/// Returns the lines it holds.
fn room(style: &mut OverlayTextStyle, lines: f64) -> f64 {
    let line = style.font_size_px * style.line_height / FRAME_HEIGHT * 100.0;
    let want = line * lines;
    let b = &mut style.frame;
    if b.height_pct < want {
        let (top, bottom) = (b.y_pct, b.y_pct + b.height_pct);
        let middle = (top + bottom) / 2.0;
        let (from, to) = match style.vertical_align {
            OverlayVerticalAlign::Top => (top, (top + want).min(100.0)),
            OverlayVerticalAlign::Bottom => ((bottom - want).max(0.0), bottom),
            OverlayVerticalAlign::Middle => {
                let half = (want / 2.0).min(middle).min(100.0 - middle);
                (middle - half, middle + half)
            }
        };
        (b.y_pct, b.height_pct) = (from.min(top), to.max(bottom) - from.min(top));
    }
    b.height_pct / line
}

/// Grows a box too narrow for one line of `chars`, away from the side the
/// words stand against.
fn widen(style: &mut OverlayTextStyle, chars: f64) {
    let want = (style.font_size_px * 0.6 + style.letter_spacing_px) * chars / FRAME_WIDTH * 100.0;
    let b = &mut style.frame;
    if b.width_pct < want {
        let (left, right) = (b.x_pct, b.x_pct + b.width_pct);
        let from = match style.align {
            OverlayTextAlign::Center => (left + right - want) / 2.0,
            OverlayTextAlign::Right => right - want,
            OverlayTextAlign::Left | OverlayTextAlign::Justify => left,
        };
        b.x_pct = from.max(0.0);
        b.width_pct = want.min(100.0 - b.x_pct);
    }
}

/// Ends the verse where the reference under it starts.
fn stop_above(verse: &mut OverlayBox, reference: &OverlayBox) {
    let apart = reference.x_pct >= verse.x_pct + verse.width_pct
        || reference.x_pct + reference.width_pct <= verse.x_pct;
    let below = reference.y_pct > verse.y_pct + verse.height_pct / 2.0;
    if !apart && below && reference.y_pct < verse.y_pct + verse.height_pct {
        verse.height_pct = reference.y_pct - verse.y_pct;
    }
}

struct Frame {
    width: f64,
    height: f64,
}

impl Frame {
    /// Slide pixels to the pixels Kairo sizes text in.
    fn px(&self, value: f64) -> f64 {
        value * FRAME_HEIGHT / self.height
    }

    /// The part of a rectangle the frame shows, in percent.
    fn visible(&self, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Option<OverlayBox> {
        let (x0, y0) = (x0.max(0.0), y0.max(0.0));
        let (x1, y1) = (x1.min(self.width), y1.min(self.height));
        (x1 > x0 && y1 > y0).then(|| {
            overlay_box(
                x0 / self.width * 100.0,
                y0 / self.height * 100.0,
                (x1 - x0) / self.width * 100.0,
                (y1 - y0) / self.height * 100.0,
            )
        })
    }
}

/// Left, top, right, bottom in slide pixels.
fn rect(element: &Value) -> (f64, f64, f64, f64) {
    let get = |path| num(at(element, path)).unwrap_or_default();
    let (x, y) = (get("bounds.origin.x"), get("bounds.origin.y"));
    (
        x,
        y,
        x + get("bounds.size.width"),
        y + get("bounds.size.height"),
    )
}

fn area(element: &Value) -> f64 {
    let (x0, y0, x1, y1) = rect(element);
    (x1 - x0) * (y1 - y0)
}

/// `#rrggbb` and the alpha.
fn color(raw: &Value) -> Option<(String, f64)> {
    let part = |key| num(&raw[key]).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        part("red")?,
        part("green")?,
        part("blue")?
    );
    Some((hex, num(&raw["alpha"]).unwrap_or(1.0)))
}

/// A gradient's first and last colours.
fn gradient_ends(gradient: &Value) -> Option<(&Value, &Value)> {
    let stops = list(&gradient["stops"]);
    Some((&stops.first()?["color"], &stops.last()?["color"]))
}

/// shortcut: shapes and text take one colour, the middle of the gradient;
/// draw the gradient once Kairo's elements can.
fn gradient_middle(gradient: &Value) -> Option<(String, f64)> {
    let (first, last) = gradient_ends(gradient)?;
    let mid = |key: &str| Some((num(&first[key])? + num(&last[key])?) / 2.0);
    color(&serde_json::json!({
        "red": mid("red")?, "green": mid("green")?, "blue": mid("blue")?,
        "alpha": mid("alpha").unwrap_or(1.0),
    }))
}

enum Fill {
    None,
    Color(String, f64),
    /// A file, and whether it moves.
    Media(String, bool),
}

fn fill(element: &Value, assets: &Assets) -> Fill {
    let kind = at(element, "fill.FillType");
    if at(element, "fill.enable") != true {
        return Fill::None;
    }
    let plain = match text(&kind["__tag"]) {
        "color" => color(&kind["color"]),
        "gradient" => gradient_middle(&kind["gradient"]),
        "media" => return media(&kind["media"], assets),
        _ => None,
    };
    plain.map_or(Fill::None, |(color, alpha)| Fill::Color(color, alpha))
}

fn media(raw: &Value, assets: &Assets) -> Fill {
    let Some(path) = assets.file(raw) else {
        return Fill::None;
    };
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let moves = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => false,
        "mp4" | "mov" | "m4v" | "webm" | "mkv" => true,
        // Vector animations and the like, which Kairo cannot play.
        _ => return Fill::None,
    };
    Fill::Media(path.to_string_lossy().into_owned(), moves)
}

/// Takes the rearmost element as the theme's background when it fills the
/// frame. `false` leaves it to be drawn as an element.
fn background(
    background: &mut OverlayBackground,
    raw: &Value,
    frame: &Frame,
    assets: &Assets,
) -> bool {
    let (x0, y0, x1, y1) = rect(raw);
    let covers = x0 <= 1.0 && y0 <= 1.0 && x1 >= frame.width - 1.0 && y1 >= frame.height - 1.0;
    let plain = num(&raw["rotation"]).unwrap_or_default() == 0.0
        && num(at(raw, "path.shape.type")) == Some(1.0)
        && at(raw, "stroke.enable") != true;
    if !covers || !plain {
        return false;
    }
    let opacity = num(&raw["opacity"]).unwrap_or(1.0);
    let gradient = at(raw, "fill.FillType.gradient");
    if at(raw, "fill.enable") == true
        && let Some(((from, alpha), (to, _))) =
            gradient_ends(gradient).and_then(|(a, b)| Some((color(a)?, color(b)?)))
    {
        background.kind = OverlayBackgroundType::Gradient;
        background.color = from;
        background.color2 = Some(to);
        // ProPresenter turns anticlockwise from the right, CSS clockwise
        // from the top.
        let angle = num(&gradient["angle"]).unwrap_or_default();
        background.angle_deg = Some((90.0 - angle).rem_euclid(360.0));
        background.opacity = alpha * opacity;
        return true;
    }
    match fill(raw, assets) {
        Fill::None => return false,
        Fill::Color(color, alpha) => {
            background.kind = OverlayBackgroundType::Color;
            background.color = color;
            background.opacity = alpha * opacity;
        }
        Fill::Media(path, moves) => {
            background.kind = if moves {
                OverlayBackgroundType::Video
            } else {
                OverlayBackgroundType::Image
            };
            background.media_path = Some(path);
            background.media_loop = Some(true);
            background.opacity = opacity;
        }
    }
    true
}

/// A shape, picture or video. `None` when nothing of it would show.
fn element(raw: &Value, frame: &Frame, assets: &Assets, id: &str) -> Option<OverlayElement> {
    let fill = fill(raw, assets);
    let stroke = if at(raw, "stroke.enable") == true {
        color(at(raw, "stroke.color"))
    } else {
        None
    };
    let rotation = num(&raw["rotation"]).unwrap_or_default();
    let (x0, y0, x1, y1) = rect(raw);
    let inside = x0 >= -1.0 && y0 >= -1.0 && x1 <= frame.width + 1.0 && y1 <= frame.height + 1.0;
    let upright = rotation == 0.0;
    let rectangle = num(at(raw, "path.shape.type")) == Some(1.0);

    let mut element = if let Fill::Media(path, moves) = &fill {
        let kind = if *moves {
            OverlayElementKind::Video
        } else {
            OverlayElementKind::Image
        };
        let mut element = create_overlay_element(kind, Some(path), id, None);
        element.frame = frame.visible((x0, y0, x1, y1))?;
        element.rotation_deg = (rotation + 180.0).rem_euclid(360.0) - 180.0;
        let flip = num(&raw["flipMode"]).unwrap_or_default() as u8;
        element.flip_x = flip & 1 != 0;
        element.flip_y = flip & 2 != 0;
        element
    } else if matches!(fill, Fill::None) && stroke.is_none() {
        return None;
    } else if rectangle && upright && (inside || stroke.is_none()) {
        let mut element = create_overlay_element(OverlayElementKind::Rectangle, None, id, None);
        element.frame = frame.visible((x0, y0, x1, y1))?;
        element
    } else {
        outline(raw, frame, id)?
    };
    match &fill {
        Fill::Color(color, alpha) => {
            element.fill = color.clone();
            element.fill_opacity = *alpha;
        }
        Fill::None => element.fill_opacity = 0.0,
        Fill::Media(..) => {}
    }
    element.stroke.enabled = stroke.is_some();
    if let Some((color, alpha)) = stroke {
        element.stroke.color = color;
        element.stroke.opacity = alpha;
        element.stroke.width_px = frame.px(num(at(raw, "stroke.width")).unwrap_or_default());
    }
    element.opacity = num(&raw["opacity"]).unwrap_or(1.0);
    Some(element)
}

/// Any other shape, as a pen path. Kairo keeps boxes inside the frame, so
/// the box is the part that shows and the path runs past its edges.
fn outline(raw: &Value, frame: &Frame, id: &str) -> Option<OverlayElement> {
    let points = list(at(raw, "path.points"));
    let (x0, y0, x1, y1) = rect(raw);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (sin, cos) = num(&raw["rotation"])
        .unwrap_or_default()
        .to_radians()
        .sin_cos();
    let flip = num(&raw["flipMode"]).unwrap_or_default() as u8;
    // A point of the unit square, flipped and turned about the box's centre.
    let place = |p: &Value| {
        let unit = |key: &str, flipped: bool| {
            let v = num(&p[key]).unwrap_or_default();
            if flipped { 1.0 - v } else { v }
        };
        let x = x0 + unit("x", flip & 1 != 0) * (x1 - x0) - cx;
        let y = y0 + unit("y", flip & 2 != 0) * (y1 - y0) - cy;
        (cx + x * cos - y * sin, cy + x * sin + y * cos)
    };
    let placed: Vec<_> = points
        .iter()
        .map(|p| {
            (
                p["curved"] == true,
                place(&p["point"]),
                place(&p["q0"]),
                place(&p["q1"]),
            )
        })
        .collect();
    let mut bounds = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (_, at, ..) in &placed {
        bounds = (
            bounds.0.min(at.0),
            bounds.1.min(at.1),
            bounds.2.max(at.0),
            bounds.3.max(at.1),
        );
    }
    let visible = frame.visible(bounds)?;
    let local = |(x, y): (f64, f64)| {
        format!(
            "{:.2} {:.2}",
            (x / frame.width * 100.0 - visible.x_pct) / visible.width_pct * 100.0,
            (y / frame.height * 100.0 - visible.y_pct) / visible.height_pct * 100.0
        )
    };
    let closed = at(raw, "path.closed") == true;
    let mut path = format!("M{}", local(placed.first()?.1));
    let last = if closed {
        placed.len()
    } else {
        placed.len() - 1
    };
    for i in 0..last {
        let (from, to) = (&placed[i], &placed[(i + 1) % placed.len()]);
        if from.0 || to.0 {
            // Leaves by the first point's `q1`, arrives by the next one's `q0`.
            let leave = if from.0 { from.3 } else { from.1 };
            let arrive = if to.0 { to.2 } else { to.1 };
            path += &format!(" C{} {} {}", local(leave), local(arrive), local(to.1));
        } else {
            path += &format!(" L{}", local(to.1));
        }
    }
    if closed {
        path += " Z";
    }
    let mut element = create_overlay_element(OverlayElementKind::Path, None, id, None);
    element.frame = visible;
    element.path = Some(path);
    Some(element)
}

/// A text box's place and type, onto Kairo's defaults.
fn style(style: &mut OverlayTextStyle, raw: &Value, frame: &Frame) {
    if let Some(visible) = frame.visible(rect(raw)) {
        style.frame = visible;
    }
    let look = at(raw, "text.attributes");
    let get = |path: &str| num(at(look, path));
    let (family, weight) = font(&look["font"]);
    if !family.is_empty() {
        style.font_family = format!("'{family}', sans-serif");
    }
    style.font_weight = weight;
    if let Some(size) = get("font.size") {
        style.font_size_px = frame.px(size);
    }
    let fill = &look["fill"];
    let (color_hex, alpha) = color(at(fill, "text_solid_fill"))
        .or_else(|| color(at(fill, "text_solid_fill.color")))
        .or_else(|| gradient_middle(at(fill, "text_gradient_fill.gradient")))
        .unwrap_or_else(|| ("#ffffff".into(), 1.0));
    style.color = color_hex;
    style.color_opacity = alpha * num(&raw["opacity"]).unwrap_or(1.0);
    let multiple = get("paragraph_style.line_height_multiple").filter(|m| *m > 0.0);
    style.line_height = multiple.unwrap_or(1.0) * NATURAL_LINE;
    style.letter_spacing_px = frame.px(get("kerning").unwrap_or_default());
    style.align = match get("paragraph_style.alignment").map(|a| a as u8) {
        Some(1) => OverlayTextAlign::Right,
        Some(2) => OverlayTextAlign::Center,
        // Kairo drops the end of justified lines, so they go to the left too.
        _ => OverlayTextAlign::Left,
    };
    style.vertical_align = match num(at(raw, "text.vertical_alignment")).map(|a| a as u8) {
        Some(0) => OverlayVerticalAlign::Top,
        Some(2) => OverlayVerticalAlign::Bottom,
        _ => OverlayVerticalAlign::Middle,
    };
    style.text_transform = match get("capitalization").map(|c| c as u8) {
        // Small capitals have no match; all capitals is the nearest.
        Some(1 | 2) => OverlayTextTransform::Uppercase,
        Some(3 | 4) => OverlayTextTransform::Capitalize,
        _ => OverlayTextTransform::None,
    };
    let width = get("stroke_width").unwrap_or_default().abs();
    style.outline.enabled = width > 0.0;
    if let Some((color, alpha)) = color(&look["stroke_color"]).filter(|_| width > 0.0) {
        style.outline.width_px = frame.px(width);
        style.outline.color = color;
        style.outline.opacity = alpha;
    }
    let shadow = at(raw, "text.shadow");
    style.shadow.enabled = shadow["enable"] == true;
    if style.shadow.enabled {
        let offset = frame.px(num(&shadow["offset"]).unwrap_or_default());
        let (sin, cos) = num(&shadow["angle"])
            .unwrap_or_default()
            .to_radians()
            .sin_cos();
        style.shadow.x_px = offset * cos;
        style.shadow.y_px = -offset * sin;
        style.shadow.blur_px = frame.px(num(&shadow["radius"]).unwrap_or_default());
        style.shadow.opacity = num(&shadow["opacity"]).unwrap_or(1.0);
        if let Some((color, _)) = color(&shadow["color"]) {
            style.shadow.color = color;
        }
    }
}

/// The family and weight. Older documents only have the PostScript name,
/// such as `HelveticaNeue-Bold`.
fn font(raw: &Value) -> (String, f64) {
    let (base, face) = text(&raw["name"])
        .split_once('-')
        .unwrap_or((text(&raw["name"]), ""));
    let family = match text(&raw["family"]) {
        "" => {
            let base = base.trim_end_matches("MT").trim_end_matches("PS");
            let mut spaced = String::new();
            let mut lower = false;
            for c in base.chars() {
                if lower && c.is_uppercase() {
                    spaced.push(' ');
                }
                lower = c.is_lowercase();
                spaced.push(c);
            }
            spaced
        }
        family => family.to_owned(),
    };
    let face = face.to_lowercase();
    let weight = [
        ("ultralight", 200.0),
        ("thin", 100.0),
        ("light", 300.0),
        ("medium", 500.0),
        ("semibold", 600.0),
        ("demi", 600.0),
        ("heavy", 800.0),
        ("extrabold", 800.0),
        ("black", 900.0),
        ("bold", 700.0),
    ]
    .iter()
    .find(|(name, _)| face.contains(name))
    .map_or(if raw["bold"] == true { 700.0 } else { 400.0 }, |w| w.1);
    (family, weight)
}
