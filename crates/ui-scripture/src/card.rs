//! One verse card (`VerseThemePreview` in the grid): the slide with the
//! whole projected theme (background, shapes and text; the checkerboard when
//! the background is transparent), and its reference and state under it. The
//! frame is always there, clear unless live or picked.
//! The Live monitor is the engine's own frame (076).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::StyledImage;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window, checkerboard, div, img, prelude::FluentBuilder, px, relative,
};
use kairo_core_gpui::thumbnails::{ElementPicture, element_picture};
use kairo_domain::overlay::{
    MediaFit, OverlayBackgroundType, OverlayElement, OverlayElementKind, OverlayTheme,
};
use kairo_ui_kit::components::status;
use kairo_ui_kit::tokens::{Step, TextStep, radius, text};
use kairo_ui_kit::{KairoIcon, KairoThemeExt};

/// The checkerboard square, as the live monitor draws it.
const SQUARE: f32 = 12.0;
/// The frame round a slide.
pub(crate) const FRAME: f32 = 2.0;
/// The line under a slide.
pub(crate) const LABEL_HEIGHT: f32 = 28.0;

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct VerseCard {
    id: ElementId,
    reference: SharedString,
    /// The slide's reference line (with the translation when shown).
    slide_reference: SharedString,
    /// `None`: "Verse text unavailable".
    text: Option<SharedString>,
    number: usize,
    width: Pixels,
    slide_height: Pixels,
    live: bool,
    current: bool,
    picked: bool,
    next: bool,
    sending: bool,
    failed: bool,
    background: crate::backend::CardBackground,
    on_click: Option<OnClick>,
    /// Drawn in the verse's and the reference's theme frames instead of
    /// their text, sized for the verse text given.
    layers: Option<EditLayers>,
    /// The slide's words as the output draws them, once drawn.
    words: Option<Arc<RenderImage>>,
    /// No frame, and no line under the slide.
    bare: bool,
}

impl VerseCard {
    pub fn new(id: impl Into<ElementId>, reference: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            reference: reference.into(),
            slide_reference: SharedString::default(),
            text: None,
            number: 1,
            width: px(180.),
            slide_height: px(101.),
            live: false,
            current: false,
            picked: false,
            next: false,
            sending: false,
            failed: false,
            background: Default::default(),
            on_click: None,
            layers: None,
            words: None,
            bare: false,
        }
    }
    /// The theme background drawn under the text.
    pub fn background(mut self, background: crate::backend::CardBackground) -> Self {
        self.background = background;
        self
    }
    pub fn slide(mut self, reference: impl Into<SharedString>, text: Option<SharedString>) -> Self {
        self.slide_reference = reference.into();
        self.text = text;
        self
    }
    pub fn number(mut self, number: usize) -> Self {
        self.number = number;
        self
    }
    pub fn size(mut self, width: f32, slide_height: f32) -> Self {
        self.width = px(width);
        self.slide_height = px(slide_height);
        self
    }
    /// Red frame and the Live badge: on the screens.
    pub fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }
    /// Blue frame: the card the keys act on.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }
    /// Blue frame and a tick: picked for a bulk action.
    pub fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }
    /// The card → sends.
    pub fn next(mut self, next: bool) -> Self {
        self.next = next;
        self
    }
    pub fn sending(mut self, sending: bool) -> Self {
        self.sending = sending;
        self
    }
    pub fn failed(mut self, failed: bool) -> Self {
        self.failed = failed;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
    /// Edits in place: `verse` and `reference` are drawn where the theme
    /// puts the verse and the reference, in its fonts and alignment, at the
    /// sizes the output would use for `verse_text`.
    pub fn edit_layers(
        mut self,
        verse: impl gpui_kit::IntoElement,
        reference: impl gpui_kit::IntoElement,
        verse_text: impl Into<String>,
    ) -> Self {
        self.layers = Some(EditLayers {
            verse: verse.into_any_element(),
            reference: reference.into_any_element(),
            verse_text: verse_text.into(),
        });
        self
    }
    /// The slide's words drawn by the output's own code (shadow, outline and
    /// backdrop included). Until it is given, the card sets the text itself.
    pub fn words(mut self, words: Option<Arc<RenderImage>>) -> Self {
        self.words = words;
        self
    }
    /// Just the slide, without the frame and the line under it.
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }
}

struct EditLayers {
    verse: gpui_kit::AnyElement,
    reference: gpui_kit::AnyElement,
    verse_text: String,
}

/// How the verse text looks on a `width` × `height` slide.
#[derive(Clone, Debug)]
pub struct VerseTextStyle {
    pub family: Option<SharedString>,
    pub size: Pixels,
    pub line_height: Pixels,
    pub weight: FontWeight,
    pub color: gpui_kit::Hsla,
    /// The width the verse wraps at.
    pub wrap_width: Pixels,
    pub align: gpui_kit::TextAlign,
    /// The reference line's alignment.
    pub reference_align: gpui_kit::TextAlign,
}

fn text_align(align: kairo_domain::overlay::OverlayTextAlign) -> gpui_kit::TextAlign {
    use kairo_domain::overlay::OverlayTextAlign;
    match align {
        OverlayTextAlign::Left => gpui_kit::TextAlign::Left,
        OverlayTextAlign::Right => gpui_kit::TextAlign::Right,
        _ => gpui_kit::TextAlign::Center,
    }
}

pub fn verse_text_style(
    background: &crate::backend::CardBackground,
    reference: &str,
    text: &str,
    width: f32,
    height: f32,
) -> VerseTextStyle {
    let Some(theme) = &background.theme else {
        let body = (height * 0.07).clamp(7.0, 40.0);
        return VerseTextStyle {
            family: None,
            size: px(body),
            line_height: px(body * 1.25),
            weight: FontWeight::NORMAL,
            color: gpui_kit::white(),
            wrap_width: px((width - body * 2.0).max(1.0)),
            align: gpui_kit::TextAlign::Center,
            reference_align: gpui_kit::TextAlign::Center,
        };
    };
    let scale = (width / 1920.0).min(height / 1080.0);
    let style = &theme.verse;
    let (verse_px, _) = output_sizes(theme, reference, text);
    let size = (verse_px.unwrap_or(style.font_size_px as f32) * scale).max(4.0);
    let pad = (theme.layout.padding_px as f32 * scale).max(0.0) + 6.0;
    VerseTextStyle {
        family: font_family(&style.font_family),
        size: px(size),
        line_height: px(size * style.line_height.max(0.8) as f32),
        weight: FontWeight(style.font_weight as f32),
        color: css_color(&style.color, style.color_opacity).unwrap_or(gpui_kit::white()),
        wrap_width: px((width * (style.frame.width_pct / 100.0) as f32 - pad * 2.0).max(1.0)),
        align: text_align(style.align),
        reference_align: text_align(theme.reference.text.align),
    }
}

impl RenderOnce for VerseCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = *cx.kairo();
        // The pattern's squares are in device pixels.
        let square = SQUARE * window.scale_factor();
        let selected = self.current || self.picked;
        let frame = if self.live {
            k.live_edge
        } else if selected {
            k.accent(Step::S500)
        } else {
            gpui_kit::transparent_black()
        };
        let inset = px(if self.bare { 0. } else { FRAME * 2. });
        let slide_width = self.width - inset;
        let group = SharedString::from("verse-card");
        let tag = if self.live {
            Some(status::live_badge(cx))
        } else if self.sending {
            Some(status::sending(cx))
        } else if self.failed {
            Some(status::not_sent(cx))
        } else if self.next {
            Some(status::next_tag(cx))
        } else {
            None
        };
        let background = self.background.clone();
        let themed = background.theme.clone();
        let checker = background.image.is_none() && background.color.is_none();
        let gradient = themed.as_deref().and_then(gradient);
        let (below, above) = match themed.as_deref() {
            Some(theme) => (elements(theme, false, cx), elements(theme, true, cx)),
            None => Default::default(),
        };
        // Text scales with the slide: a 1080-line slide's ~54 px body.
        let body = (f32::from(self.slide_height) * 0.07).clamp(7.0, 40.0);
        div()
            .id(self.id)
            .test_support()
            // Only a card that sends is a button (the edit preview is not).
            .when(self.on_click.is_some(), |d| {
                d.role(Role::Button)
                    .tab_index(0)
                    .rounded(radius::sm())
                    .focus_visible(move |s| {
                        // Drawn outside, so the card's own frame keeps its meaning.
                        s.bg(k.surface).shadow(vec![gpui_kit::BoxShadow {
                            color: k.focus_ring(),
                            offset: gpui_kit::point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(2.),
                            inset: false,
                        }])
                    })
                    .aria_label(SharedString::from(format!(
                        "Send {} live{}",
                        self.reference,
                        if self.live { ", live now" } else { "" }
                    )))
                    .aria_selected(self.picked)
            })
            .group(group.clone())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.width)
            .when_some(self.on_click, |d, f| d.on_click(f))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(self.slide_height + inset)
                    .overflow_hidden()
                    .when(!self.bare, |d| d.border_2().border_color(frame))
                    .when(!self.bare && !self.live && !selected, |d| {
                        d.group_hover(group, |s| s.border_color(k.ink(0.3)))
                    })
                    // Inside the frame, so a clear frame shows the page.
                    .when(!checker, |d| {
                        d.child(div().absolute().size_full().bg(gpui_kit::black()))
                    })
                    .when(checker, |d| {
                        d.child(
                            div()
                                .absolute()
                                .size_full()
                                .bg(k.checker_light)
                                .child(div().size_full().bg(checkerboard(k.checker_dark, square))),
                        )
                    })
                    .when_some(background.color, |d, rgb| {
                        d.child(
                            div()
                                .absolute()
                                .size_full()
                                .map(|d| match gradient {
                                    Some(gradient) => d.bg(gradient),
                                    None => d.bg(gpui_kit::rgb(rgb)),
                                })
                                .opacity(background.opacity),
                        )
                    })
                    .when_some(background.image.clone(), |d, path| {
                        d.child(
                            gpui_kit::img(std::path::PathBuf::from(path))
                                .absolute()
                                .size_full()
                                .object_fit(gpui_kit::ObjectFit::Cover)
                                .opacity(background.opacity),
                        )
                    })
                    .children(below)
                    .map(|d| match (themed, self.text.clone(), self.layers) {
                        (theme, _, Some(layers)) => d.child(edit_layers(
                            theme.as_deref(),
                            layers,
                            self.slide_reference.clone(),
                            slide_width,
                            self.slide_height,
                            body,
                        )),
                        (Some(_), Some(_), None) if self.words.is_some() => {
                            d.children(self.words.map(|words| {
                                img(words)
                                    .absolute()
                                    .size_full()
                                    .object_fit(gpui_kit::ObjectFit::Fill)
                            }))
                        }
                        // As the output lays it out: the theme's verse and
                        // reference frames, fonts and colours at card scale.
                        (Some(theme), Some(text), None) => d.child(themed_text(
                            &theme,
                            text,
                            self.slide_reference.clone(),
                            slide_width,
                            self.slide_height,
                        )),
                        _ => d.child(
                            div()
                                .absolute()
                                .size_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(body * 0.4))
                                .px(px(body))
                                .text_color(k.white)
                                .map(|d| match self.text {
                                    Some(text) => d
                                        .child(
                                            div()
                                                .text_size(px(body))
                                                .line_height(px(body * 1.25))
                                                .text_center()
                                                .overflow_hidden()
                                                .max_h(self.slide_height * 0.72)
                                                .child(text),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(body * 0.7))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(self.slide_reference),
                                        ),
                                    None => d.child(
                                        div()
                                            .text_size(text::LABEL.size)
                                            .italic()
                                            .text_color(k.white.opacity(0.7))
                                            .child("Verse text unavailable"),
                                    ),
                                }),
                        ),
                    })
                    .children(above)
                    .when(self.picked, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(6.))
                                .top(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size_4()
                                .rounded(radius::sm())
                                .bg(k.control_accent)
                                .text_color(k.on_accent)
                                .child(Icon::new(KairoIcon::Check).size_2p5()),
                        )
                    }),
            )
            .when(!self.bare, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(LABEL_HEIGHT))
                        .px_1p5()
                        .map(|d| match (self.live, selected) {
                            (true, _) => d.bg(k.live_tint()),
                            (_, true) => d.bg(k.row_selected()),
                            _ => d,
                        })
                        .text_size(text::XS.size)
                        .text_color(k.text(TextStep::T200))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(self.reference),
                        )
                        .child(match tag {
                            Some(tag) => tag,
                            None => div()
                                .flex_none()
                                .text_size(text::LABEL.size)
                                .text_color(k.text(TextStep::T500))
                                .child(self.number.to_string()),
                        })
                        .when(
                            self.next && !self.sending && !self.failed && self.width >= px(200.),
                            |d| d.child(status::key_cap("→", cx)),
                        ),
                )
            })
    }
}

/// The theme's gradient background, when it has one.
fn gradient(theme: &OverlayTheme) -> Option<gpui_kit::Background> {
    let bg = &theme.background;
    if bg.kind != OverlayBackgroundType::Gradient {
        return None;
    }
    let from = css_color(&bg.color, 1.0)?;
    let to = bg
        .color2
        .as_deref()
        .and_then(|c| css_color(c, 1.0))
        .unwrap_or(from);
    Some(gpui_kit::linear_gradient(
        bg.angle_deg.unwrap_or(0.0) as f32,
        gpui_kit::linear_color_stop(from, 0.0),
        gpui_kit::linear_color_stop(to, 1.0),
    ))
}

/// The theme's shapes, pictures and fixed words under or over the slide's
/// text.
// shortcut: a video element is left out and a picture ignores turns, flips
// and colour filters; draw cards from the engine's frames if themes need them.
fn elements(theme: &OverlayTheme, above_text: bool, cx: &mut App) -> Vec<AnyElement> {
    theme
        .elements
        .iter()
        .filter(|el| el.above_text == above_text)
        .filter_map(|el| {
            let opacity = kairo_scene::vector::element_opacity(el.opacity);
            if el.kind == OverlayElementKind::Image {
                let path = el.media_path.as_deref().filter(|p| !p.is_empty())?;
                let pct = |v: f64| relative((v / 100.0) as f32);
                return Some(
                    img(std::path::PathBuf::from(path))
                        .absolute()
                        .left(pct(el.frame.x_pct))
                        .top(pct(el.frame.y_pct))
                        .w(pct(el.frame.width_pct))
                        .h(pct(el.frame.height_pct))
                        .object_fit(match el.media_fit {
                            MediaFit::Contain => gpui_kit::ObjectFit::Contain,
                            MediaFit::Fill => gpui_kit::ObjectFit::Fill,
                            MediaFit::Cover => gpui_kit::ObjectFit::Cover,
                        })
                        .opacity(opacity)
                        .into_any_element(),
                );
            }
            let picture = cached_element(el, cx)?;
            Some(
                img(picture.image.clone())
                    .absolute()
                    .left(relative(picture.left))
                    .top(relative(picture.top))
                    .w(relative(picture.width))
                    .h(relative(picture.height))
                    .object_fit(gpui_kit::ObjectFit::Fill)
                    .opacity(opacity)
                    .into_any_element(),
            )
        })
        .collect()
}

/// An element's picture, drawn once and shared by every card.
fn cached_element(el: &OverlayElement, cx: &mut App) -> Option<Rc<ElementPicture>> {
    type Pictures = HashMap<String, Option<Rc<ElementPicture>>>;
    thread_local! {
        static PICTURES: RefCell<Pictures> = RefCell::default();
    }
    let key = serde_json::to_string(el).ok()?;
    if let Some(hit) = PICTURES.with(|p| p.borrow().get(&key).cloned()) {
        return hit;
    }
    let picture = element_picture(el).map(Rc::new);
    // Each step of a theme edit is a new picture: let go of the old ones.
    let old = PICTURES.with(|p| {
        let mut p = p.borrow_mut();
        let old = if p.len() >= 64 {
            std::mem::take(&mut *p)
        } else {
            Pictures::new()
        };
        p.insert(key, picture.clone());
        old
    });
    for old in old.into_values().flatten() {
        cx.drop_image(old.image.clone(), None);
    }
    picture
}

/// `#rrggbb` (or `#rgb`) with an opacity.
fn css_color(value: &str, opacity: f64) -> Option<gpui_kit::Hsla> {
    let hex = value.trim().trim_start_matches('#');
    let hex = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_owned(),
        _ => return None,
    };
    let rgb = u32::from_str_radix(&hex, 16).ok()?;
    Some(gpui_kit::Hsla::from(gpui_kit::rgb(rgb)).opacity(opacity.clamp(0.0, 1.0) as f32))
}

/// A slide's verse and reference sizes, when shown.
type Sizes = (Option<f32>, Option<f32>);

/// The verse and reference font sizes the output uses at 1920 × 1080: the
/// engine's own layout (`kairo_scene::analyse`, with auto-fit), cached per
/// slide since shaping is too slow to repeat every frame.
fn output_sizes(theme: &kairo_domain::overlay::OverlayTheme, reference: &str, text: &str) -> Sizes {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static SIZES: RefCell<HashMap<u64, Sizes>> =
            RefCell::new(HashMap::new());
    }
    let scene = kairo_scene::SlideScene::build(theme, reference, text, (1920, 1080), &[]);
    let key = scene.content_hash();
    if let Some(hit) = SIZES.with(|s| s.borrow().get(&key).copied()) {
        return hit;
    }
    let mut sizes = (None, None);
    for b in kairo_scene::analyse(&scene) {
        match b.kind {
            kairo_scene::BoxKind::Verse => sizes.0 = Some(b.size),
            kairo_scene::BoxKind::Reference => sizes.1 = Some(b.size),
        }
    }
    SIZES.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() > 4096 {
            s.clear();
        }
        s.insert(key, sizes);
    });
    sizes
}

/// One text box at its theme frame, scaled from 1920 × 1080; `output_px` is
/// the size the output draws it at.
fn text_box(
    style: &kairo_domain::overlay::OverlayTextStyle,
    text: impl gpui_kit::IntoElement,
    scale: f32,
    output_px: Option<f32>,
    padding: f32,
) -> gpui_kit::Div {
    use kairo_domain::overlay::{OverlayTextAlign, OverlayVerticalAlign};
    let frame = &style.frame;
    let size = (output_px.unwrap_or(style.font_size_px as f32) * scale).max(4.0);
    let line = style.line_height.max(0.8) as f32;
    let color = css_color(&style.color, style.color_opacity).unwrap_or(gpui_kit::white());
    div()
        .absolute()
        .left(gpui_kit::relative((frame.x_pct / 100.0) as f32))
        .top(gpui_kit::relative((frame.y_pct / 100.0) as f32))
        .w(gpui_kit::relative((frame.width_pct / 100.0) as f32))
        .h(gpui_kit::relative((frame.height_pct / 100.0) as f32))
        .flex()
        .flex_col()
        .overflow_hidden()
        .p(px(padding))
        .map(|d| match style.vertical_align {
            OverlayVerticalAlign::Top => d.justify_start(),
            OverlayVerticalAlign::Bottom => d.justify_end(),
            _ => d.justify_center(),
        })
        .child(
            div()
                .w_full()
                .when_some(font_family(&style.font_family), |d, family| {
                    d.font_family(family)
                })
                .text_size(px(size))
                .line_height(px(size * line))
                .font_weight(FontWeight(style.font_weight as f32))
                .text_color(color)
                .map(|d| match style.align {
                    OverlayTextAlign::Left => d.text_left(),
                    OverlayTextAlign::Right => d.text_right(),
                    _ => d.text_center(),
                })
                .child(text),
        )
}

/// The edit layers in the verse's and the reference's frames.
fn edit_layers(
    theme: Option<&kairo_domain::overlay::OverlayTheme>,
    layers: EditLayers,
    reference: SharedString,
    width: Pixels,
    height: Pixels,
    body: f32,
) -> gpui_kit::AnyElement {
    let Some(theme) = theme else {
        return div()
            .absolute()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(body * 0.4))
            .px(px(body))
            .text_color(gpui_kit::white())
            .text_center()
            .child(
                div()
                    .w_full()
                    .text_size(px(body))
                    .line_height(px(body * 1.25))
                    .child(layers.verse),
            )
            .child(
                div()
                    .text_size(px(body * 0.7))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(layers.reference),
            )
            .into_any_element();
    };
    let scale = (f32::from(width) / 1920.0).min(f32::from(height) / 1080.0);
    let (verse_px, reference_px) = output_sizes(theme, &reference, &layers.verse_text);
    let pad = (theme.layout.padding_px as f32 * scale).max(0.0) + 6.0;
    div()
        .absolute()
        .size_full()
        .child(text_box(&theme.verse, layers.verse, scale, verse_px, pad))
        .when(theme.reference.show, |d| {
            d.child(text_box(
                &theme.reference.text,
                layers.reference,
                scale,
                reference_px,
                pad,
            ))
        })
        .into_any_element()
}

/// The verse and its reference, laid out by `theme` on a `width` slide.
fn themed_text(
    theme: &kairo_domain::overlay::OverlayTheme,
    text: SharedString,
    reference: SharedString,
    width: Pixels,
    height: Pixels,
) -> gpui_kit::AnyElement {
    let scale = (f32::from(width) / 1920.0).min(f32::from(height) / 1080.0);
    let (verse_px, reference_px) = output_sizes(theme, &reference, &text);
    let pad = (theme.layout.padding_px as f32 * scale).max(0.0) + 6.0;
    div()
        .absolute()
        .size_full()
        .child(text_box(&theme.verse, text, scale, verse_px, pad))
        .when(theme.reference.show, |d| {
            d.child(text_box(
                &theme.reference.text,
                reference,
                scale,
                reference_px,
                pad,
            ))
        })
        .into_any_element()
}

/// A CSS `font-family` list's first face as GPUI names it: quotes dropped,
/// CSS generic families mapped to the macOS faces Chromium used.
fn font_family(list: &str) -> Option<SharedString> {
    let first = list
        .split(',')
        .next()?
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    let face = match first.to_ascii_lowercase().as_str() {
        "" => return None,
        "monospace" | "ui-monospace" => "Menlo",
        "serif" | "ui-serif" => "Times New Roman",
        "sans-serif" | "system-ui" | "ui-sans-serif" | "-apple-system" => "Helvetica",
        _ => first,
    };
    Some(SharedString::from(face.to_owned()))
}
