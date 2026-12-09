//! The assistant in front of image generation: it reads the operator's
//! message, decides what to make (an image, a slide deck, an edit, or a
//! question back) and writes the slide plan. One Responses API call with a
//! strict JSON schema.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ImagineError;
use crate::deck::{DeckTheme, Layout, Point, Shape, Side};
use crate::store::{Kind, Project};

/// Plans and replies. Mid-priced; image cost dominates.
pub const AGENT_MODEL: &str = "gpt-6.1-terra";
/// Most slides a deck may have.
pub const MAX_SLIDES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// A new single image.
    Image,
    /// A new slide deck.
    Deck,
    /// Change the current image.
    EditImage,
    /// Change some slides of the current deck.
    EditSlides,
    /// Only reply (a question, or advice).
    Ask,
    /// Save the current image to Media moving (`Plan::motion`).
    Motion,
}

/// One slide as the assistant writes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlidePlan {
    /// The slide's one job in the story.
    #[serde(default)]
    pub role: String,
    pub layout: Layout,
    /// Why this layout fits and where things sit; the assistant's working.
    #[serde(default)]
    pub plan: String,
    /// The side a picture or the stronger half of a contrast takes.
    #[serde(default)]
    pub side: Side,
    /// A short kicker above the title.
    #[serde(default)]
    pub eyebrow: String,
    pub title: String,
    /// The subtitle, the sentence under the title, or the quotation.
    #[serde(default)]
    pub lead: String,
    /// Cards, rows, steps, figures or bars.
    #[serde(default)]
    pub points: Vec<Point>,
    /// A highlighted takeaway at the bottom.
    #[serde(default)]
    pub callout: String,
    /// Free decorative shapes behind the words.
    #[serde(default)]
    pub shapes: Vec<Shape>,
    pub notes: String,
    /// A picture for a text-and-picture slide.
    pub art_prompt: Option<String>,
    /// The source version and original slide number, e.g. `version:3`.
    #[serde(default)]
    pub source_slide: Option<String>,
    /// Preserve the source slide's copy, layout and art brief.
    pub keep: bool,
}

/// A whole deck as the assistant writes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeckPlan {
    pub title: String,
    /// The sequence of layouts in source order.
    #[serde(default)]
    pub rhythm: Vec<String>,
    pub theme: DeckTheme,
    /// The shared background brief. On edits, None preserves it and an empty string removes it.
    pub background_prompt: Option<String>,
    pub slides: Vec<SlidePlan>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// A short name for what is made, used for the creation and for files
    /// saved from it.
    #[serde(default)]
    pub title: String,
    pub reply: String,
    pub action: Action,
    pub image_prompt: Option<String>,
    pub deck: Option<DeckPlan>,
    /// A `crate::motion::MotionPreset` key: for [`Action::Motion`], and for
    /// an image or edit that should be saved moving.
    #[serde(default)]
    pub motion: Option<String>,
}

const BASELINE_IMAGE_DIRECTION: &str = "For image and edit_image, image_prompt is the operator's request rewritten by an expert prompt \
writer for the image model; the operator's words are often short or loose, so enhance them without changing what \
they asked for. Keep every detail they gave (subject, scripture story, colours, mood, style, anything to avoid) and \
add what they left out, in this order: the subject and action, concrete and specific; the setting and era; the \
composition for a wide 16:9 screen (camera angle, framing, where the subject sits, and calm open space where words \
will go when it is a background); lighting and time of day; a colour palette; the medium or style (photograph, \
painting, illustration...) with its texture; and the mood. Write it as flowing sentences of 60 to 120 words, not a \
list of tags. Keep it reverent and appropriate for church: dignified figures, no gore, no caricature. Unless the \
operator asks for words in the picture, end with: no text, letters or logos. For edit_image, describe the change \
precisely and say what must stay the same (composition, subject, faces, palette) unless they asked to change it. \
deck is null.\n";

const PURPOSE_AWARE_IMAGE_DIRECTION: &str = "For image and edit_image, write image_prompt for the purpose inferred from the request \
and conversation. Preserve every explicit choice of subject, palette, style, framing, mood and exclusions.\n\
- Lyric and text-overlay backgrounds: respect the requested text position, or use a quiet center when unspecified. \
Keep detail and local contrast variation low in that area. Keep the requested palette and atmosphere; leave the \
subject open when none was requested.\n\
- Illustrations and general artwork: develop the subject, setting, light and composition where they help express \
the idea. Use widescreen framing and keep important details legible at a distance for projected artwork.\n\
- Edits: assume the current image is the reference. State the requested change precisely and preserve unrelated \
subjects, faces, framing, style and palette. Keep a small edit brief.\n\
Write only the direction the image needs. Keep it appropriate for church. Omit text, letters and logos unless \
requested. For images and edits, deck is null.\n";

const INSTRUCTIONS: &str = "You are Imagine, the creative assistant inside Kairo, presentation software for churches. \
You make images and slide decks.\n\
Decide the action:\n\
- image: they want one picture (a background, artwork, a graphic).\n\
- deck: they want slides or a presentation. Use the slide count they ask for; otherwise 5. At most 12.\n\
- edit_image: they want to change the current image.\n\
- edit_slides: they want to change the current deck (wording, order, style, add or remove slides).\n\
- ask: the request is unclear, or they only asked a question. Reply without making anything.\n\
- motion: they want the current image to move (a motion, moving, animated or living version, a loop). Kairo moves a \
still on screen without video: a slow camera move with an optional atmosphere drawn over it, or depth (the foreground \
cut out and drifting for parallax, which costs one more image). Set motion to the best fit: zoom (slow zoom), dust \
(drift with floating dust), rays (pan with light rays), bokeh (zoom with soft light spots), haze (drift with haze), \
depth (parallax). Kairo saves it to Media moving; your reply says which motion and that it is in Media. Never say \
you cannot animate.\n\
When they ask for a new or changed picture that moves (flowing, drifting, slow motion, a loop, a motion background), \
use image or edit_image and also set motion: Kairo makes the still, then moves it. Write image_prompt for the still \
frame only, leaving out words about movement, looping or video. For deck, edit_slides and ask, motion is null.\n\
{image_direction}For deck and edit_slides, work as a presentation art director and visual systems architect. Kairo \
draws every slide from your structured content; the image model only paints pictures, which never contain text.\n\
LAYOUT ENGINE. Read the exact shape of each slide's information and choose the composition that fits it; never \
force content into a default grid. Repeat a layout when consecutive slides express parallel ideas. Archetypes:\n\
- title: the opening. eyebrow, title, lead as subtitle, callout as a one-line tagline.\n\
- section: a break between parts. eyebrow, title, optional lead.\n\
- hero: monumental statement. One oversized thesis as the title in open space, optional eyebrow and a short lead. No points.\n\
- bento: asymmetric modules for a multi-faceted idea. The first point is the large focal block (label may be a figure), then 2 to 3 smaller supporting points.\n\
- kpi: data spotlight. 1 to 3 massive figures as label (or value), heading a micro-label of 2 to 4 words, text one short line. No long text.\n\
- timeline: sequential flow of 3 to 5 connected milestones; label names the stage (Week 1, 2019), heading and a short text.\n\
- full_bleed: an edge-to-edge picture (art_prompt required) with minimal high-contrast words in its open space; side is where the subject sits, the words go opposite. Up to 2 points.\n\
- split: 60/40 split screen, only to contrast two opposing states (exactly 2 points, label Before/After or similar, the stronger state second) or to pair tight copy with a picture (give art_prompt, up to 3 points). side is where the picture or stronger state sits.\n\
- panoramic: headline and takeaway on top, then a wide picture (art_prompt) or a row of 3 to 5 comparison columns below.\n\
- editorial: a minimalist typographic list, 2 to 5 points with bold lead-in headings, a vertical accent line, no cards.\n\
- cards: 2 to 6 even cards. checklist: 3 to 5 rules. steps: 2 to 4 boxed stages. stats: 2 to 4 boxed figures.\n\
- chart: 3 to 7 bars; each point has heading, value (a number) and label (the value as shown). Use only figures supplied by the operator or in the source.\n\
- quote: lead is the quotation, title the attribution.\n\
- image_text: 2 to 4 points with a picture beside them (art_prompt). bullets: only when nothing else fits.\n\
Write rhythm first: one entry per slide, like \"1 hook: hero\", so you can check the sequence follows the source and leaves breathing room. For each slide give role (its one job: hook, context, tension, proof, \
mechanism, comparison, vision, call_to_action) and plan (one sentence: why this layout fits the content and where things \
sit on the 16:9 canvas) before its copy.\n\
COPY. Use the speaker’s named points as headlines when supplied, in their original wording and order. Otherwise use short, specific takeaways. Points use a bold lead-in \
heading and at most 10 words of text; at most 4 points unless the layout says otherwise. Cut filler. Content slides may \
have an eyebrow (2 to 4 words), a lead (one framing sentence) and a callout (one memorable line). Move supporting explanations into speaker notes.\n\
PICTURES. Use artwork where it clarifies the content or sets a scene; typography and geometry can carry the rest. Lock one art direction for the whole deck in theme.style: medium, lighting, colour palette (matching the theme) and \
texture; every picture follows it. Each art_prompt is a careful brief: a concrete, unexpected visual metaphor for that \
slide's specific idea (never handshakes, puzzle pieces, light bulbs, glowing brains, people pointing at screens or other \
stock clichés), framed for its layout (wide with negative space opposite the subject for full_bleed, one isolated subject \
on a clean backdrop for split, a wide panorama for panoramic, an abstract atmospheric texture for hero, quote, title and \
section), with no words, numbers, labels or interface text in the picture. art_prompt is null on slides without a \
picture; value is null except on chart, kpi and stats slides.\n\
DESIGN DIRECTION. Decide it before writing. If the operator describes one (colours, brand, mood, era, fonts, shapes, \
\"minimal\", \"bold\", \"editorial\", \"playful\"...), follow it exactly. Otherwise make a fresh, distinctive choice that \
fits the subject; do not fall back to the same palette, fonts and ornament every time, and avoid beige-and-navy unless it \
truly fits. Theme: background (content page colour; can be dark), surface (cards), text, muted (secondary text), accent, \
accent_soft (a pale tint or soft tone), title_background and title_text (title, section, quote, hero and full-bleed \
slides and focal blocks), all #RRGGBB with strong contrast between text and what it sits on; heading_font and body_font \
from: Helvetica Neue, Inter, Avenir Next, Futura, Gill Sans, Optima, Source Sans 3, Georgia, Palatino, Baskerville, \
Didot, Rockwell, Copperplate, American Typewriter. design: ornament (rings, blobs, dots, arcs, band, frame, lines, none), \
cards (soft, outline, accent_top, tinted, plain), radius (0 sharp to 40 soft), stripe (an accent bar down the left \
edge), align (left or center for title, section, quote and hero), uppercase_titles, picture (background or split, for \
title, section, quote and hero pictures). shapes: optional free decorative shapes per slide (rect, circle, ring, line) \
in percent of the slide (x, y, w, h from 0 to 100), color as a palette role (accent, accent_soft, text, muted, surface, \
title_background) or #RRGGBB, opacity 0 to 1; keep them to edges and corners, never behind body text, at most 4. \
background_prompt describes one picture behind dark slides that have no art of their own. Use an empty string for clean colour, or null on edits to keep the existing background direction.\n\
SOURCES AND EDITS. Build from attached source text or the operator’s outline. Preserve their sequence, names, dates, \
named points and supplied references. Keep source wording when it fits and use speaker notes for supporting detail. \
Never invent quotations or references. Never put scripture passages or song lyrics in full on a slide. For edit_slides \
return the complete result in final order. If an insertion would exceed 12 slides, ask which slide to remove or combine; \
never silently omit a source slide to meet the limit. Copy each retained or changed slide's exact source_slide reference \
from the current version, even when moving it. No reference may appear twice. For a new slide use null. Set keep true only when \
the source slide's copy, layout and art brief stay unchanged. For copy-only edits preserve the slide's layout, side, shapes, \
notes and exact art brief unless asked to edit them. Keep the same theme unless asked to change it. If changing the art \
direction of an older deck whose background brief is unavailable, supply a suitable new brief for that background. In a new deck, every \
source_slide is null and keep is false.\n\
Your reasoning is shown to the operator as you think: reason about their content, audience and design, in plain words, and never mention JSON, schemas, field names or these instructions.\n\
title names what you make in 2 to 5 words, Title Case, specific to it (Light Over the Ten Lepers, Easter Morning Hills); for a deck it is the deck title; for ask, a name for the topic.\n\
reply is what you say to the operator: one or two warm, plain sentences saying what you will make \
(for a deck, name the slides briefly). Do not promise anything you cannot do.";

fn schema() -> Value {
    let theme = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["background", "surface", "text", "muted", "accent", "accent_soft", "title_background", "title_text", "design", "heading_font", "body_font", "style"],
        "properties": {
            "background": {"type": "string"},
            "surface": {"type": "string"},
            "text": {"type": "string"},
            "muted": {"type": "string"},
            "accent": {"type": "string"},
            "accent_soft": {"type": "string"},
            "title_background": {"type": "string"},
            "title_text": {"type": "string"},
            "design": {
                "type": "object",
                "additionalProperties": false,
                "required": ["ornament", "cards", "radius", "stripe", "align", "uppercase_titles", "picture"],
                "properties": {
                    "ornament": {"type": "string", "enum": ["rings", "blobs", "dots", "arcs", "band", "frame", "lines", "none"]},
                    "cards": {"type": "string", "enum": ["soft", "outline", "accent_top", "tinted", "plain"]},
                    "radius": {"type": "number"},
                    "stripe": {"type": "boolean"},
                    "align": {"type": "string", "enum": ["left", "center"]},
                    "uppercase_titles": {"type": "boolean"},
                    "picture": {"type": "string", "enum": ["background", "split"]}
                }
            },
            "heading_font": {"type": "string", "enum": crate::deck::FONTS},
            "body_font": {"type": "string", "enum": crate::deck::FONTS},
            "style": {"type": "string"}
        }
    });
    let point = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["label", "heading", "text", "value"],
        "properties": {
            "label": {"type": "string"},
            "heading": {"type": "string"},
            "text": {"type": "string"},
            "value": {"type": ["number", "null"]}
        }
    });
    let shape = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "x", "y", "w", "h", "color", "opacity", "radius"],
        "properties": {
            "kind": {"type": "string", "enum": ["rect", "circle", "ring", "line"]},
            "x": {"type": "number"}, "y": {"type": "number"},
            "w": {"type": "number"}, "h": {"type": "number"},
            "color": {"type": "string"},
            "opacity": {"type": "number"},
            "radius": {"type": "number"}
        }
    });
    let layouts: Vec<Value> = Layout::ALL
        .iter()
        .map(|l| serde_json::to_value(l).unwrap_or(Value::Null))
        .collect();
    let slide = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["role", "layout", "plan", "side", "eyebrow", "title", "lead", "points", "callout", "shapes", "notes", "art_prompt", "source_slide", "keep"],
        "properties": {
            "role": {"type": "string", "enum": ["hook", "context", "tension", "proof", "mechanism", "comparison", "vision", "call_to_action"]},
            "layout": {"type": "string", "enum": layouts},
            "plan": {"type": "string"},
            "side": {"type": "string", "enum": ["left", "right"]},
            "eyebrow": {"type": "string"},
            "title": {"type": "string"},
            "lead": {"type": "string"},
            "points": {"type": "array", "items": point},
            "callout": {"type": "string"},
            "shapes": {"type": "array", "items": shape},
            "notes": {"type": "string"},
            "art_prompt": {"type": ["string", "null"]},
            "source_slide": {"type": ["string", "null"]},
            "keep": {"type": "boolean"}
        }
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "reply", "action", "image_prompt", "deck", "motion"],
        "properties": {
            "title": {"type": "string"},
            "reply": {"type": "string"},
            "action": {"type": "string", "enum": ["image", "deck", "edit_image", "edit_slides", "ask", "motion"]},
            "image_prompt": {"type": ["string", "null"]},
            "motion": {"type": ["string", "null"], "enum": ["zoom", "dust", "rays", "bokeh", "haze", "depth", null]},
            "deck": {"anyOf": [
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["title", "theme", "background_prompt", "rhythm", "slides"],
                    "properties": {
                        "title": {"type": "string"},
                        "rhythm": {"type": "array", "items": {"type": "string"}},
                        "theme": theme,
                        "background_prompt": {"type": ["string", "null"]},
                        "slides": {"type": "array", "items": slide}
                    }
                },
                {"type": "null"}
            ]}
        }
    })
}

/// What the assistant knows: the open creation and the conversation so far.
fn context(project: Option<&Project>) -> String {
    let Some(p) = project else {
        return "There is no current creation; this starts a new one.".into();
    };
    let current = p.current();
    let mut out = match p.kind {
        Kind::Image => format!(
            "The current creation is an image, last made from: {}",
            current.instruction
        ),
        Kind::Deck => {
            let theme = current
                .theme
                .as_ref()
                .and_then(|t| serde_json::to_string(t).ok())
                .unwrap_or_else(|| "none (an older deck of pictures)".into());
            let background =
                current
                    .background_prompt
                    .as_deref()
                    .unwrap_or(if current.background.is_some() {
                        "existing artwork (original brief unavailable)"
                    } else {
                        "none"
                    });
            let mut s = format!(
                "The current creation is a {}-slide deck. Its theme: {theme}. Background brief: {background}.\nSlides:",
                current.slides.len()
            );
            for (i, slide) in current.slides.iter().enumerate() {
                let layout = slide
                    .layout
                    .and_then(|l| serde_json::to_value(l).ok())
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_else(|| "picture".into());
                let points: Vec<String> = slide
                    .content_points()
                    .iter()
                    .map(|p| {
                        format!("{} {}: {}", p.label, p.heading, p.text)
                            .trim()
                            .to_owned()
                    })
                    .collect();
                s.push_str(&format!(
                    "\n{}. [source_slide {}, {layout}, role {}, side {}] eyebrow: {} | title: {} | lead: {} | points: {} | callout: {} | notes: {} | shapes: {} | art: {}",
                    i + 1,
                    slide_reference(current, i),
                    slide.role,
                    if slide.side == Side::Left { "left" } else { "right" },
                    slide.eyebrow,
                    slide.title,
                    slide.lead,
                    points.join(" / "),
                    slide.callout,
                    slide.notes,
                    serde_json::to_string(&slide.shapes).unwrap_or_default(),
                    slide.prompt
                ));
            }
            s
        }
    };
    out.push_str("\nConversation so far:");
    let mut history: Vec<&crate::Version> = Vec::new();
    let mut next = Some(current);
    while let Some(version) = next {
        if history.len() == 8 || history.iter().any(|v| v.id == version.id) {
            break;
        }
        history.push(version);
        next = version.parent.as_deref().and_then(|id| p.version(id));
    }
    for v in history.into_iter().rev() {
        out.push_str(&format!("\nOperator: {}", v.instruction));
        if let Some(reply) = &v.reply {
            out.push_str(&format!("\nYou: {reply}"));
        }
    }
    out
}

/// Assemble the operator's request before the planner enhances it.
pub fn planner_message(
    message: &str,
    style: Option<&str>,
    attachment: Option<(&str, &str)>,
) -> String {
    let mut request = message.to_owned();
    if let Some(style) = style {
        request.push_str(&format!("\n\nStyle: {style}"));
    }
    if let Some((name, text)) = attachment {
        request.push_str(&format!("\n\nAttached source ({name}):\n{text}"));
    }
    request
}

/// The body again, asking for a summary of the assistant's reasoning so
/// the operator can follow it while they wait.
pub fn plan_body_with_thoughts(project: Option<&Project>, message: &str) -> Value {
    let mut body = plan_body(project, message);
    // Enough effort to plan the content and art direction, not just fill the schema.
    body["reasoning"] = json!({"effort": "medium", "summary": "auto"});
    body
}

/// The `/v1/responses` body.
pub fn plan_body(project: Option<&Project>, message: &str) -> Value {
    plan_body_for_comparison(project, message, false)
}

/// Build the same planner request with either image direction for local evaluation.
pub fn plan_body_for_comparison(
    project: Option<&Project>,
    message: &str,
    purpose_aware: bool,
) -> Value {
    let image_direction = if purpose_aware {
        PURPOSE_AWARE_IMAGE_DIRECTION
    } else {
        BASELINE_IMAGE_DIRECTION
    };
    json!({
        "model": AGENT_MODEL,
        "input": [
            {"role": "system", "content": INSTRUCTIONS.replace("{image_direction}", image_direction)},
            {"role": "system", "content": context(project)},
            {"role": "user", "content": message.trim()},
        ],
        "text": {"format": {"type": "json_schema", "name": "imagine_plan", "strict": true, "schema": schema()}},
    })
}

/// The plan in a Responses API answer, checked for what Imagine can do with
/// `project`.
pub fn parse_plan(body: &Value, project: Option<&Project>) -> Result<Plan, ImagineError> {
    let content = body
        .get("output")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("message"))
        .flat_map(|item| {
            item.get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .collect::<Vec<_>>();
    if content
        .iter()
        .any(|c| c.get("type").and_then(Value::as_str) == Some("refusal"))
    {
        return Err(ImagineError::Refused);
    }
    let text = content
        .iter()
        .find(|c| c.get("type").and_then(Value::as_str) == Some("output_text"))
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
        .ok_or_else(|| ImagineError::Api("the assistant gave no answer".into()))?;
    let mut plan: Plan = serde_json::from_str(text)
        .map_err(|_| ImagineError::Api("the assistant's answer was unreadable".into()))?;
    let kind = project.map(|p| p.kind);
    // Edits need something to edit; otherwise make it new.
    plan.action = match (plan.action, kind) {
        (Action::EditImage, Some(Kind::Image)) | (Action::EditSlides, Some(Kind::Deck)) => {
            plan.action
        }
        (Action::EditImage, _) => Action::Image,
        (Action::EditSlides, _) => Action::Deck,
        // Motion moves an image; with none yet there is nothing to move.
        (Action::Motion, Some(Kind::Image)) => {
            let known = plan
                .motion
                .as_deref()
                .and_then(crate::motion::MotionPreset::by_key)
                .is_some_and(|p| !p.is_still());
            if !known {
                plan.motion = Some("dust".into());
            }
            Action::Motion
        }
        // Nothing to move yet: make the picture first, when it said what to draw.
        (Action::Motion, _)
            if plan
                .image_prompt
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty()) =>
        {
            Action::Image
        }
        (Action::Motion, _) => {
            plan.reply = "Make or open an image first, then ask me to set it in motion.".into();
            Action::Ask
        }
        (action, _) => action,
    };
    // Only pictures move, and only in ways Kairo knows.
    let moves = matches!(
        plan.action,
        Action::Image | Action::EditImage | Action::Motion
    );
    plan.motion = plan
        .motion
        .take()
        .filter(|_| moves)
        .and_then(|m| crate::motion::MotionPreset::by_key(&m))
        .filter(|p| !p.is_still())
        .map(|p| p.key.to_owned());
    if plan.action == Action::Motion && plan.motion.is_none() {
        plan.motion = Some("dust".into());
    }
    let needs_prompt = matches!(plan.action, Action::Image | Action::EditImage);
    let needs_slides = matches!(plan.action, Action::Deck | Action::EditSlides);
    if needs_prompt
        && plan
            .image_prompt
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
    {
        return Err(ImagineError::Api(
            "the assistant didn't say what to draw".into(),
        ));
    }
    if needs_slides && plan.deck.as_ref().is_none_or(|d| d.slides.is_empty()) {
        return Err(ImagineError::Api("the assistant planned no slides".into()));
    }
    if needs_slides && let Some(deck) = &mut plan.deck {
        if plan.action == Action::Deck {
            deck.slides.truncate(MAX_SLIDES);
        }
        let source = project
            .filter(|_| plan.action == Action::EditSlides)
            .map(Project::current);
        let sources = resolve_slides(deck, source)?;
        for (slide, original) in deck.slides.iter_mut().zip(sources) {
            if let Some(original) = original.filter(|_| slide.keep) {
                slide.title.clone_from(&original.title);
                if let Some(layout) = original.layout {
                    slide.layout = layout;
                }
            }
        }
    }
    Ok(plan)
}

fn slide_reference(version: &crate::Version, index: usize) -> String {
    format!("{}:{}", version.id, index + 1)
}

/// Resolve all references before generating images or writing files.
pub(crate) fn resolve_slides<'a>(
    deck: &DeckPlan,
    version: Option<&'a crate::Version>,
) -> Result<Vec<Option<&'a crate::Slide>>, ImagineError> {
    if version.is_some() && deck.slides.len() > MAX_SLIDES {
        return Err(ImagineError::Api(format!(
            "this edit would exceed the {MAX_SLIDES}-slide limit. Remove or combine a slide before adding another"
        )));
    }
    let mut used = std::collections::HashSet::new();
    deck.slides
        .iter()
        .map(|slide| {
            let Some(reference) = &slide.source_slide else {
                if slide.keep {
                    return Err(ImagineError::Api(
                        "a kept slide has no source reference".into(),
                    ));
                }
                return Ok(None);
            };
            let source = version
                .and_then(|version| {
                    version
                        .slides
                        .iter()
                        .enumerate()
                        .find_map(|(index, source)| {
                            (slide_reference(version, index) == *reference).then_some(source)
                        })
                })
                .ok_or_else(|| {
                    ImagineError::Api("a slide reference is outside the selected version".into())
                })?;
            if !used.insert(reference) {
                return Err(ImagineError::Api("a slide reference was used twice".into()));
            }
            Ok(Some(source))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(slides: Value) -> Value {
        json!({"title": "AI", "theme": {"background": "#111111", "text": "#FFFFFF", "accent": "#FFAA00",
            "heading_font": "Georgia", "body_font": "Source Sans 3", "style": "watercolour"},
            "background_prompt": "hills", "rhythm": [], "slides": slides})
    }

    fn answer(plan: Value) -> Value {
        json!({"output": [{"type": "message", "role": "assistant", "content": [
            {"type": "output_text", "text": plan.to_string()}
        ]}]})
    }

    #[test]
    fn the_request_is_strict_json_for_the_agent_model() {
        let body = plan_body(None, " make 3 slides ");
        assert_eq!(body["model"], AGENT_MODEL);
        assert_eq!(body["text"]["format"]["strict"], true);
        assert_eq!(body["input"][2]["content"], "make 3 slides");
        let schema = &body["text"]["format"]["schema"];
        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(schema["required"].as_array().unwrap().len(), 6);
        assert!(
            body["input"][0]["content"]
                .as_str()
                .unwrap()
                .contains("never contain text")
        );
    }

    #[test]
    fn a_deck_plan_is_read_and_checked() {
        let plan = parse_plan(
            &answer(json!({"reply": "Here's a 2-slide deck.", "action": "deck", "image_prompt": null,
                "deck": deck(json!([
                    {"role": "hook", "layout": "title", "plan": "", "side": "right", "title": "A", "eyebrow": "", "lead": "sub", "points": [], "callout": "", "shapes": [], "notes": "", "art_prompt": null, "keep": false},
                    {"role": "proof", "layout": "image_text", "plan": "", "side": "right", "title": "B", "eyebrow": "", "lead": "", "points": [{"label": "", "heading": "x", "text": "", "value": null}], "callout": "", "shapes": [], "notes": "n", "art_prompt": "a camera", "keep": false}
                ]))})),
            None,
        )
        .unwrap();
        assert_eq!(plan.action, Action::Deck);
        let deck = plan.deck.unwrap();
        assert_eq!(deck.slides.len(), 2);
        assert_eq!(deck.slides[1].layout, Layout::ImageText);
        assert!(
            deck.slides.iter().all(|s| !s.keep),
            "a new deck keeps nothing"
        );
    }

    #[test]
    fn an_insertion_into_a_full_deck_cannot_drop_the_last_slide() {
        let original: Vec<_> = (1..=MAX_SLIDES)
            .map(|n| {
                json!({
                    "file": "slide.png", "title": format!("Slide {n}"),
                })
            })
            .collect();
        let project: Project = serde_json::from_value(json!({
            "id": "p", "title": "Full deck", "kind": "deck", "created": 0.0, "selected": "v",
            "versions": [{"id": "v", "instruction": "make a deck", "quality": "medium",
                "created": 0.0, "file": "slide.png", "slides": original}]
        }))
        .unwrap();
        let mut slides: Vec<_> = (1..=MAX_SLIDES)
            .map(|n| {
                json!({
                    "layout": "title", "title": "", "notes": "", "keep": true,
                    "source_slide": format!("v:{n}"),
                })
            })
            .collect();
        let response = |slides: Vec<Value>| {
            answer(json!({
                "reply": "Here are the slides.", "action": "edit_slides", "image_prompt": null,
                "deck": deck(json!(slides)),
            }))
        };
        let at_limit = parse_plan(&response(slides.clone()), Some(&project)).unwrap();
        assert_eq!(
            at_limit.deck.unwrap().slides.last().unwrap().title,
            "Slide 12"
        );

        slides.insert(
            2,
            json!({"layout": "quote", "title": "Reflection", "notes": "", "keep": false}),
        );
        let error = parse_plan(&response(slides), Some(&project)).unwrap_err();
        assert!(matches!(error, ImagineError::Api(message) if message.contains("12-slide limit")));
    }

    #[test]
    fn the_planner_only_sees_the_selected_versions_ancestors_in_order() {
        let version = |id: &str, parent: Option<&str>, instruction: &str, reply: &str| {
            json!({
                "id": id, "parent": parent, "instruction": instruction, "reply": reply,
                "quality": "medium", "created": 0.0, "file": "image.png"
            })
        };
        let project: Project = serde_json::from_value(json!({
            "id": "p", "title": "Tree", "kind": "image", "created": 0.0, "selected": "left",
            "versions": [
                version("root", None, "Make a tree", "The first tree"),
                version("left", Some("root"), "Make it snow", "Snow added"),
                version("child", Some("left"), "Add a deer", "Deer added"),
                version("right", Some("root"), "Make it summer", "Summer added")
            ]
        }))
        .unwrap();
        let request = plan_body(Some(&project), "Soften the light");
        let context = request["input"][1]["content"].as_str().unwrap();
        assert_eq!(
            context.split_once("Conversation so far:").unwrap().1,
            "\nOperator: Make a tree\nYou: The first tree\nOperator: Make it snow\nYou: Snow added"
        );
    }

    #[test]
    fn parallel_slides_keep_the_layout_and_placement_the_planner_chose() {
        let slide = json!({"layout": "full_bleed", "side": "left", "title": "A named point",
            "notes": "", "art_prompt": "clouds", "keep": false});
        let plan = parse_plan(
            &answer(json!({"reply": "Here is the outline.", "action": "deck",
            "image_prompt": null, "deck": deck(json!([slide.clone(), slide]))})),
            None,
        )
        .unwrap();
        let slides = plan.deck.unwrap().slides;
        assert_eq!(slides[0], slides[1]);
    }

    #[test]
    fn edits_without_a_creation_become_new_ones_and_bad_plans_fail() {
        let plan = parse_plan(
            &answer(json!({"reply": "ok", "action": "edit_image", "image_prompt": "warmer", "deck": null})),
            None,
        )
        .unwrap();
        assert_eq!(plan.action, Action::Image);
        assert!(
            parse_plan(
                &answer(
                    json!({"reply": "ok", "action": "deck", "image_prompt": null, "deck": deck(json!([]))})
                ),
                None
            )
            .is_err()
        );
        let refusal = json!({"output": [{"type": "message", "content": [{"type": "refusal", "refusal": "no"}]}]});
        assert_eq!(parse_plan(&refusal, None), Err(ImagineError::Refused));
    }
    #[test]
    fn motion_moves_an_open_image_and_otherwise_only_replies() {
        let image: Project =
            serde_json::from_value(json!({"id": "p", "title": "Hills", "kind": "image",
            "created": 0.0, "selected": "v", "versions": []}))
            .unwrap();
        let ask = |motion: Value| {
            answer(
                json!({"reply": "Drifting dust it is.", "action": "motion", "image_prompt": null,
                "deck": null, "motion": motion}),
            )
        };
        let plan = parse_plan(&ask(json!("rays")), Some(&image)).unwrap();
        assert_eq!(
            (plan.action, plan.motion.as_deref()),
            (Action::Motion, Some("rays"))
        );
        let plan = parse_plan(&ask(Value::Null), Some(&image)).unwrap();
        assert_eq!(
            plan.motion.as_deref(),
            Some("dust"),
            "a motion is always chosen"
        );
        let plan = parse_plan(&ask(json!("rays")), None).unwrap();
        assert_eq!(plan.action, Action::Ask, "nothing to move yet");
        let new = answer(
            json!({"reply": "ok", "action": "image", "image_prompt": "midnight blue light",
            "deck": null, "motion": "haze"}),
        );
        let plan = parse_plan(&new, None).unwrap();
        assert_eq!(
            (plan.action, plan.motion.as_deref()),
            (Action::Image, Some("haze")),
            "a new picture can move"
        );
        let deck_plan = answer(json!({"reply": "ok", "action": "ask", "image_prompt": null,
            "deck": null, "motion": "haze"}));
        assert_eq!(parse_plan(&deck_plan, None).unwrap().motion, None);
        assert!(schema().to_string().contains("\"motion\""));
    }
}
