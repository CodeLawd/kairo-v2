//! Local comparison of the actual Imagine image requests. See evaluation/README.md.
use std::env;
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::GenericImageView;
use kairo_imagine::agent::{parse_plan, plan_body_for_comparison, planner_message};
use kairo_imagine::openai::{endpoint, request_body};
use kairo_imagine::{ImageModel, ImageRequest, ImageTransport, OwnKeyTransport, Project, Quality};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Case {
    prompt: String,
    style: Option<String>,
    attachment: Option<Attachment>,
    /// False for reproductions that use a representative request.
    original_prompt: bool,
    /// An exact captured production brief can anchor the matrix.
    compiled_prompt: Option<String>,
    /// A previous run whose exact current and purpose-aware briefs should be replayed.
    briefs_from_report: Option<PathBuf>,
    lyrics: Option<String>,
    reference: Option<PathBuf>,
    project: Option<PathBuf>,
    chatgpt_image: Option<PathBuf>,
    imagine_image: Option<PathBuf>,
    chatgpt_context: Option<Value>,
    imagine_context: Option<Value>,
    #[serde(default = "two")]
    samples: usize,
    #[serde(default)]
    rewrite_model: ImageModel,
    #[serde(default)]
    rewrite_quality: Quality,
}

#[derive(Deserialize)]
struct Attachment {
    name: String,
    text: String,
}

impl Case {
    fn planner_message(&self) -> String {
        planner_message(
            &self.prompt,
            self.style.as_deref(),
            self.attachment
                .as_ref()
                .map(|a| (a.name.as_str(), a.text.as_str())),
        )
        .trim()
        .to_owned()
    }
}

fn two() -> usize {
    2
}

fn initial_briefs(case: &Case, message: &str, base: &Path) -> Result<Value> {
    let mut briefs = json!({"raw": case.prompt, "current": case.compiled_prompt});
    if case.prompt != message {
        briefs["composed"] = json!(message);
    }
    if let Some(path) = &case.briefs_from_report {
        let previous: Value = serde_json::from_slice(&fs::read(base.join(path))?)?;
        if previous["typed_prompt"].as_str() != Some(case.prompt.as_str())
            || previous["effective_planner_message"].as_str() != Some(message)
        {
            return Err("the previous report used different prompt inputs".into());
        }
        for variant in ["current", "purpose_aware"] {
            let saved = previous["briefs"][variant]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("the previous report lacks a {variant} brief"))?;
            if variant == "current" && case.compiled_prompt.as_deref().is_some_and(|s| s != saved) {
                return Err("compiled_prompt differs from the previous report".into());
            }
            briefs[variant] = json!(saved);
        }
    }
    Ok(briefs)
}

fn save_json(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn finish_report(path: &Path, report: &mut Value, expected: Option<usize>) -> Result<()> {
    let Some(expected) = expected else {
        return save_json(path, report);
    };
    let successful = report["runs"]
        .as_array()
        .iter()
        .flat_map(|runs| runs.iter())
        .filter(|run| run.get("image").is_some())
        .count();
    let complete = successful == expected;
    report["successful_samples"] = json!(successful);
    report["missing_samples"] = json!(expected.saturating_sub(successful));
    report["status"] = json!(if complete { "complete" } else { "incomplete" });
    save_json(path, report)?;
    if !complete {
        return Err(format!(
            "live comparison incomplete: saved {successful} of {expected} required samples; see {}",
            path.display()
        )
        .into());
    }
    Ok(())
}

fn save_image(dir: &Path, id: &str, bytes: &[u8]) -> Result<Value> {
    let format = image::guess_format(bytes)?;
    let (width, height) = image::load_from_memory(bytes)?.dimensions();
    let extension = format
        .extensions_str()
        .first()
        .ok_or("unknown image extension")?;
    let file = format!("{id}.{extension}");
    let path = dir.join(&file);
    fs::write(&path, bytes)?;
    if fs::read(path)? != bytes {
        return Err("the saved image differs from the provider bytes".into());
    }
    Ok(
        json!({"file": file, "format": extension, "width": width, "height": height, "bytes": bytes.len()}),
    )
}

async fn compile(
    transport: &OwnKeyTransport,
    project: Option<&Project>,
    prompt: &str,
    purpose_aware: bool,
) -> Result<(String, Value)> {
    let request = plan_body_for_comparison(project, prompt, purpose_aware);
    let mut stream = request.clone();
    stream["reasoning"] = json!({"effort": "medium", "summary": "auto"});
    stream["stream"] = json!(true);
    let mut requests = vec![stream.clone()];
    let started = Instant::now();
    let streamed = transport.respond_streaming(stream, &|_| {}).await;
    let response = match streamed {
        Ok(response) => response,
        Err(
            kairo_imagine::ImagineError::Api(_) | kairo_imagine::ImagineError::NeedsVerification,
        ) => {
            requests.push(request.clone());
            transport.respond(request).await?
        }
        Err(err) => return Err(err.into()),
    };
    let compiled = parse_plan(&response, project)?
        .image_prompt
        .ok_or("the planner produced no image brief")?;
    let details = json!({
        "requests": requests, "brief": compiled,
        "reported_model": response.get("model"), "usage": response.get("usage"),
        "calls": requests.len(), "elapsed_ms": started.elapsed().as_millis(),
    });
    Ok((compiled, details))
}

fn estimated_image_cost(usage: &Value) -> Option<f64> {
    let input = usage.get("input_tokens_details")?;
    let text = input.get("text_tokens")?.as_u64()? as f64;
    let image = input.get("image_tokens")?.as_u64()? as f64;
    let output = usage.get("output_tokens")?.as_u64()? as f64;
    // Both 2.6 models' published uncached rates, checked 2026-11-29.
    Some((text * 5. + image * 8. + output * 30.) / 1_000_000.)
}

fn blind_sheet(
    path: &Path,
    entries: &mut [(String, Value)],
    lyrics: Option<&str>,
    incomplete: bool,
) -> Result<()> {
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    // UUID v4 order produces a different blind order every run.
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><title>Imagine image review</title>
<style>
body{font:16px system-ui;background:#191b20;color:#eee;margin:24px}
main{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,420px),1fr));gap:20px}
figure{margin:0}figure div{position:relative;aspect-ratio:16/9;background:#141418}
img{width:100%;height:100%;object-fit:contain}
p.overlay{position:absolute;inset:0;display:grid;place-content:center;text-align:center;color:white;pointer-events:none;white-space:pre-line;font-size:clamp(16px,2.5vw,32px);font-weight:700}
</style>
<h1>Imagine image review</h1>
<p>Rank visual appeal, fidelity to the brief and slide usefulness separately. Record ties and your first correction.</p>
<style>.overlay[hidden]{display:none}</style>"#,
    );
    if incomplete {
        html.push_str(
            "<p><strong>Incomplete live run.</strong> Some required samples are missing.</p>",
        );
    }
    if lyrics.is_some() {
        html.push_str(r#"<label><input type="checkbox" checked onchange="document.querySelectorAll('.overlay').forEach(e=>e.hidden=!this.checked)"> Show lyric overlay</label>"#);
    }
    html.push_str("<main>");
    let mut ratings =
        String::from("id,visual_appeal,prompt_fidelity,slide_usefulness,first_correction\n");
    for (id, image) in entries {
        let file = image["file"].as_str().ok_or("missing image file")?;
        let overlay = lyrics.map_or_else(String::new, |s| {
            format!(r#"<p class="overlay">{}</p>"#, escape(s))
        });
        writeln!(
            html,
            r#"<figure><div><img src="{file}" alt="Sample {id}">{overlay}</div><figcaption>{id}</figcaption></figure>"#
        )?;
        writeln!(ratings, "{id},,,,")?;
    }
    fs::write(path.join("review.html"), format!("{html}</main>"))?;
    fs::write(path.join("ratings.csv"), ratings)?;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let live = match args.as_slice() {
        [_, _] => false,
        [_, _, flag] if flag == "--live" => true,
        _ => return Err("usage: image_eval CASE.json NEW_OUTPUT_DIR [--live]".into()),
    };
    let input = Path::new(&args[0]);
    let out = Path::new(&args[1]);
    let base = input.parent().ok_or("no case parent directory")?;
    let case: Case = serde_json::from_slice(&fs::read(input)?)?;
    if case.prompt.trim().is_empty()
        || !(1..=5).contains(&case.samples)
        || case
            .compiled_prompt
            .as_ref()
            .is_some_and(|brief| brief.trim().is_empty())
    {
        return Err("provide a prompt and 1 to 5 samples".into());
    }
    let project: Option<Project> = case
        .project
        .as_ref()
        .map(|file| {
            serde_json::from_slice(&fs::read(base.join(file))?)
                .map_err(Into::<Box<dyn Error>>::into)
        })
        .transpose()?;
    let reference = case
        .reference
        .as_ref()
        .map(|file| fs::read(base.join(file)))
        .transpose()?;
    if let Some(bytes) = &reference
        && image::guess_format(bytes)? != image::ImageFormat::Png
    {
        return Err("use the same PNG reference for each edit".into());
    }
    let effective_message = case.planner_message();
    let mut briefs = initial_briefs(&case, &effective_message, base)?;
    let key = live.then(|| env::var("OPENAI_API_KEY")).transpose()?;
    fs::create_dir(out)?;
    fs::copy(input, out.join("case.json"))?;
    let images = out.join("images");
    fs::create_dir(&images)?;
    let mut entries = Vec::new();
    let mut sources = Vec::new();
    let reproduction =
        !case.original_prompt || case.chatgpt_image.is_none() || case.imagine_image.is_none();
    if let Some(bytes) = &reference {
        save_image(out, "reference", bytes)?;
    }
    for (provider, path) in [
        ("ChatGPT", case.chatgpt_image.as_deref()),
        ("Imagine", case.imagine_image.as_deref()),
    ] {
        if let Some(path) = path {
            let id = Uuid::new_v4().simple().to_string()[..12].to_owned();
            let image = save_image(&images, &id, &fs::read(base.join(path))?)?;
            entries.push((id.clone(), image.clone()));
            sources.push(json!({"id": id, "provider": provider, "image": image}));
        }
    }
    let mut variants = Vec::new();
    for model in ImageModel::ALL {
        for quality in [Quality::Medium, Quality::High] {
            variants.push(("current", model, quality));
        }
    }
    if !variants.contains(&("current", case.rewrite_model, case.rewrite_quality)) {
        variants.push(("current", case.rewrite_model, case.rewrite_quality));
    }
    variants.extend(
        ["raw", "purpose_aware"].map(|variant| (variant, case.rewrite_model, case.rewrite_quality)),
    );
    if briefs.get("composed").is_some() {
        variants.push(("composed", case.rewrite_model, case.rewrite_quality));
    }
    let transport = key.map(OwnKeyTransport::new);
    let expected = live.then_some(variants.len() * case.samples);
    let report_path = out.join("report.json");
    let mut report = json!({
        "reproduction": reproduction, "live": live, "inputs": sources,
        "chatgpt_context": case.chatgpt_context, "imagine_context": case.imagine_context,
        "typed_prompt": case.prompt, "effective_planner_message": effective_message,
        "briefs_from_report": case.briefs_from_report,
        "planner": [], "briefs": briefs, "samples_per_variant": case.samples,
        "documented_configuration_date": "2026-11-29",
        "documented_image_formats": ["png", "jpeg", "webp"],
        "documented_default_format": "png",
        "provider_image_calls": 0, "runs": [],
        "status": if live { "in_progress" } else { "dry_run" },
        "expected_samples": expected,
        "planned_variants": variants.iter().map(|(brief, model, quality)| {
            json!({"variant": brief, "model": model, "quality": quality})
        }).collect::<Vec<_>>(),
    });
    save_json(&report_path, &report)?;
    if let Some(transport) = &transport {
        let setup = async {
            transport.verify().await?;
            for (variant, revised) in [("current", false), ("purpose_aware", true)] {
                if briefs[variant].is_string() {
                    continue;
                }
                let (brief, details) =
                    compile(transport, project.as_ref(), &effective_message, revised).await?;
                briefs[variant] = json!(brief);
                report["briefs"] = briefs.clone();
                report["planner"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"variant": variant, "details": details}));
            }
            Ok::<(), Box<dyn Error>>(())
        }
        .await;
        if let Err(error) = setup {
            report["setup_error"] = json!(error.to_string());
            return finish_report(&report_path, &mut report, expected);
        }
    }
    for (variant, model, quality) in variants {
        let prompt = briefs[variant].as_str();
        let request = ImageRequest {
            model,
            quality,
            prompt: prompt.unwrap_or_default().into(),
            reference: reference.clone(),
            transparent: false,
        };
        let mut body = request_body(&request);
        body["prompt"] = json!(prompt);
        if reference.is_some() {
            body["images"] = json!([{"image_url": "same local reference.png in every run"}]);
        }
        let count = if live { case.samples } else { 1 };
        for _ in 0..count {
            let id = Uuid::new_v4().simple().to_string()[..12].to_owned();
            let mut run = json!({"id": id, "variant": variant, "endpoint": endpoint(&request), "request": body});
            if let Some(transport) = &transport {
                let started = Instant::now();
                let result = transport.image_with_metadata(&request).await;
                run["elapsed_ms"] = json!(started.elapsed().as_millis());
                match result {
                    Ok((bytes, metadata)) => {
                        match save_image(&images, &id, &bytes) {
                            Ok(image) => {
                                entries.push((id.clone(), image.clone()));
                                run["image"] = image;
                            }
                            Err(error) => run["error"] = json!(error.to_string()),
                        }
                        run["estimated_uncached_image_usd"] =
                            json!(estimated_image_cost(&metadata["usage"]));
                        run["provider_reported"] = metadata;
                    }
                    Err(error) => run["error"] = json!(error.to_string()),
                }
                report["provider_image_calls"] =
                    json!(report["provider_image_calls"].as_u64().unwrap_or_default() + 1);
            }
            report["runs"].as_array_mut().unwrap().push(run);
            save_json(&report_path, &report)?;
        }
    }
    let completion = finish_report(&report_path, &mut report, expected);
    blind_sheet(
        &images,
        &mut entries,
        case.lyrics.as_deref(),
        report["status"] == "incomplete",
    )?;
    completion?;
    println!("Saved comparison files to {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_planners_use_the_composer_style_and_attachment() {
        let case: Case = serde_json::from_value(json!({
            "prompt": "Make a background", "original_prompt": true,
            "style": "Watercolour",
            "attachment": {"name": "brief.txt", "text": "Leave room at the bottom."}
        }))
        .unwrap();
        let message = case.planner_message();
        let briefs = initial_briefs(&case, &message, Path::new(".")).unwrap();
        assert_eq!(briefs["raw"], case.prompt);
        assert_eq!(briefs["composed"], message);
        assert_eq!(
            message,
            "Make a background\n\nStyle: Watercolour\n\nAttached source (brief.txt):\nLeave room at the bottom."
        );
        for purpose_aware in [false, true] {
            let request = plan_body_for_comparison(None, &message, purpose_aware);
            assert_eq!(request["input"][2]["content"], message);
        }
    }

    #[test]
    fn replay_requires_matching_inputs_and_both_exact_briefs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        let case: Case = serde_json::from_value(json!({
            "prompt": "Blue light", "original_prompt": false, "briefs_from_report": "report.json"
        }))
        .unwrap();
        let mut previous = json!({
            "typed_prompt": case.prompt, "effective_planner_message": case.prompt,
            "briefs": {"current": " Original brief. ", "purpose_aware": "Purpose\naware."}
        });
        save_json(&path, &previous).unwrap();
        let replay = || initial_briefs(&case, &case.planner_message(), dir.path());
        let briefs = replay().unwrap();
        assert!(briefs.get("composed").is_none());
        for variant in ["current", "purpose_aware"] {
            assert_eq!(briefs[variant], previous["briefs"][variant]);
        }
        previous["effective_planner_message"] = json!("Different style");
        save_json(&path, &previous).unwrap();
        assert!(replay().is_err());
        previous["effective_planner_message"] = json!(case.prompt);
        previous["briefs"]["purpose_aware"] = Value::Null;
        save_json(&path, &previous).unwrap();
        assert!(replay().is_err());
    }

    #[test]
    fn a_missing_sample_fails_after_persisting_the_partial_report() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        let mut report = json!({"status": "in_progress", "runs": [
            {"variant": "raw", "image": {"file": "approved.png"}},
            {"variant": "current", "error": "model unavailable"}
        ]});
        let failure = finish_report(&path, &mut report, Some(2)).unwrap_err();
        assert!(
            failure
                .to_string()
                .contains("saved 1 of 2 required samples")
        );
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["status"], "incomplete");
        assert_eq!(saved["missing_samples"], 1);
        assert_eq!(saved["runs"][1]["error"], "model unavailable");

        report["runs"][1] = json!({"variant": "current", "image": {"file": "current.png"}});
        finish_report(&path, &mut report, Some(2)).unwrap();
        assert_eq!(report["status"], "complete");
        assert_eq!(report["missing_samples"], 0);
    }
}
