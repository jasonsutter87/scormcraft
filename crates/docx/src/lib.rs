//! A Word file (.docx) of a review document.
//!
//! The file is written by hand, as a zip of a few XML parts: no template and
//! no Word library. It draws the same [`ReviewDocument`] the PDF page does,
//! with real styles (Title, Heading 1 to 3, Caption) and real lists, and it
//! opens with Track Changes on, so a reviewer's edits show as suggestions.
//!
//! Everything from the course is escaped, and characters XML 1.0 can't hold
//! are left out, so a course can't make a file Word refuses to open.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write};

use scormcraft_export::{xml_safe_text, DocBlock, PictureData, PictureKey, ReviewDocument, Run};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// Widest and tallest a picture is drawn, in English Metric Units (914,400
/// to the inch): 6.4 by 4.4 inches, which fits an A4 or Letter page with
/// 2 cm margins.
const MAX_W: u64 = 6 * 914_400 + 365_760;
const MAX_H: u64 = 4 * 914_400 + 365_760;

/// What can go wrong making the file.
#[derive(Debug, thiserror::Error)]
pub enum DocxError {
    #[error("the Word file couldn't be written: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the Word file couldn't be written: {0}")]
    Io(#[from] std::io::Error),
}

/// Write `doc` as a .docx. A picture with no entry in `pictures` is left out.
pub fn write(doc: &ReviewDocument, pictures: &HashMap<PictureKey, PictureData>) -> Result<Vec<u8>, DocxError> {
    let mut media: Vec<(String, &PictureData)> = Vec::new();
    let mut media_ids: HashMap<&PictureKey, usize> = HashMap::new();
    let mut body = String::new();
    let mut lists = 0usize;
    let mut drawing_id = 0u32;
    for block in &doc.blocks {
        match block {
            DocBlock::Title(t) => paragraph(&mut body, Some("Title"), "", &[Run::plain(t)]),
            DocBlock::Heading { level, text, new_page } => {
                let style = match level {
                    1 => "Heading1",
                    2 => "Heading2",
                    _ => "Heading3",
                };
                paragraph(&mut body, Some(style), if *new_page { "<w:pageBreakBefore/>" } else { "" }, &[Run::plain(text)]);
            }
            DocBlock::Picture { key, caption } => {
                let Some(pic) = pictures.get(key) else { continue };
                let index = *media_ids.entry(key).or_insert_with(|| {
                    media.push((format!("image{}.{}", media.len() + 1, if pic.mime == "image/jpeg" { "jpeg" } else { "png" }), pic));
                    media.len()
                });
                drawing_id += 1;
                let (w, h) = fit(pic.width, pic.height);
                let alt = attr(caption);
                let _ = write!(
                    body,
                    "<w:p><w:pPr><w:keepNext/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/>\
                     <wp:docPr id=\"{drawing_id}\" name=\"Picture {drawing_id}\" descr=\"{alt}\"/>\
                     <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
                     <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{drawing_id}\" name=\"Picture {drawing_id}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                     <pic:blipFill><a:blip r:embed=\"rIdImg{index}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                     <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
                     <a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"BBBBBB\"/></a:solidFill></a:ln></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
                );
                paragraph(&mut body, Some("Caption"), "", &[Run::plain(caption)]);
            }
            DocBlock::Label(t) => paragraph(&mut body, Some("PartLabel"), "", &[Run::plain(t)]),
            DocBlock::Paragraph(runs) => paragraph(&mut body, None, "", runs),
            DocBlock::List { ordered, items } => {
                // Each numbered list counts from 1 again, with a number of its own.
                let num = if *ordered {
                    lists += 1;
                    1 + lists
                } else {
                    1
                };
                let props = format!("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{num}\"/></w:numPr>");
                for item in items {
                    paragraph(&mut body, Some("ListParagraph"), &props, item);
                }
            }
        }
    }

    let document = format!(
        "{XML}<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\
         <w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    let mut rels = format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for (id, kind, target) in [
        ("rIdStyles", "styles", "styles.xml"),
        ("rIdNumbering", "numbering", "numbering.xml"),
        ("rIdSettings", "settings", "settings.xml"),
    ] {
        let _ = write!(rels, "<Relationship Id=\"{id}\" Type=\"{R}/{kind}\" Target=\"{target}\"/>");
    }
    for (i, (name, _)) in media.iter().enumerate() {
        let _ = write!(rels, "<Relationship Id=\"rIdImg{}\" Type=\"{R}/image\" Target=\"media/{name}\"/>", i + 1);
    }
    rels.push_str("</Relationships>");
    let content_types = format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
         <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
         <Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>\
         <Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>"
    );
    let root_rels = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"word/document.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>"
    );
    let core = format!(
        "{XML}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
         <dc:title>{}</dc:title><dc:language>{}</dc:language></cp:coreProperties>",
        text(&doc.title),
        text(&doc.language)
    );
    // Track Changes is on when the file opens, so edits are suggestions.
    let settings = format!("{XML}<w:settings xmlns:w=\"{W}\"><w:trackRevisions/><w:defaultTabStop w:val=\"720\"/></w:settings>");

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let part = |zip: &mut ZipWriter<Cursor<Vec<u8>>>, path: &str, bytes: &[u8], options| -> Result<(), DocxError> {
        zip.start_file(path, options)?;
        zip.write_all(bytes)?;
        Ok(())
    };
    part(&mut zip, "[Content_Types].xml", content_types.as_bytes(), deflated)?;
    part(&mut zip, "_rels/.rels", root_rels.as_bytes(), deflated)?;
    part(&mut zip, "docProps/core.xml", core.as_bytes(), deflated)?;
    part(&mut zip, "word/document.xml", document.as_bytes(), deflated)?;
    part(&mut zip, "word/_rels/document.xml.rels", rels.as_bytes(), deflated)?;
    part(&mut zip, "word/styles.xml", styles().as_bytes(), deflated)?;
    part(&mut zip, "word/numbering.xml", numbering(lists).as_bytes(), deflated)?;
    part(&mut zip, "word/settings.xml", settings.as_bytes(), deflated)?;
    for (name, pic) in &media {
        // Pictures are already compressed.
        part(&mut zip, &format!("word/media/{name}"), &pic.bytes, stored)?;
    }
    Ok(zip.finish()?.into_inner())
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Text for an XML element: cleaned of what XML 1.0 forbids, and escaped.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in xml_safe_text(s).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// Text for an attribute value, which also escapes quotes and keeps to one line.
fn attr(s: &str) -> String {
    text(s).replace('"', "&quot;").replace('\'', "&apos;").replace(['\n', '\t'], " ")
}

/// A picture's size on the page, in EMU: as big as fits, never enlarged past
/// 96 dots to the inch.
fn fit(width: u32, height: u32) -> (u64, u64) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (natural_w, natural_h) = (w * 9525, h * 9525);
    let scale = (MAX_W as f64 / natural_w as f64).min(MAX_H as f64 / natural_h as f64).min(1.0);
    (((natural_w as f64 * scale) as u64).max(1), ((natural_h as f64 * scale) as u64).max(1))
}

fn paragraph(out: &mut String, style: Option<&str>, props: &str, runs: &[Run]) {
    out.push_str("<w:p>");
    if style.is_some() || !props.is_empty() {
        out.push_str("<w:pPr>");
        if let Some(s) = style {
            let _ = write!(out, "<w:pStyle w:val=\"{s}\"/>");
        }
        out.push_str(props);
        out.push_str("</w:pPr>");
    }
    for run in runs {
        // Line breaks and tabs are elements; the rest is text.
        for (i, line) in xml_safe_text(&run.text).split('\n').enumerate() {
            for (j, piece) in line.split('\t').enumerate() {
                out.push_str("<w:r>");
                if run.bold || run.italic {
                    let _ = write!(out, "<w:rPr>{}{}</w:rPr>", if run.bold { "<w:b/>" } else { "" }, if run.italic { "<w:i/>" } else { "" });
                }
                if i > 0 && j == 0 {
                    out.push_str("<w:br/>");
                }
                if j > 0 {
                    out.push_str("<w:tab/>");
                }
                if !piece.is_empty() {
                    let _ = write!(out, "<w:t xml:space=\"preserve\">{}</w:t>", text(piece));
                }
                out.push_str("</w:r>");
            }
        }
    }
    out.push_str("</w:p>");
}

fn styles() -> String {
    let heading = |id: &str, name: &str, size: u32, before: u32| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
             <w:pPr><w:keepNext/><w:spacing w:before=\"{before}\" w:after=\"120\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/></w:rPr></w:style>",
            id.trim_start_matches(char::is_alphabetic).parse::<u32>().unwrap_or(1) - 1
        )
    };
    format!(
        "{XML}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"100\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"240\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"48\"/></w:rPr></w:style>\
         {}{}{}\
         <w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"160\"/></w:pPr><w:rPr><w:i/><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"PartLabel\"><w:name w:val=\"Part label\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"160\" w:after=\"40\"/></w:pPr><w:rPr><w:b/><w:caps/><w:color w:val=\"444444\"/><w:sz w:val=\"19\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"40\"/><w:ind w:left=\"720\"/></w:pPr></w:style></w:styles>",
        heading("Heading1", "heading 1", 32, 360),
        heading("Heading2", "heading 2", 28, 0),
        heading("Heading3", "heading 3", 24, 240),
    )
}

/// Bullets (list 1) and `lists` numbered lists (2 and up), each starting at 1.
fn numbering(lists: usize) -> String {
    let level = |fmt: &str, text: &str| {
        format!("<w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl>")
    };
    let mut out = format!("{XML}<w:numbering xmlns:w=\"{W}\">");
    let _ = write!(out, "<w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>", level("bullet", "•"));
    let _ = write!(out, "<w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>", level("decimal", "%1."));
    out.push_str("<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>");
    for i in 0..lists {
        let _ = write!(out, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride></w:num>", i + 2);
    }
    out.push_str("</w:numbering>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn read(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    fn sample() -> ReviewDocument {
        ReviewDocument {
            title: "Course <&> \u{0}\u{8}title".into(),
            language: "en".into(),
            blocks: vec![
                DocBlock::Title("Course <&> \u{0}\u{8}title".into()),
                DocBlock::Heading { level: 2, text: "Slide \"1\" \u{FFFE}".into(), new_page: true },
                DocBlock::Paragraph(vec![Run::bold("Bold "), Run::plain("a\nb\tc </w:t><x/> \u{1}")]),
                DocBlock::List { ordered: true, items: vec![vec![Run::plain("one")], vec![Run::plain("two")]] },
                DocBlock::List { ordered: true, items: vec![vec![Run::plain("again")]] },
                DocBlock::List { ordered: false, items: vec![vec![Run::plain("dot")]] },
            ],
        }
    }

    #[test]
    fn every_part_is_well_formed_xml_whatever_the_text_holds() {
        let bytes = write(&sample(), &HashMap::new()).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        assert_eq!(names[0], "[Content_Types].xml");
        for name in names.iter().filter(|n| n.ends_with(".xml") || n.ends_with(".rels")) {
            roxmltree::Document::parse(&read(&bytes, name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let doc = read(&bytes, "word/document.xml");
        assert!(!doc.contains('\u{0}') && !doc.contains('\u{8}') && !doc.contains('\u{FFFE}') && !doc.contains('\u{1}'));
        // The text is text: the pretend tag is escaped, not a tag.
        assert!(doc.contains("&lt;/w:t&gt;&lt;x/&gt;") && !doc.contains("<x/>"));
        assert!(doc.contains("<w:br/>") && doc.contains("<w:tab/>") && doc.contains("<w:pageBreakBefore/>"));
        assert!(read(&bytes, "word/settings.xml").contains("<w:trackRevisions/>"));
        let _ = zip.by_name("word/numbering.xml").unwrap();
    }

    #[test]
    fn each_numbered_list_counts_from_one_again() {
        let bytes = write(&sample(), &HashMap::new()).unwrap();
        let doc = read(&bytes, "word/document.xml");
        assert!(doc.contains("<w:numId w:val=\"2\"/>") && doc.contains("<w:numId w:val=\"3\"/>") && doc.contains("<w:numId w:val=\"1\"/>"));
        let numbering = read(&bytes, "word/numbering.xml");
        assert_eq!(numbering.matches("<w:startOverride").count(), 2);
    }

    #[test]
    fn a_picture_is_embedded_once_and_sized_to_the_page() {
        let key = PictureKey { slide: scormcraft_core::Id::new(), layer: None };
        let mut pictures = HashMap::new();
        pictures.insert(key.clone(), PictureData { mime: "image/png", bytes: vec![0x89, b'P', b'N', b'G'], width: 1280, height: 720 });
        let doc = ReviewDocument {
            title: "T".into(),
            language: "en".into(),
            blocks: vec![DocBlock::Picture { key: key.clone(), caption: "A \"quoted\" <slide>".into() }, DocBlock::Picture { key, caption: "Again".into() }],
        };
        let bytes = write(&doc, &pictures).unwrap();
        let names: Vec<String> = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap().file_names().map(|n| n.unwrap().into_owned()).collect();
        assert_eq!(names.iter().filter(|n| n.starts_with("word/media/")).count(), 1);
        let xml = read(&bytes, "word/document.xml");
        roxmltree::Document::parse(&xml).unwrap();
        assert!(xml.contains("descr=\"A &quot;quoted&quot; &lt;slide&gt;\""));
        let (w, h) = fit(1280, 720);
        assert!(w <= MAX_W && h <= MAX_H && (w as f64 / h as f64 - 16.0 / 9.0).abs() < 0.01);
    }
}
