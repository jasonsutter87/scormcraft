//! Import of a real deck, when one is available.
//!
//! The deck is read from `SCORMCRAFT_PPTX_SAMPLE` (default
//! `~/Desktop/sith_training.pptx`) and never copied or modified; without it
//! the test prints a note and passes. What it expects is worked out from the
//! deck's own XML, so it holds for any deck, not one particular file.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::path::PathBuf;

use scormcraft_core::schema::{BlockKind, Course};
use scormcraft_core::Validate;

fn sample() -> Option<Vec<u8>> {
    let path = std::env::var_os("SCORMCRAFT_PPTX_SAMPLE").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Desktop/sith_training.pptx")
    });
    match std::fs::read(&path) {
        Ok(b) => Some(b),
        Err(e) => {
            println!("skipping: no sample deck at {} ({e}); set SCORMCRAFT_PPTX_SAMPLE to run this test", path.display());
            None
        }
    }
}

/// Read one part of the deck as text.
fn part(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut s = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut s).ok()?;
    Some(s)
}

/// The speaker notes of slide `n`, read straight from the XML.
fn expected_notes(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, n: usize) -> Option<String> {
    let rels = part(zip, &format!("ppt/slides/_rels/slide{n}.xml.rels"))?;
    let target = rels.split("Target=\"").skip(1).map(|t| t.split('"').next().unwrap_or("")).find(|t| t.contains("notesSlide"))?;
    let xml = part(zip, &format!("ppt/{}", target.trim_start_matches("../")))?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let mut lines = Vec::new();
    for sp in doc.descendants().filter(|d| d.has_tag_name("sp")) {
        let is_body = sp.descendants().any(|d| d.has_tag_name("ph") && d.attribute("type") == Some("body"));
        if !is_body {
            continue;
        }
        for p in sp.descendants().filter(|d| d.has_tag_name("p")) {
            lines.push(p.descendants().filter(|d| d.has_tag_name("t")).filter_map(|t| t.text()).collect::<String>());
        }
    }
    let joined = lines.join("\n");
    let joined = joined.trim();
    (!joined.is_empty()).then(|| joined.to_owned())
}

#[test]
fn imports_the_sample_deck() {
    let Some(bytes) = sample() else { return };
    assert!(scormcraft_pptx::is_pptx(&bytes));
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).expect("a zip");
    let got = scormcraft_pptx::import(&bytes).expect("the deck imports");
    let c: &Course = &got.course;

    // Slide count: as many as the deck lists.
    let listed = part(&mut zip, "ppt/presentation.xml").unwrap().matches("<p:sldId ").count();
    let slides: Vec<_> = c.slides().collect();
    assert_eq!(slides.len(), listed);
    assert_eq!(got.slides, listed);
    println!("deck: {:?}, {} slides, stage {}x{}", c.metadata.title, slides.len(), c.stage_size.width, c.stage_size.height);

    // Titles: every slide is named from its own text, not "Slide N".
    for (i, s) in slides.iter().enumerate() {
        let name = s.base.name.as_str();
        let texts: Vec<String> = s
            .base
            .blocks
            .iter()
            .filter_map(|b| match &b.kind {
                BlockKind::Text { content, .. } => content.0.values().next().cloned(),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t.contains(&name.replace('&', "&amp;"))), "slide {} is named {name:?}, which is not in its text", i + 1);
        assert_ne!(name, format!("Slide {}", i + 1));
        println!("slide {:>2}: {name:?}", i + 1);
    }

    // Pictures become image blocks and assets.
    let mut expected_pics = 0;
    let mut files = BTreeSet::new();
    for n in 1..=listed {
        expected_pics += part(&mut zip, &format!("ppt/slides/slide{n}.xml")).unwrap().matches("<p:pic>").count();
        let rels = part(&mut zip, &format!("ppt/slides/_rels/slide{n}.xml.rels")).unwrap();
        for t in rels.split("Target=\"").skip(1).map(|t| t.split('"').next().unwrap_or("")) {
            if t.contains("/media/") {
                files.insert(t.trim_start_matches("../").to_owned());
            }
        }
    }
    let images = slides.iter().flat_map(|s| s.all_blocks()).filter(|b| matches!(b.kind, BlockKind::Image { .. })).count();
    assert_eq!(images, expected_pics, "every picture is an image block");
    assert_eq!(got.assets.len(), files.len(), "every picture file is an asset, once");
    assert!(got.assets.iter().all(|a| a.mime_type.starts_with("image/") && !a.bytes.is_empty()));
    println!("assets: {} files, {} bytes", got.assets.len(), got.assets.iter().map(|a| a.bytes.len()).sum::<usize>());

    // Notes: exactly what the deck's notes pages hold.
    let mut with_notes = 0;
    for (i, s) in slides.iter().enumerate() {
        let want = expected_notes(&mut zip, i + 1);
        assert_eq!(s.base.notes, want, "notes of slide {}", i + 1);
        with_notes += usize::from(want.is_some());
    }
    println!("speaker notes: {with_notes} of {} slides have text", slides.len());

    c.check().expect("the course validates");
    println!("import notes: {}", got.notes.len());
    for n in &got.notes {
        println!("  - {n}");
    }
}
