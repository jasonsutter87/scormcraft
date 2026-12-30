//! Text as Storyline keeps it: a document of blocks and spans, itself
//! escaped inside the object it belongs to.

use scormcraft_core::schema::TextAlign;

use crate::color::Rgba;
use crate::text::{List, Para, Run};
use crate::xml::{esc, n};

const OPEN: &str = "<Document xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\"><Content>";
const CLOSE: &str = "</Content></Document>";

const PT: f64 = 0.75;

fn look(tag: &str, r: &Run, under: Rgba) -> String {
    let flag = |b: bool| if b { "True" } else { "False" };
    format!(
        "<{tag} FontFamily=\"{}\" FontSize=\"{}\" FontIsBold=\"{}\" FontIsItalic=\"{}\" FontIsUnderline=\"{}\" FontIsStrikeout=\"{}\" UnderlineStyle=\"Normal\" ForegroundColor=\"#{}\" \
         BackgroundColor=\"#000000,00\" UnderlineColor=\"#000000,00\" Elevation=\"{}\" Spacing=\"{}\" IgnoreKerningTable=\"False\" DisplayCase=\"AsIs\" LanguageId=\"0\" LinkColor=\"#0000FF\">\
         <Shadow Offset=\"0x0\" Color=\"#FFFFFF,00\" /></{tag}>",
        esc(&r.font),
        n(r.size * PT),
        flag(r.bold),
        flag(r.italic),
        flag(r.underline),
        flag(r.strike),
        // Text colours are solid in every file seen, so clear ones are mixed with what is behind.
        crate::color::over(r.color, under).hex(),
        match r.shift {
            1 => "Superscript",
            -1 => "Subscript",
            _ => "Normal",
        },
        n(r.spacing * PT),
    )
}

/// The document, not yet escaped. `under` is the colour behind the text.
pub fn document(paras: &[Para], rtl: bool, under: Rgba) -> String {
    let mut s = String::from(OPEN);
    for (i, p) in paras.iter().enumerate() {
        let Some(first) = p.runs.first() else { continue };
        let align = match p.align {
            TextAlign::Left => "Left",
            TextAlign::Center => "Center",
            TextAlign::Right => "Right",
            TextAlign::Justify => "Justify",
        };
        // "Multiple" counts in twentieths of the font's own line, which is
        // about 1.2 of its size.
        let (rule, line) = if (p.line - 1.2).abs() < 0.02 { ("Multiple", 20.0) } else { ("Exactly", p.line * p.size() * PT) };
        let indent = if p.list.is_some() { crate::text::INDENT * p.size() * f64::from(p.level + 1) } else { 0.0 };
        let hang = if p.list.is_some() { -crate::text::INDENT * p.size() } else { 0.0 };
        s.push_str(&format!(
            "<Block><Style FlowDirection=\"{}\" LeadingMargin=\"{}\" TrailingMargin=\"0\" FirstLineMargin=\"{}\" Justification=\"{align}\" DefaultTabStop=\"48\" CustomTabStops=\"\" ListLevel=\"{}\" \
             LineSpacingRule=\"{rule}\" LineSpacing=\"{}\" SpacingBefore=\"{}\" SpacingAfter=\"0\">",
            if rtl { "RightToLeft" } else { "LeftToRight" },
            n(indent),
            n(hang),
            p.level,
            n(line),
            n(p.before * PT),
        ));
        s.push_str(&look("BaseSpanStyle", first, under));
        s.push_str(match p.list {
            None => "<ListStyle ListType=\"None\" ListTypeFormat=\"Plain\" Start=\"0\" Color=\"#000000,00\" Size=\"100\" />",
            Some(List::Bullet) => "<ListStyle ListType=\"Bullet\" ListTypeFormat=\"Plain\" Start=\"0\" Size=\"100\" BulletChar=\"\u{2022}\" BulletFont=\"Arial\" />",
            Some(List::Number) => "<ListStyle ListType=\"ListNumberedAsArabic\" ListTypeFormat=\"Period\" Start=\"1\" Size=\"100\" BulletFont=\"Arial\" />",
        });
        s.push_str("</Style>");
        for (j, r) in p.runs.iter().enumerate() {
            // The line a block ends with is in its last span, but for the last block.
            let end = if j + 1 == p.runs.len() && i + 1 < paras.len() { "\n" } else { "" };
            s.push_str(&format!("<Span Text=\"{}\">{}</Span>", esc(&format!("{}{end}", r.text)), look("Style", r, under)));
        }
        s.push_str("</Block>");
    }
    s.push_str(CLOSE);
    s
}

/// Words with no look of their own, for notes.
pub fn plain(text: &str) -> String {
    let mut s = String::from(OPEN);
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let end = if i + 1 < lines.len() { "\n" } else { "" };
        s.push_str(&format!("<Block><Span Text=\"{}\"><Style FontFamily=\"Arial\" FontSize=\"12\" /></Span></Block>", esc(&format!("{l}{end}"))));
    }
    if lines.is_empty() {
        s.push_str("<Block />");
    }
    s.push_str(CLOSE);
    s
}
