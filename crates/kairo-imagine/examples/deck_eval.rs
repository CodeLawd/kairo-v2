//! Deterministic rehearsal of Imagine's deck rendering, revision and export.
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use image::{ImageFormat, Rgba, RgbaImage};
use kairo_imagine::openai::{BoxFuture, endpoint, request_body};
use kairo_imagine::{
    DeckPlan, DeckTheme, ImageModel, ImageRequest, ImageTransport, ImagineError, ImagineStore,
    Project, Quality, SlidePlan, work,
};
use serde::Deserialize;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Fixture {
    source: String,
    title: String,
    slides: Vec<SlidePlan>,
}

#[derive(Default)]
struct FixtureArt(Mutex<Vec<Value>>);

impl ImageTransport for FixtureArt {
    fn image(
        &self,
        request: ImageRequest,
    ) -> BoxFuture<'_, std::result::Result<Vec<u8>, ImagineError>> {
        self.0.lock().unwrap().push(json!({
            "endpoint": endpoint(&request), "request": request_body(&request),
        }));
        Box::pin(async move {
            let pixels = RgbaImage::from_fn(320, 180, |x, y| {
                let shade = 196 + ((x + y) % 60) as u8;
                Rgba([shade, shade, shade, 255])
            });
            let mut bytes = std::io::Cursor::new(Vec::new());
            pixels
                .write_to(&mut bytes, ImageFormat::Png)
                .map_err(|err| ImagineError::Storage(err.to_string()))?;
            Ok(bytes.into_inner())
        })
    }
}

fn save(dir: &Path, store: &Mutex<ImagineStore>, project: &Project) -> Result<()> {
    fs::create_dir(dir)?;
    let version = project.current();
    let (_, pptx) = work::export_pptx(store, &project.id, &version.id)?;
    fs::write(dir.join("deck.pptx"), pptx)?;
    let store = store.lock().unwrap();
    for (i, slide) in version.slides.iter().enumerate() {
        fs::write(
            dir.join(format!("{:02}.png", i + 1)),
            store.read_file(&slide.file)?,
        )?;
    }
    fs::write(
        dir.join("version.json"),
        serde_json::to_vec_pretty(version)?,
    )?;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or("usage: deck_eval NEW_OUTPUT_DIR")?;
    let output = Path::new(&output);
    let fixtures: Vec<Fixture> = serde_json::from_str(include_str!("evaluation/decks.json"))?;
    fs::create_dir(output)?;
    let temp = tempfile::tempdir()?;
    let store = Mutex::new(ImagineStore::open(temp.path())?);
    let look = work::Look {
        model: ImageModel::Flare,
        quality: Quality::Medium,
    };
    for (i, fixture) in fixtures.into_iter().enumerate() {
        let dir = output.join(format!("deck-{}", i + 1));
        fs::create_dir(&dir)?;
        let art = FixtureArt::default();
        let mut plan = DeckPlan {
            title: fixture.title,
            rhythm: Vec::new(),
            theme: DeckTheme::default(),
            background_prompt: None,
            slides: fixture.slides,
        };
        let started = Instant::now();
        let project = work::deck(
            &store,
            &art,
            None,
            &fixture.source,
            None,
            &plan,
            look,
            &|_| {},
        )
        .await?;
        let elapsed = started.elapsed().as_millis();
        save(&dir.join("original"), &store, &project)?;
        fs::write(dir.join("source.txt"), fixture.source)?;
        fs::write(dir.join("plan.json"), serde_json::to_vec_pretty(&plan)?)?;
        let initial_calls = art.0.lock().unwrap().len();
        let mut revision_ms = None;
        if i == 0 {
            let from = project.current();
            for (n, slide) in plan.slides.iter_mut().enumerate() {
                slide.source_slide = Some(format!("{}:{}", from.id, n + 1));
                slide.keep = true;
            }
            plan.slides.insert(
                2,
                serde_json::from_value(json!({
                    "layout": "quote", "title": "Reflection",
                    "lead": "What is one good thing you received today?",
                    "notes": "Leave time for silent reflection.", "keep": false,
                }))?,
            );
            let started = Instant::now();
            let revised = work::deck(
                &store,
                &art,
                Some((&project.id, &from.id)),
                "Insert a reflection after Notice the gift.",
                None,
                &plan,
                look,
                &|_| {},
            )
            .await?;
            revision_ms = Some(started.elapsed().as_millis());
            save(&dir.join("revised"), &store, &revised)?;
            fs::write(
                dir.join("revision-plan.json"),
                serde_json::to_vec_pretty(&plan)?,
            )?;
        }
        let requests = art.0.into_inner().unwrap();
        let report = json!({
            "offline": true, "planner_revision": "scripted_fixture",
            "provider_calls": 0, "requested_art": requests,
            "initial_art_requests": initial_calls, "revision_art_requests": requests.len() - initial_calls,
            "initial_elapsed_ms": elapsed, "revision_elapsed_ms": revision_ms,
        });
        fs::write(dir.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
    }
    println!("Saved deck rehearsal to {}", output.display());
    Ok(())
}
