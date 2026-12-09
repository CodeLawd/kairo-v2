use std::sync::Mutex;

use kairo_imagine::openai::BoxFuture;
use kairo_imagine::work::Look;
use kairo_imagine::{
    ImageModel, ImageRequest, ImageTransport, ImagineError, ImagineStore, Quality, work,
};

/// Answers from a script, recording what it was asked.
struct Scripted {
    answers: Mutex<Vec<Result<Vec<u8>, ImagineError>>>,
    seen: Mutex<Vec<ImageRequest>>,
}

impl Scripted {
    fn new(answers: Vec<Result<Vec<u8>, ImagineError>>) -> Self {
        Self {
            answers: Mutex::new(answers),
            seen: Mutex::default(),
        }
    }
}

impl ImageTransport for Scripted {
    fn image(&self, request: ImageRequest) -> BoxFuture<'_, Result<Vec<u8>, ImagineError>> {
        self.seen.lock().unwrap().push(request);
        let answer = self.answers.lock().unwrap().remove(0);
        Box::pin(async move { answer })
    }
}

fn open(dir: &tempfile::TempDir) -> Mutex<ImagineStore> {
    Mutex::new(ImagineStore::open(dir.path()).unwrap())
}

#[tokio::test]
async fn refinements_add_versions_from_the_chosen_reference() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let original = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
    let transport = Scripted::new(vec![Ok(original.clone()), Ok(vec![9]), Ok(vec![8])]);

    let project = work::generate(
        &store,
        &transport,
        "Sunrise",
        "A sunrise over still water, wide and calm, no text",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Medium,
        },
    )
    .await
    .unwrap();
    let v1 = project.selected.clone();
    // The operator's words and the enhanced prompt are both kept.
    assert_eq!(project.current().instruction, "Sunrise");
    assert_eq!(
        project.current().prompt.as_deref(),
        Some("A sunrise over still water, wide and calm, no text")
    );
    // Bytes are kept exactly as returned.
    {
        let s = store.lock().unwrap();
        assert_eq!(
            std::fs::read(s.file_path(&project.current().file)).unwrap(),
            original
        );
    }

    let p = work::refine(
        &store,
        &transport,
        &project.id,
        &v1,
        "warmer",
        "warmer",
        None,
        Look {
            model: ImageModel::Sunburst,
            quality: Quality::High,
        },
    )
    .await
    .unwrap();
    let v2 = p.selected.clone();
    assert_eq!(p.versions.len(), 2);
    assert_eq!(p.current().parent.as_deref(), Some(v1.as_str()));

    // Refine from the original: the edit's reference is v1, not v2.
    let p = work::refine(
        &store,
        &transport,
        &project.id,
        &v1,
        "add clouds",
        "add clouds",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Low,
        },
    )
    .await
    .unwrap();
    assert_eq!(p.versions.len(), 3);
    assert_eq!(p.current().parent.as_deref(), Some(v1.as_str()));
    let seen = transport.seen.lock().unwrap();
    assert_eq!(seen[0].reference, None);
    // The chosen model reaches both generation and refinement, and is recorded.
    assert_eq!(seen[0].model, ImageModel::Flare);
    assert_eq!(seen[1].model, ImageModel::Sunburst);
    assert_eq!(p.versions[1].model, Some(ImageModel::Sunburst));
    assert_eq!(p.versions[0].model, Some(ImageModel::Flare));
    assert_eq!(seen[1].reference.as_deref(), Some(original.as_slice()));
    assert_eq!(seen[2].reference.as_deref(), Some(original.as_slice()));
    drop(seen);

    // Restore v2 without losing anything.
    let s = store.lock().unwrap();
    let restored = s.select(&project.id, &v2).unwrap();
    assert_eq!(restored.selected, v2);
    assert_eq!(restored.versions.len(), 3);
}

#[tokio::test]
async fn a_failed_refinement_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let transport = Scripted::new(vec![Ok(vec![1]), Err(ImagineError::Refused)]);
    let project = work::generate(
        &store,
        &transport,
        "Cross",
        "Cross",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Medium,
        },
    )
    .await
    .unwrap();
    let before = std::fs::read(
        dir.path()
            .join(format!("imagine/projects/{}.json", project.id)),
    )
    .unwrap();

    let err = work::refine(
        &store,
        &transport,
        &project.id,
        &project.selected,
        "x",
        "x",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Medium,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err, ImagineError::Refused);
    let after = std::fs::read(
        dir.path()
            .join(format!("imagine/projects/{}.json", project.id)),
    )
    .unwrap();
    assert_eq!(before, after);
    assert_eq!(
        std::fs::read_dir(dir.path().join("imagine/files"))
            .unwrap()
            .count(),
        1
    );
}

#[tokio::test]
async fn a_cancelled_job_records_nothing_and_strays_are_swept() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    struct Never;
    impl ImageTransport for Never {
        fn image(&self, _: ImageRequest) -> BoxFuture<'_, Result<Vec<u8>, ImagineError>> {
            Box::pin(std::future::pending())
        }
    }
    let job = work::generate(
        &store,
        &Never,
        "x",
        "x",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Low,
        },
    );
    // Cancel = drop the future before it finishes.
    let _ = tokio::time::timeout(std::time::Duration::from_millis(10), job).await;
    assert!(store.lock().unwrap().list().unwrap().is_empty());

    // A stray file (job stopped after writing its image) goes on reopen.
    std::fs::write(dir.path().join("imagine/files/stray.png"), b"x").unwrap();
    drop(store);
    let _ = open(&dir);
    assert_eq!(
        std::fs::read_dir(dir.path().join("imagine/files"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn saves_are_recorded_and_delete_frees_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let transport = Scripted::new(vec![Ok(vec![1])]);
    let project = work::generate(
        &store,
        &transport,
        "x",
        "x",
        None,
        Look {
            model: ImageModel::Flare,
            quality: Quality::Low,
        },
    )
    .await
    .unwrap();
    let s = store.lock().unwrap();
    let p = s.mark_saved(&project.id, &project.selected).unwrap();
    assert_eq!(p.saved, vec![project.selected.clone()]);
    assert_eq!(s.list().unwrap().len(), 1);
    s.delete(&project.id).unwrap();
    assert!(s.list().unwrap().is_empty());
    assert_eq!(
        std::fs::read_dir(dir.path().join("imagine/files"))
            .unwrap()
            .count(),
        0
    );
    assert!(s.get("../x").is_err());
}

use kairo_imagine::{DeckPlan, DeckTheme, Layout, SlidePlan};

/// A real, decodable PNG, as the image model would return.
fn png(shade: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(32, 18, image::Rgba([shade, 60, 90, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn deck_plan(slides: &[(Layout, &str, bool)]) -> DeckPlan {
    DeckPlan {
        title: "AI for Church Media".into(),
        rhythm: Vec::new(),
        theme: DeckTheme::default(),
        background_prompt: Some("soft hills".into()),
        slides: slides
            .iter()
            .map(|(layout, title, keep)| SlidePlan {
                role: String::new(),
                layout: *layout,
                plan: String::new(),
                side: Default::default(),
                title: title.to_string(),
                eyebrow: String::new(),
                lead: String::new(),
                points: ["One point", "Another point"]
                    .map(|h| kairo_imagine::Point {
                        heading: h.into(),
                        ..Default::default()
                    })
                    .to_vec(),
                callout: String::new(),
                shapes: Vec::new(),
                notes: "Say hello.".into(),
                art_prompt: (*layout == Layout::ImageText).then(|| format!("art for {title}")),
                keep: *keep,
                source_slide: None,
            })
            .collect(),
    }
}

const LOOK: Look = Look {
    model: ImageModel::Flare,
    quality: Quality::Medium,
};

#[tokio::test]
async fn a_deck_is_written_then_drawn_and_edits_keep_what_stays() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let transport = Scripted::new(vec![Ok(png(1)), Ok(png(2)), Ok(png(3))]);
    let seen_progress = std::sync::Mutex::new(Vec::new());
    let progress = |step| {
        if let work::Step::Painting { done, total } = step {
            seen_progress.lock().unwrap().push((done, total));
        }
    };
    let mut plan = deck_plan(&[
        (Layout::Title, "AI for Church Media", false),
        (Layout::ImageText, "Captions", false),
        (Layout::Bullets, "Planning", false),
    ]);
    plan.slides[2].notes = "Remind the team to rehearse on Saturday.".into();
    plan.slides[2].shapes.push(
        serde_json::from_value(serde_json::json!({
            "kind": "rect", "x": 96, "y": 2, "w": 2, "h": 2,
            "color": "accent", "opacity": 1, "radius": 0,
        }))
        .unwrap(),
    );
    let deck = work::deck(
        &store,
        &transport,
        None,
        "3 slides",
        Some("Here you go".into()),
        &plan,
        LOOK,
        &progress,
    )
    .await
    .unwrap();
    assert_eq!(deck.kind, kairo_imagine::Kind::Deck);
    assert_eq!(
        deck.title, "AI for Church Media",
        "the deck is named by the assistant"
    );
    let v1 = deck.current().clone();
    assert_eq!(v1.slides.len(), 3);
    assert!(v1.theme.is_some() && v1.background.is_some());
    // One picture (the text-and-picture slide) and one background: 2 images, not 3.
    assert_eq!(seen_progress.lock().unwrap().last(), Some(&(2, 2)));
    assert!(v1.slides[1].art.is_some() && v1.slides[0].art.is_none());
    assert_eq!(v1.slides[2].points[1].heading, "Another point");
    // Pictures never ask for text; slides are drawn by Kairo at 1920x1080.
    assert!(
        transport
            .seen
            .lock()
            .unwrap()
            .iter()
            .all(|r| r.prompt.contains("No text"))
    );
    {
        let s = store.lock().unwrap();
        let img = image::load_from_memory(&s.read_file(&v1.slides[0].file).unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (1920, 1080));
    }

    // Insert in the middle and reorder the remaining slides.
    let mut plan = deck_plan(&[
        (Layout::Title, "unused", true),
        (Layout::Bullets, "Reflection", false),
        (Layout::Bullets, "unused", true),
        (Layout::ImageText, "unused", true),
    ]);
    for (slot, original) in [(0, 1), (2, 3), (3, 2)] {
        plan.slides[slot].source_slide = Some(format!("{}:{original}", v1.id));
    }
    plan.background_prompt = None;
    let revised = work::deck(
        &store,
        &transport,
        Some((&deck.id, &v1.id)),
        "insert and reorder",
        None,
        &plan,
        LOOK,
        &|_| {},
    )
    .await
    .unwrap();
    let v2 = revised.current();
    assert_eq!(
        v2.slides
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        ["AI for Church Media", "Reflection", "Planning", "Captions"]
    );
    for (slot, original) in [(0, 0), (2, 2), (3, 1)] {
        let mut retained = v2.slides[slot].clone();
        retained.file.clone_from(&v1.slides[original].file);
        retained.review.clone_from(&v1.slides[original].review);
        assert_eq!(retained, v1.slides[original]);
    }
    assert_eq!(v2.background, v1.background);
    assert_eq!(transport.seen.lock().unwrap().len(), 2);

    // Branch from the older selected version, delete the middle slide's
    // neighbors and edit its copy. Reusing its brief should reuse its art.
    let mut copy_only = deck_plan(&[(Layout::ImageText, "Live captions", false)]);
    copy_only.slides[0].source_slide = Some(format!("{}:2", v1.id));
    copy_only.slides[0].art_prompt = Some(v1.slides[1].prompt.clone());
    let branched = work::deck(
        &store,
        &transport,
        Some((&deck.id, &v1.id)),
        "keep captions only and rename the slide",
        None,
        &copy_only,
        LOOK,
        &|_| {},
    )
    .await
    .unwrap();
    let v3 = branched.current();
    assert_eq!(v3.parent.as_deref(), Some(v1.id.as_str()));
    assert_eq!(v3.slides.len(), 1);
    assert_eq!(v3.slides[0].title, "Live captions");
    assert_eq!(v3.slides[0].art, v1.slides[1].art);
    assert_eq!(transport.seen.lock().unwrap().len(), 2);

    // Invalid and duplicate references fail before even the first art request.
    let mut invalid = copy_only.clone();
    invalid.slides.push(invalid.slides[0].clone());
    for (parent, plan) in [(&v1.id, &invalid), (&v2.id, &copy_only)] {
        let result = work::deck(
            &store,
            &transport,
            Some((&deck.id, parent)),
            "invalid edit",
            None,
            plan,
            LOOK,
            &|_| {},
        )
        .await;
        assert!(matches!(result, Err(ImagineError::Api(_))));
    }
    assert_eq!(
        store.lock().unwrap().get(&deck.id).unwrap().versions.len(),
        3
    );
    assert_eq!(transport.seen.lock().unwrap().len(), 2);

    // A new art direction refreshes even a kept slide's illustration.
    let mut repaint = copy_only;
    repaint.slides[0].source_slide = Some(format!("{}:1", v3.id));
    repaint.slides[0].keep = true;
    repaint.theme.style = "paper collage".into();
    let repainted = work::deck(
        &store,
        &transport,
        Some((&deck.id, &v3.id)),
        "change the art direction",
        None,
        &repaint,
        LOOK,
        &|_| {},
    )
    .await
    .unwrap();
    assert_ne!(repainted.current().slides[0].art, v3.slides[0].art);
    assert_eq!(transport.seen.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn picture_only_slides_keep_the_original_file_in_a_revised_export() {
    use kairo_imagine::{Kind, NewVersion, Slide};
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let old = {
        let store = store.lock().unwrap();
        let file = store.write_image(&png(10)).unwrap();
        store
            .create(
                Kind::Deck,
                NewVersion {
                    instruction: "A legacy slide".into(),
                    model: LOOK.model,
                    quality: LOOK.quality,
                    file: file.clone(),
                    slides: vec![Slide {
                        title: "Original title".into(),
                        file,
                        notes: "Original notes".into(),
                        ..Slide::default()
                    }],
                    reply: None,
                    prompt: None,
                    theme: None,
                    background: None,
                    background_prompt: None,
                    deck_title: None,
                },
            )
            .unwrap()
    };
    let from = old.current();
    let mut plan = deck_plan(&[
        (Layout::Bullets, "Insert", false),
        (Layout::Title, "unused", true),
    ]);
    plan.background_prompt = None;
    plan.slides[1].source_slide = Some(format!("{}:1", from.id));
    let result = work::deck(
        &store,
        &Scripted::new(Vec::new()),
        Some((&old.id, &from.id)),
        "insert first",
        None,
        &plan,
        LOOK,
        &|_| {},
    )
    .await
    .unwrap();
    assert_eq!(result.current().slides[1], from.slides[0]);
    let (_, pptx) = work::export_pptx(&store, &old.id, &result.selected).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pptx)).unwrap();
    use std::io::Read;
    let mut xml = String::new();
    zip.by_name("ppt/slides/slide2.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("<p:pic>"));
}

#[tokio::test]
async fn a_deck_that_fails_part_way_records_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let transport = Scripted::new(vec![Ok(png(1)), Err(ImagineError::Refused)]);
    let plan = deck_plan(&[
        (Layout::ImageText, "A", false),
        (Layout::ImageText, "B", false),
    ]);
    let err = work::deck(
        &store,
        &transport,
        None,
        "2 slides",
        None,
        &plan,
        LOOK,
        &|_| {},
    )
    .await
    .unwrap_err();
    assert_eq!(err, ImagineError::Refused);
    // The second run downloads both assets, but the second is unreadable.
    // A failure in composition must also roll back the files already written.
    let damaged = Scripted::new(vec![Ok(png(1)), Ok(vec![1, 2, 3])]);
    assert!(
        work::deck(
            &store,
            &damaged,
            None,
            "2 slides",
            None,
            &plan,
            LOOK,
            &|_| {},
        )
        .await
        .is_err()
    );
    assert!(store.lock().unwrap().list().unwrap().is_empty());
    assert_eq!(
        std::fs::read_dir(dir.path().join("imagine/files"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn the_plan_streams_thoughts_and_falls_back_without_them() {
    use serde_json::{Value, json};
    struct Planner {
        stream_ok: bool,
    }
    fn answer() -> Value {
        let plan = json!({"reply": "One image coming up.", "action": "image", "image_prompt": "a dove", "deck": null});
        json!({"output": [{"type": "message", "content": [{"type": "output_text", "text": plan.to_string()}]}]})
    }
    impl ImageTransport for Planner {
        fn image(&self, _: ImageRequest) -> BoxFuture<'_, Result<Vec<u8>, ImagineError>> {
            Box::pin(async { Ok(vec![1]) })
        }
        fn respond(&self, body: Value) -> BoxFuture<'_, Result<Value, ImagineError>> {
            assert!(
                body.get("reasoning").is_none(),
                "the fallback asks without summaries"
            );
            Box::pin(async { Ok(answer()) })
        }
        fn respond_streaming<'a>(
            &'a self,
            body: Value,
            thought: &'a (dyn Fn(&str) + Send + Sync),
        ) -> BoxFuture<'a, Result<Value, ImagineError>> {
            assert_eq!(body["reasoning"]["summary"], "auto");
            let ok = self.stream_ok;
            Box::pin(async move {
                if ok {
                    thought("Picking ");
                    thought("a dove");
                    Ok(answer())
                } else {
                    Err(ImagineError::Api("summaries need verification".into()))
                }
            })
        }
    }
    let heard = std::sync::Mutex::new(String::new());
    let listen = |s: &str| heard.lock().unwrap().push_str(s);
    let plan = work::plan(&Planner { stream_ok: true }, None, "a dove", &listen)
        .await
        .unwrap();
    assert_eq!(plan.image_prompt.as_deref(), Some("a dove"));
    assert_eq!(*heard.lock().unwrap(), "Picking a dove");

    let plan = work::plan(&Planner { stream_ok: false }, None, "a dove", &|_| {})
        .await
        .unwrap();
    assert_eq!(plan.reply, "One image coming up.");
}
