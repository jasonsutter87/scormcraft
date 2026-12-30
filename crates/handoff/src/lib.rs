//! A course as a project file for another authoring tool.
//!
//! What comes out is meant to be opened and worked on there, not played: each
//! thing on a slide is an object of its own, with its text as text. The two
//! tools draw and time things their own way, so some of a course has no
//! counterpart; [`Exported::notes`] says what was changed or left out.
//!
//! - [`flat`] walks a course the way the player draws it and leaves a list of
//!   plain objects for each slide (with [`flow`] for the places a browser
//!   would work out, [`text`], [`color`] and [`picture`]).
//! - [`story`] writes them as an Articulate Storyline project, [`pptx`] as a
//!   PowerPoint deck.

mod color;
mod flat;
mod flow;
mod guid;
mod notes;
mod picture;
mod pptx;
mod story;
mod text;
mod xml;

use scormcraft_core::schema::Course;
use scormcraft_core::MediaSrc;

/// Most bytes of XML for one slide, and for the whole file. A few words can
/// become many (a variable's value, a trigger for each part of a group, a
/// slide again under each of its layers), so what is written is counted too.
const MAX_SLIDE_XML: usize = 48 * 1024 * 1024;
const MAX_XML: usize = 192 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    pub bytes: Vec<u8>,
    /// What the file doesn't have, or has another way, for the author to read.
    pub notes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum HandoffError {
    #[error("the course has no slides to export")]
    Empty,
    #[error("the course has too much on its slides to export to another tool: split it into smaller courses")]
    TooMuch,
    #[error("the file couldn't be written: {0}")]
    Zip(#[from] zip::result::ZipError),
}

/// The tool to write a project for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Articulate Storyline. Experimental: Articulate doesn't publish the
    /// format, so it is written after files Storyline saved.
    Storyline,
    PowerPoint,
}

impl Tool {
    /// `story` or `pptx`, as the API's `format` names them beside the packages for an LMS.
    pub fn parse(name: &str) -> Option<Tool> {
        [Tool::Storyline, Tool::PowerPoint].into_iter().find(|t| t.name() == name)
    }

    /// The format's name, which is also the end of its files' names.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Storyline => "story",
            Tool::PowerPoint => "pptx",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            // As a zip, which is what it is: the format has no name of its own.
            Tool::Storyline => "application/zip",
            Tool::PowerPoint => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        }
    }
}

/// `course` as a project for `tool`. `load` gives the bytes of a media file;
/// one it doesn't have is left out, with a note.
pub fn export(course: &Course, tool: Tool, load: impl Fn(&MediaSrc) -> Option<Vec<u8>>) -> Result<Exported, HandoffError> {
    let (deck, notes) = flat::flatten(course, &load)?;
    if deck.slides().next().is_none() {
        return Err(HandoffError::Empty);
    }
    let write = match tool {
        Tool::Storyline => story::write,
        Tool::PowerPoint => pptx::write,
    };
    let (bytes, notes) = write(&deck, notes, course.id.as_str())?;
    Ok(Exported { bytes, notes: notes.finish() })
}

/// Whether `file` is a project [`export`] wrote and nobody has saved since:
/// one that may be written over without losing work done in the other tool.
pub fn is_untouched(file: impl std::io::Read + std::io::Seek, tool: Tool) -> bool {
    use std::io::Read;
    let Ok(mut zip) = zip::ZipArchive::new(file) else { return false };
    // Each tool puts its own name or the time in here when it saves.
    let (part, mark) = match tool {
        Tool::Storyline => (".psmdcp", story::WHEN),
        Tool::PowerPoint => ("docProps/app.xml", "<Application>SCORMCraft</Application>"),
    };
    let Some(name) = zip.file_names().filter_map(|n| n.ok()).find(|n| n.ends_with(part)).map(|n| n.to_string()) else { return false };
    let mut text = String::new();
    zip.by_name(&name).is_ok_and(|f| f.take(100_000).read_to_string(&mut text).is_ok()) && text.contains(mark)
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

/// Tests of the limits, which are small in this crate's own tests.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    use super::common::{course, id};

    /// Each fade of a picture is a picture of its own, and each slide has its
    /// master's words: neither may make a small course into a huge file.
    #[test]
    fn a_small_course_cannot_become_a_huge_file() {
        let mut x = 1u32;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes()
        };
        let pic = image::RgbaImage::from_fn(160, 90, |_, _| image::Rgba(noise()));
        let mut png = std::io::Cursor::new(Vec::new());
        pic.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let blocks: Vec<_> = (0..60)
            .map(|i| json!({ "id": id("block", i + 1), "type": "image", "src": "media/a.png", "alt": { "en": "x" }, "crop": { "x": 0, "y": 0, "width": 1.0 - 0.002 * f64::from(i + 1), "height": 1 }, "position": { "x": 0, "y": 0 }, "size": { "width": 1280, "height": 720 } }))
            .collect();
        let out = export(&course(json!({ "blocks": blocks })), Tool::PowerPoint, |_| Some(png.clone())).unwrap();
        assert!(out.bytes.len() < 1_500_000, "{} bytes", out.bytes.len());
        assert!(out.notes.iter().any(|n| n.contains("shown in very many ways")), "{:?}", out.notes);

        let words = format!("<p>{}</p>", "<b>a</b> <i>b</i> ".repeat(270));
        let text: Vec<_> = (0..10).map(|i| json!({ "id": id("block", i + 1), "type": "text", "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 50 }, "content": { "en": words } })).collect();
        let mut c = serde_json::to_value(course(json!({ "slideMasterId": id("master", 1) }))).unwrap();
        c["slideMasters"] = json!([{ "id": id("master", 1), "name": "M", "blocks": text }]);
        let first = c["scenes"][0]["slides"][0].clone();
        c["scenes"][0]["slides"] = (0..20)
            .map(|i| {
                let mut s = first.clone();
                s["id"] = json!(id("slide", i + 1));
                s
            })
            .collect();
        let c: Course = serde_json::from_value(c).unwrap();
        assert!(matches!(export(&c, Tool::PowerPoint, |_| None), Err(HandoffError::TooMuch)));
    }
}
