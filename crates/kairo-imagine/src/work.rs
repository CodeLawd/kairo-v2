//! Plan, generate and refine: ask the transport, then record the result. An
//! error, or the future being dropped (cancel), leaves the store as it was:
//! nothing is written until every image of a job has arrived.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{StreamExt, stream};

use crate::agent::{self, DeckPlan, Plan};
use crate::deck::{self, DeckTheme, Layout};
use crate::store::{Kind, NewVersion, Slide};
use crate::{
    ImageModel, ImageRequest, ImageTransport, ImagineError, ImagineStore, Project, Quality,
};

/// Slides drawn at once.
const PARALLEL: usize = 3;

fn locked(store: &Mutex<ImagineStore>) -> std::sync::MutexGuard<'_, ImagineStore> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the assistant will do with `message`, given the open creation.
/// `thought` hears its reasoning summary as it streams. If the account
/// can't have summaries, the plan is asked for again without them.
pub async fn plan(
    transport: &dyn ImageTransport,
    project: Option<&Project>,
    message: &str,
    thought: &(dyn Fn(&str) + Send + Sync),
) -> Result<Plan, ImagineError> {
    let streamed = transport
        .respond_streaming(agent::plan_body_with_thoughts(project, message), thought)
        .await;
    let body = match streamed {
        Ok(body) => body,
        Err(ImagineError::Api(_) | ImagineError::NeedsVerification) => {
            transport
                .respond(agent::plan_body(project, message))
                .await?
        }
        Err(e) => return Err(e),
    };
    agent::parse_plan(&body, project)
}

/// The settings every image of a job shares.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub model: ImageModel,
    pub quality: Quality,
}

/// A new image project. `message` is what the operator wrote; `prompt` is
/// what the image model is asked for.
pub async fn generate(
    store: &Mutex<ImagineStore>,
    transport: &dyn ImageTransport,
    message: &str,
    prompt: &str,
    reply: Option<String>,
    look: Look,
) -> Result<Project, ImagineError> {
    let bytes = transport
        .image(ImageRequest {
            model: look.model,
            prompt: prompt.trim().into(),
            quality: look.quality,
            reference: None,
            transparent: false,
        })
        .await?;
    let store = locked(store);
    let file = store.write_image(&bytes)?;
    store.create(
        Kind::Image,
        NewVersion {
            instruction: message.into(),
            model: look.model,
            quality: look.quality,
            file,
            reply,
            prompt: Some(prompt.trim().into()),
            slides: Vec::new(),
            theme: None,
            background: None,
            background_prompt: None,
            deck_title: None,
        },
    )
}

/// A version's depth layer: its foreground on transparency, from one more
/// image request, kept in the store beside it. Answers the file's path.
pub async fn depth_layer(
    store: &Mutex<ImagineStore>,
    transport: &dyn ImageTransport,
    project: &str,
    version: &str,
    look: Look,
) -> Result<std::path::PathBuf, ImagineError> {
    let reference = {
        let store = locked(store);
        store.read_image(&store.get(project)?, version)?
    };
    let bytes = transport
        .image(ImageRequest {
            model: look.model,
            prompt: crate::motion::DEPTH_PROMPT.into(),
            quality: look.quality,
            reference: Some(reference),
            transparent: true,
        })
        .await?;
    let store = locked(store);
    let file = store.write_image(&bytes)?;
    Ok(store.file_path(&file))
}

/// A new version of an image project: an edit of version `from`. Earlier
/// versions are never touched.
#[allow(clippy::too_many_arguments)]
pub async fn refine(
    store: &Mutex<ImagineStore>,
    transport: &dyn ImageTransport,
    project: &str,
    from: &str,
    message: &str,
    prompt: &str,
    reply: Option<String>,
    look: Look,
) -> Result<Project, ImagineError> {
    let reference = {
        let store = locked(store);
        let current = store.get(project)?;
        store.read_image(&current, from)?
    };
    let bytes = transport
        .image(ImageRequest {
            model: look.model,
            prompt: prompt.trim().into(),
            quality: look.quality,
            reference: Some(reference),
            transparent: false,
        })
        .await?;
    let store = locked(store);
    let file = store.write_image(&bytes)?;
    store.append(
        project,
        from,
        NewVersion {
            instruction: message.into(),
            model: look.model,
            quality: look.quality,
            file,
            reply,
            prompt: Some(prompt.trim().into()),
            slides: Vec::new(),
            theme: None,
            background: None,
            background_prompt: None,
            deck_title: None,
        },
    )
}

/// A deck the assistant wrote: a new project, or (with `edit` = project
/// and version) a new version of one. The image model paints the shared
/// background (once per deck) and pictures for text-and-picture slides;
/// Kairo lays out and draws every slide. Kept slides keep their words and
/// picture; unchanged pictures are reused. `progress` hears pictures painted
/// and the total.
#[allow(clippy::too_many_arguments)]
pub async fn deck(
    store: &Mutex<ImagineStore>,
    transport: &dyn ImageTransport,
    edit: Option<(&str, &str)>,
    message: &str,
    reply: Option<String>,
    plan: &DeckPlan,
    look: Look,
    progress: &(dyn Fn(Step) + Sync),
) -> Result<Project, ImagineError> {
    if plan.slides.is_empty() {
        return Err(ImagineError::Api("the deck has no slides".into()));
    }
    let (previous, previous_title) = match edit {
        Some((project, from)) => {
            let project = locked(store).get(project)?;
            let version = project.version(from).ok_or(ImagineError::Missing)?.clone();
            let title = version.deck_title.clone().unwrap_or(project.title);
            (Some(version), Some(title))
        }
        None => (None, None),
    };
    let sources = agent::resolve_slides(plan, previous.as_ref())?;
    let theme = &plan.theme;
    let old_theme = previous
        .as_ref()
        .and_then(|v| v.theme.as_ref())
        .cloned()
        .unwrap_or_default();

    let mut slides = Vec::with_capacity(plan.slides.len());
    let mut paint = Vec::new();
    for (i, (s, before)) in plan.slides.iter().zip(sources).enumerate() {
        let mut slide = if let Some(old) = before.filter(|_| s.keep) {
            old.clone()
        } else {
            Slide {
                title: s.title.trim().into(),
                prompt: s.art_prompt.as_deref().unwrap_or_default().trim().into(),
                layout: Some(s.layout),
                eyebrow: s.eyebrow.trim().into(),
                lead: s.lead.trim().into(),
                points: s
                    .points
                    .iter()
                    .filter(|p| !p.heading.trim().is_empty() || !p.text.trim().is_empty())
                    .cloned()
                    .collect(),
                callout: s.callout.trim().into(),
                shapes: s.shapes.clone(),
                side: s.side,
                role: s.role.trim().into(),
                notes: s.notes.trim().into(),
                ..Slide::default()
            }
        };
        if let Some(layout) = slide.layout {
            if !layout.takes_art() {
                slide.art = None;
            } else if !slide.prompt.trim().is_empty() {
                let prompt = deck::art_prompt(theme, &slide.prompt, layout, slide.side);
                slide.art = before
                    .filter(|old| {
                        old.layout == Some(layout)
                            && (layout != Layout::Split || old.side == slide.side)
                            && deck::art_prompt(&old_theme, &old.prompt, layout, old.side) == prompt
                    })
                    .and_then(|old| old.art.clone());
                if slide.art.is_none() {
                    paint.push((Some(i), prompt));
                }
            }
        }
        slides.push(slide);
    }

    let old_background_prompt = previous
        .as_ref()
        .and_then(|v| v.background_prompt.as_deref());
    let background_prompt = plan
        .background_prompt
        .as_deref()
        .map(str::trim)
        .or(old_background_prompt);
    let mut background = previous.as_ref().and_then(|v| v.background.clone());
    let wants_background = slides.iter().enumerate().any(|(i, s)| {
        s.layout.is_some_and(Layout::is_dark)
            && s.art.is_none()
            && !paint.iter().any(|(slot, _)| *slot == Some(i))
    });
    if !wants_background || background_prompt == Some("") {
        background = None;
    } else if let Some(brief) = background_prompt {
        let prompt = deck::background_prompt(theme, brief);
        let compatible = old_background_prompt
            .is_some_and(|old| deck::background_prompt(&old_theme, old) == prompt);
        if background.is_none() || !compatible {
            paint.push((None, prompt));
        }
    }

    let total = paint.len();
    let done = AtomicUsize::new(0);
    progress(Step::Painting { done: 0, total });
    let done = &done;
    let prompts: Vec<String> = paint.iter().map(|(_, p)| p.clone()).collect();
    let painted: Vec<Result<Vec<u8>, ImagineError>> = stream::iter(prompts)
        .map(|prompt| async move {
            let bytes = transport
                .image(ImageRequest {
                    model: look.model,
                    prompt,
                    quality: look.quality,
                    reference: None,
                    transparent: false,
                })
                .await?;
            progress(Step::Painting {
                done: done.fetch_add(1, Ordering::SeqCst) + 1,
                total,
            });
            Ok(bytes)
        })
        .buffered(PARALLEL)
        .collect()
        .await;
    // Every picture arrived before anything is written.
    let painted = painted.into_iter().collect::<Result<Vec<_>, _>>()?;

    let store = locked(store);
    let mut written = Vec::new();
    let mut write = |bytes: &[u8]| {
        let file = store.write_image(bytes)?;
        written.push(file.clone());
        Ok(file)
    };
    let result = (|| {
        for ((slot, _), bytes) in paint.iter().zip(&painted) {
            let file = write(bytes)?;
            match slot {
                Some(i) => slides[*i].art = Some(file),
                None => background = Some(file),
            }
        }
        let title = if plan.title.trim().is_empty() {
            previous_title.unwrap_or_default()
        } else {
            plan.title.trim().to_owned()
        };
        draw_all(
            &store,
            theme,
            &title,
            background.as_deref(),
            &mut slides,
            &mut write,
            progress,
        )?;
        let new = NewVersion {
            instruction: message.into(),
            model: look.model,
            quality: look.quality,
            file: slides[0].file.clone(),
            reply,
            prompt: None,
            slides,
            theme: Some(theme.clone()),
            background,
            background_prompt: background_prompt.map(str::to_owned),
            deck_title: Some(title),
        };
        match edit {
            Some((project, from)) => store.append(project, from, new),
            None => store.create(Kind::Deck, new),
        }
    })();
    if result.is_err() {
        for file in written {
            let _ = std::fs::remove_file(store.file_path(&file));
        }
    }
    result
}

/// How far a deck has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Pictures painted by the image model.
    Painting { done: usize, total: usize },
    /// Slides laid out and drawn by Kairo.
    Designing { done: usize, total: usize },
}

/// Draws every slide's image from its words and art.
fn draw_all(
    store: &ImagineStore,
    theme: &DeckTheme,
    title: &str,
    background: Option<&str>,
    slides: &mut [Slide],
    write: &mut impl FnMut(&[u8]) -> Result<String, ImagineError>,
    progress: &(dyn Fn(Step) + Sync),
) -> Result<(), ImagineError> {
    let background = background.map(|f| store.read_file(f)).transpose()?;
    let pages = slides.len();
    for (i, slide) in slides.iter_mut().enumerate() {
        progress(Step::Designing {
            done: i,
            total: pages,
        });
        if !slide.editable() {
            continue;
        }
        let art = slide
            .art
            .as_deref()
            .map(|f| store.read_file(f))
            .transpose()?;
        let content = slide.content(i + 1, pages, title, background.is_some());
        let (png, review) =
            crate::review::render(theme, &content, background.as_deref(), art.as_deref())?;
        slide.review = (!review.is_empty()).then_some(review);
        slide.file = write(&png)?;
    }
    Ok(())
}

/// A drawn deck version as a PowerPoint file with editable text, and the
/// deck's title. Older picture-only decks export their slides as pictures.
pub fn export_pptx(
    store: &Mutex<ImagineStore>,
    project: &str,
    version: &str,
) -> Result<(String, Vec<u8>), ImagineError> {
    let store = locked(store);
    let p = store.get(project)?;
    let v = p.version(version).ok_or(ImagineError::Missing)?;
    if v.slides.is_empty() {
        return Err(ImagineError::Api(
            "only decks can be saved as PowerPoint".into(),
        ));
    }
    let theme = v.theme.clone().unwrap_or_default();
    let background = v
        .background
        .as_deref()
        .map(|f| store.read_file(f))
        .transpose()?;
    let pages = v.slides.len();
    let mut slides = Vec::with_capacity(pages);
    for (i, s) in v.slides.iter().enumerate() {
        slides.push(match s.layout {
            Some(_) => {
                let title = v.deck_title.as_deref().unwrap_or(&p.title);
                let content = s.content(i + 1, pages, title, background.is_some());
                let (page, mut marks) = deck::compose(&theme, &content);
                if let Some(review) = &s.review {
                    review.apply(&mut marks);
                }
                crate::pptx::ExportSlide {
                    page,
                    marks,
                    background: background.clone(),
                    art: s.art.as_deref().map(|f| store.read_file(f)).transpose()?,
                    notes: s.notes.clone(),
                }
            }
            // Older picture-only decks: the slide as one picture.
            None => crate::pptx::ExportSlide::picture(store.read_file(&s.file)?, s.notes.clone()),
        });
    }
    Ok((p.title.clone(), crate::pptx::write(&p.title, &slides)?))
}
