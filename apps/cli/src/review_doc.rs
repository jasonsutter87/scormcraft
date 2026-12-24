//! Review documents: a course as a PDF handout or a Word file, for
//! reviewers and subject experts to read and mark up.
//!
//! What goes in is decided once, as a [`ReviewDocument`] (see
//! `scormcraft_export`); the PDF page and the Word file both draw that. The
//! slide pictures come from a browser already on the computer, as for
//! `slide_picture`. A Word file can be made without one, just without
//! pictures, and says so; a PDF is printed by the browser, so without one
//! there is no PDF and the message says what to install.

use std::collections::HashMap;

use scormcraft_core::schema::Course;
use scormcraft_core::MediaSrc;
use scormcraft_export::{review_document, review_document_html, Labels, PictureData, PictureKey};

pub use scormcraft_export::Parts;

use crate::picture;
use crate::target::Target;

/// Widest a slide picture is drawn for a document, in pixels.
const PICTURE_WIDTH: f64 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Docx,
}

impl Format {
    /// `pdf` or `docx` (also `word`), as written in a file name or on the command line.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().trim_start_matches('.') {
            "pdf" => Some(Format::Pdf),
            "docx" | "word" => Some(Format::Docx),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Docx => "docx",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Format::Pdf => "application/pdf",
            Format::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        }
    }
}

/// A finished document.
#[derive(Debug)]
pub struct Made {
    pub bytes: Vec<u8>,
    /// Things the person should know: pictures that are missing, and why.
    pub warnings: Vec<String>,
}

/// What a person is told when there is no browser to draw slides with.
pub const NO_BROWSER: &str = "no browser was found to draw the slides: install Chrome, Edge, Brave or Chromium (or set SCORMCRAFT_BROWSER to one)";

/// Make the document for `course`. `media` holds the files its pictures
/// use (any others are ignored); `language` is the locale to read text in.
pub fn make(course: &Course, media: &[(MediaSrc, Vec<u8>)], parts: &Parts, language: Option<&str>, format: Format) -> Result<Made, String> {
    make_with(picture::browser(), course, media, parts, language, format)
}

/// [`make`] with the browser given, so a test can have none.
fn make_with(browser: Option<std::path::PathBuf>, course: &Course, media: &[(MediaSrc, Vec<u8>)], parts: &Parts, language: Option<&str>, format: Format) -> Result<Made, String> {
    let doc = review_document(course, parts, language, &Labels::default());
    let mut warnings = Vec::new();
    if format == Format::Pdf && browser.is_none() {
        return Err(format!("a PDF needs a browser to print it, and {NO_BROWSER}. A Word file can be made without one, but it will have no slide pictures."));
    }
    let mut pictures: HashMap<PictureKey, PictureData> = HashMap::new();
    let wanted = doc.pictures();
    if !wanted.is_empty() {
        match &browser {
            None => warnings.push(format!("The document has no slide pictures: {NO_BROWSER}.")),
            Some(browser) => {
                let keys: Vec<_> = wanted.iter().map(|k| (k.slide.clone(), k.layer.clone())).collect();
                match picture::slide_pictures(browser, course, media, &keys, PICTURE_WIDTH, picture::MAX_PICTURES) {
                    Ok(picture::Drawn { pictures: drawn, problems, left_out }) => {
                        for ((slide, layer), p) in drawn {
                            pictures.insert(PictureKey { slide, layer }, PictureData { mime: p.mime, bytes: p.bytes, width: p.width, height: p.height });
                        }
                        if !problems.is_empty() {
                            warnings.push(format!("{} slide picture{} could not be drawn and {} left out: {}.", problems.len(), plural(problems.len(), "", "s"), plural(problems.len(), "is", "are"), problems.iter().take(3).cloned().collect::<Vec<_>>().join("; ")));
                        }
                        if left_out > 0 {
                            warnings.push(format!("The last {left_out} slide picture{} {} left out: the ones before come to {} MB, the most one document holds.", plural(left_out, "", "s"), plural(left_out, "is", "are"), picture::MAX_PICTURES / (1024 * 1024)));
                        }
                    }
                    Err(e) if format == Format::Pdf => return Err(e),
                    Err(e) => warnings.push(format!("The document has no slide pictures: {e}.")),
                }
            }
        }
    }
    let bytes = match format {
        Format::Docx => scormcraft_docx::write(&doc, &pictures).map_err(|e| e.to_string())?,
        Format::Pdf => {
            let html = review_document_html(&doc, &pictures);
            let browser = browser.ok_or(NO_BROWSER)?;
            let pdf = picture::print_pdf(&browser, &html)?;
            if !pdf.starts_with(b"%PDF") {
                return Err("the browser did not make a PDF".into());
            }
            pdf
        }
    };
    Ok(Made { bytes, warnings })
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 { one } else { many }
}

/// The document as the words a person asked for, from a course in a folder,
/// a file, or the app: `scormcraft review`.
pub fn run(path: &str, out: &str, parts: &Parts, language: Option<&str>) -> Result<String, String> {
    let format = out.rsplit_once('.').and_then(|(_, ext)| Format::parse(ext)).ok_or("name the file with .pdf or .docx")?;
    let target = Target::at(path)?;
    let course = target.load()?;
    let media = if parts.pictures { target.media(&course, picture::drawn_media)? } else { Vec::new() };
    let made = make(&course, &media, parts, language, format)?;
    std::fs::write(out, &made.bytes).map_err(|e| format!("{out}: {e}"))?;
    let mut said = format!("wrote {out} ({} KB)", made.bytes.len().div_ceil(1024));
    for w in &made.warnings {
        said.push_str(&format!("\nnote: {w}"));
    }
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn sample() -> Course {
        let path = format!("{}/../../examples/courses/phishing-awareness.json", env!("CARGO_MANIFEST_DIR"));
        Course::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn entry(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn formats_are_named_by_their_extension() {
        assert_eq!(Format::parse("PDF"), Some(Format::Pdf));
        assert_eq!(Format::parse(".docx"), Some(Format::Docx));
        assert_eq!(Format::parse("word"), Some(Format::Docx));
        assert_eq!(Format::parse("odt"), None);
    }

    #[test]
    fn without_a_browser_word_is_made_without_pictures_and_says_so() {
        let made = make_with(None, &sample(), &[], &Parts::default(), None, Format::Docx).unwrap();
        assert!(made.bytes.starts_with(b"PK"));
        assert_eq!(made.warnings.len(), 1);
        assert!(made.warnings[0].contains("no slide pictures") && made.warnings[0].contains("Chrome"), "{:?}", made.warnings);
        let xml = entry(&made.bytes, "word/document.xml");
        assert!(xml.contains("Spotting Phishing Emails") && !xml.contains("<w:drawing>"));
    }

    #[test]
    fn without_a_browser_a_pdf_is_refused_with_what_to_install() {
        let e = make_with(None, &sample(), &[], &Parts::default(), None, Format::Pdf).unwrap_err();
        assert!(e.contains("Chrome") && e.contains("Word file"), "{e}");
    }

    #[test]
    fn a_document_with_no_pictures_asked_for_needs_no_browser_and_no_warning() {
        let parts = Parts::parse("text,questions").unwrap();
        let made = make_with(None, &sample(), &[], &parts, None, Format::Docx).unwrap();
        assert!(made.warnings.is_empty());
    }

    /// With a browser on this computer: the real thing, both formats.
    #[test]
    fn a_browser_draws_the_slides_and_prints_the_pdf() {
        if picture::browser().is_none() {
            eprintln!("skipping: no Chromium browser here");
            return;
        }
        // Two slides, so the browser has little to draw.
        let mut course = sample();
        course.scenes.truncate(1);
        course.scenes[0].slides.truncate(2);
        let parts = Parts::parse("pictures,text,questions").unwrap();
        let docx = make(&course, &[], &parts, None, Format::Docx).unwrap();
        assert!(docx.warnings.is_empty(), "{:?}", docx.warnings);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&docx.bytes[..])).unwrap();
        let pictures = (0..zip.len()).filter(|i| zip.by_index(*i).unwrap().name().unwrap().starts_with("word/media/")).count();
        assert_eq!(pictures, course.slides().count());
        let pdf = make(&course, &[], &parts, None, Format::Pdf).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF") && pdf.bytes.len() > 20_000);
    }
}
