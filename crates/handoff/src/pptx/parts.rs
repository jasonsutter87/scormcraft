//! The parts around the slides.

use super::{Page, Project, FIRST_ID, HEAD, NS};
use crate::color::BLACK;
use crate::flat::Deck;
use crate::guid::Guids;
use crate::xml::esc;

const TREE: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";
const MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";
const WHEN: &str = "2026-01-01T00:00:00Z";

pub fn types(kinds: &[(&str, &str)], overrides: &[(String, &str)]) -> String {
    let mut s = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">");
    for (ext, mime) in kinds {
        s.push_str(&format!("<Default Extension=\"{ext}\" ContentType=\"{mime}\"/>"));
    }
    for (path, kind) in overrides {
        s.push_str(&format!("<Override PartName=\"/{path}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>"));
    }
    s + "<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         <Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/></Types>"
}

pub fn presentation(p: &Project, pages: &[Page], notes_master: Option<&str>, guids: &mut Guids) -> String {
    let mut s = format!("{HEAD}<p:presentation {NS} saveSubsetFonts=\"1\"{}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>", if p.deck.rtl { " rtl=\"1\"" } else { "" });
    if let Some(id) = notes_master {
        s.push_str(&format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"{id}\"/></p:notesMasterIdLst>"));
    }
    s.push_str("<p:sldIdLst>");
    for i in 0..pages.len() {
        s.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", FIRST_ID + i, i + 2));
    }
    s.push_str(&format!("</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/>", p.emu(p.deck.width), p.emu(p.deck.height)));
    // Scenes are sections.
    if p.deck.scenes.len() > 1 {
        s.push_str("<p:extLst><p:ext uri=\"{521415D9-36F7-43E2-AB2F-B90AF26B5E84}\"><p14:sectionLst xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\">");
        let mut i = FIRST_ID;
        for scene in &p.deck.scenes {
            s.push_str(&format!("<p14:section name=\"{}\" id=\"{{{}}}\"><p14:sldIdLst>", esc(&scene.name), guids.next().to_uppercase()));
            for _ in 0..scene.slides.iter().map(|s| 1 + s.layers.len()).sum() {
                s.push_str(&format!("<p14:sldId id=\"{i}\"/>"));
                i += 1;
            }
            s.push_str("</p14:sldIdLst></p14:section>");
        }
        s.push_str("</p14:sectionLst></p:ext></p:extLst>");
    }
    s + "</p:presentation>"
}

pub fn theme(deck: &Deck) -> String {
    let c = |name: &str| deck.colors.get(name).copied().unwrap_or(BLACK).hex();
    let mut colors = String::new();
    for (slot, name) in [
        ("dk1", "text"),
        ("lt1", "background"),
        ("dk2", "textLight"),
        ("lt2", "surface"),
        ("accent1", "primary"),
        ("accent2", "secondary"),
        ("accent3", "accent"),
        ("accent4", "success"),
        ("accent5", "warning"),
        ("accent6", "error"),
        ("hlink", "primary"),
        ("folHlink", "secondary"),
    ] {
        colors.push_str(&format!("<a:{slot}><a:srgbClr val=\"{}\"/></a:{slot}>", c(name)));
    }
    let font = |tag: &str, f: &str| format!("<a:{tag}><a:latin typeface=\"{}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{tag}>", esc(f));
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = |w: u32| format!("<a:ln w=\"{w}\">{fill}</a:ln>");
    let plain = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "{HEAD}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"SCORMCraft\"><a:themeElements><a:clrScheme name=\"SCORMCraft\">{colors}</a:clrScheme>\
         <a:fontScheme name=\"SCORMCraft\">{}{}</a:fontScheme><a:fmtScheme name=\"SCORMCraft\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst>\
         <a:effectStyleLst>{plain}{plain}{plain}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        font("majorFont", &deck.heading),
        font("minorFont", &deck.body),
        line(6350),
        line(12700),
        line(19050),
    )
}

pub fn master() -> String {
    format!(
        "{HEAD}<p:sldMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}</p:spTree></p:cSld>{MAP}\
         <p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles></p:sldMaster>"
    )
}

pub fn layout() -> String {
    format!("{HEAD}<p:sldLayout {NS} type=\"blank\" preserve=\"1\"><p:cSld name=\"Blank\"><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>")
}

/// The slide's picture and the words under it, on a page of notes.
fn notes_shapes(words: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr>\
         <p:spPr><a:xfrm><a:off x=\"685800\" y=\"1143000\"/><a:ext cx=\"5486400\" cy=\"3086100\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr>\
         <p:spPr><a:xfrm><a:off x=\"685800\" y=\"4400550\"/><a:ext cx=\"5486400\" cy=\"3600450\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>\
         <p:txBody><a:bodyPr/><a:lstStyle/>{words}</p:txBody></p:sp>"
    )
}

pub fn notes_master() -> String {
    format!("{HEAD}<p:notesMaster {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}{}</p:spTree></p:cSld>{MAP}</p:notesMaster>", notes_shapes("<a:p><a:endParaRPr sz=\"1200\"/></a:p>"))
}

pub fn notes_page(text: &str) -> String {
    let words: String = text.lines().map(|l| if l.is_empty() { "<a:p/>".to_owned() } else { format!("<a:p><a:r><a:rPr/><a:t>{}</a:t></a:r></a:p>", esc(l)) }).collect();
    format!("{HEAD}<p:notes {NS}><p:cSld><p:spTree>{TREE}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>", notes_shapes(&words))
}

pub fn tree(inner: &str) -> String {
    format!("<p:spTree>{TREE}{inner}</p:spTree>")
}

pub fn core(deck: &Deck) -> String {
    format!(
        "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dcterms:created xsi:type=\"dcterms:W3CDTF\">{WHEN}</dcterms:created>\
         <dcterms:modified xsi:type=\"dcterms:W3CDTF\">{WHEN}</dcterms:modified></cp:coreProperties>",
        esc(&deck.title),
        esc(&deck.author)
    )
}

pub fn app(pages: &[Page]) -> String {
    format!(
        "{HEAD}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>SCORMCraft</Application><Slides>{}</Slides><HiddenSlides>{}</HiddenSlides></Properties>",
        pages.len(),
        pages.iter().filter(|p| p.layer.is_some()).count()
    )
}
