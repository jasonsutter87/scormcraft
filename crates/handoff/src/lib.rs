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
