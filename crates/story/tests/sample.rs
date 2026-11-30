//! The importer on a real Storyline file.
//!
//! The file is the author's own, so it is not in the repository: point
//! `SCORMCRAFT_STORY_SAMPLE` at a `.story` file (it defaults to the one the
//! feature was built against). The test skips when there is none.

use std::path::PathBuf;

use scormcraft_core::schema::{BlockKind, SlideKind};
use scormcraft_core::Validate;

const DEFAULT_SAMPLE: &str = "/Users/jasonsutter/Downloads/Simple_JediCourse_100825.story";

fn sample() -> Option<Vec<u8>> {
    let path = std::env::var_os("SCORMCRAFT_STORY_SAMPLE").map_or_else(|| PathBuf::from(DEFAULT_SAMPLE), PathBuf::from);
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            eprintln!("skipping: no Storyline sample at {} ({e}); set SCORMCRAFT_STORY_SAMPLE", path.display());
            None
        }
    }
}

#[test]
fn imports_the_real_sample() {
    let Some(bytes) = sample() else { return };
    let got = scormcraft_story::import(&bytes).expect("the sample imports");
    let course = &got.course;
    assert!(course.check().is_ok(), "the course validates");

    println!("notes ({}):", got.notes.len());
    for n in &got.notes {
        println!("  - {n}");
    }
    let slides: Vec<_> = course.slides().collect();
    println!("{} scenes, {} slides, {} assets", course.scenes.len(), slides.len(), got.assets.len());
    for scene in &course.scenes {
        println!("scene {:?}: {} slides", scene.name, scene.slides.len());
        for s in &scene.slides {
            println!(
                "  {:?} blocks={} layers={} triggers={} audio={} cues={}",
                s.base.name,
                s.all_blocks().len(),
                s.base.layers.len(),
                s.base.triggers.len(),
                s.base.audio.is_some(),
                s.base.audio.as_ref().map_or(0, |a| a.captions.values().map(Vec::len).sum::<usize>())
            );
        }
    }

    assert_eq!(slides.len(), 11);
    let scenes: Vec<_> = course.scenes.iter().map(|s| (s.name.as_str(), s.slides.len())).collect();
    assert_eq!(scenes, [("Introduction", 10), ("Conclusion", 1)]);
    assert_eq!(course.stage_size.width, 960);
    assert_eq!(course.stage_size.height, 540);

    let texts = slides
        .iter()
        .flat_map(|s| s.all_blocks())
        .filter(|b| matches!(b.kind, BlockKind::Text { .. }))
        .count();
    assert!(texts > 20, "text blocks were imported");

    let narrated = slides.iter().filter(|s| s.base.audio.is_some()).count();
    assert!(narrated >= 8, "slide narration was mapped ({narrated})");
    let captioned = slides.iter().filter_map(|s| s.base.audio.as_ref()).filter(|a| !a.captions.is_empty()).count();
    assert!(captioned >= 8, "captions were mapped ({captioned})");
    assert!(slides.iter().filter_map(|s| s.base.audio.as_ref()).any(|a| !a.generated.is_empty()), "AI narration scripts were kept");

    let quizzes = slides.iter().filter(|s| matches!(s.kind, SlideKind::Quiz { .. })).count();
    assert_eq!(quizzes, 3, "the three question slides");
    assert!(slides.iter().any(|s| matches!(s.kind, SlideKind::Results { .. })));
    assert_eq!(course.variables.len(), 8);
    assert!(got.assets.iter().any(|a| a.mime_type == "audio/mpeg"));
    assert!(got.assets.iter().any(|a| a.mime_type == "image/jpeg"));
}
