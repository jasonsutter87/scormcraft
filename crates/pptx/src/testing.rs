//! Builds small synthetic decks for tests, the way `scormcraft-scorm` builds
//! test packages.

use crate::archive::testing::zip_of;

pub const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One slide of a synthetic deck.
#[derive(Default, Clone)]
pub struct SlideSpec {
    /// Children of `p:spTree`.
    pub shapes: String,
    /// Attributes on `p:sld` (`showMasterSp="0"`).
    pub attrs: String,
    /// `p:cSld` attributes and a `p:bg`, before the tree.
    pub cname: String,
    pub bg: String,
    /// Elements after `p:cSld` (`p:transition`, `p:timing`).
    pub after: String,
    /// Speaker notes text, one paragraph per line.
    pub notes: Option<String>,
    /// Extra relationships: (id, type suffix, target, external).
    pub rels: Vec<(String, String, String, bool)>,
    /// Use the title-and-body layout rather than the blank one.
    pub titled: bool,
}

impl SlideSpec {
    pub fn shapes(shapes: &str) -> SlideSpec {
        SlideSpec { shapes: shapes.to_owned(), ..Default::default() }
    }

    pub fn rel(mut self, id: &str, kind: &str, target: &str) -> SlideSpec {
        self.rels.push((id.into(), kind.into(), target.into(), false));
        self
    }

    pub fn external(mut self, id: &str, kind: &str, target: &str) -> SlideSpec {
        self.rels.push((id.into(), kind.into(), target.into(), true));
        self
    }
}

/// A whole synthetic deck.
pub struct DeckSpec {
    pub slides: Vec<SlideSpec>,
    pub size: (u32, u32),
    pub files: Vec<(String, Vec<u8>)>,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Extra markup in the layout's tree and its attributes.
    pub layout_shapes: String,
    pub layout_attrs: String,
    pub master_shapes: String,
    pub master_bg: String,
    pub clr_map: String,
}

impl DeckSpec {
    pub fn new(slides: Vec<SlideSpec>) -> DeckSpec {
        DeckSpec {
            slides,
            size: (12_192_000, 6_858_000),
            files: Vec::new(),
            title: None,
            author: None,
            layout_shapes: String::new(),
            layout_attrs: String::new(),
            master_shapes: String::new(),
            master_bg: "<p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>".into(),
            clr_map: "bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"".into(),
        }
    }

    pub fn file(mut self, path: &str, bytes: &[u8]) -> DeckSpec {
        self.files.push((path.into(), bytes.to_vec()));
        self
    }

    pub fn zip(&self) -> Vec<u8> {
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut add = |p: &str, s: String| files.push((p.to_owned(), s.into_bytes()));
        add("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>".into());
        add("_rels/.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"ppt/presentation.xml\"/></Relationships>"));
        let mut core = String::from("<cp:coreProperties xmlns:cp=\"c\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">");
        if let Some(t) = &self.title {
            core.push_str(&format!("<dc:title>{t}</dc:title>"));
        }
        if let Some(a) = &self.author {
            core.push_str(&format!("<dc:creator>{a}</dc:creator>"));
        }
        core.push_str("</cp:coreProperties>");
        add("docProps/core.xml", core);

        let ids: String = (0..self.slides.len()).map(|i| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + i, i + 2)).collect();
        add(
            "ppt/presentation.xml",
            format!(
                "<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/>\
                 <p:defaultTextStyle><a:lvl1pPr marL=\"0\"><a:defRPr sz=\"1800\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>",
                self.size.0, self.size.1
            ),
        );
        let mut pres_rels = format!("<Relationship Id=\"rId1\" Type=\"{REL}/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>");
        for i in 0..self.slides.len() {
            pres_rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"{REL}/slide\" Target=\"slides/slide{}.xml\"/>", i + 2, i + 1));
        }
        add("ppt/_rels/presentation.xml.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{pres_rels}</Relationships>"));
        add(
            "ppt/theme/theme1.xml",
            "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:themeElements><a:clrScheme name=\"T\"><a:dk1><a:srgbClr val=\"101010\"/></a:dk1><a:lt1><a:srgbClr val=\"FFFFFF\"/></a:lt1>\
             <a:dk2><a:srgbClr val=\"44546A\"/></a:dk2><a:lt2><a:srgbClr val=\"E7E6E6\"/></a:lt2><a:accent1><a:srgbClr val=\"4472C4\"/></a:accent1><a:accent2><a:srgbClr val=\"ED7D31\"/></a:accent2></a:clrScheme>\
             <a:fontScheme name=\"F\"><a:majorFont><a:latin typeface=\"Georgia\"/></a:majorFont><a:minorFont><a:latin typeface=\"Verdana\"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"
                .into(),
        );
        add(
            "ppt/slideMasters/slideMaster1.xml",
            format!(
                "<p:sldMaster {NS}><p:cSld>{}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>\
                 <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"609600\" y=\"274320\"/><a:ext cx=\"10972800\" cy=\"1143000\"/></a:xfrm></p:spPr>\
                 <p:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/></p:txBody></p:sp>\
                 <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Body\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"609600\" y=\"1600200\"/><a:ext cx=\"10972800\" cy=\"4525963\"/></a:xfrm></p:spPr>\
                 <p:txBody><a:bodyPr/><a:lstStyle/></p:txBody></p:sp>{}</p:spTree></p:cSld><p:clrMap {}/>\
                 <p:txStyles><p:titleStyle><a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"4400\"><a:solidFill><a:schemeClr val=\"tx2\"/></a:solidFill><a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle>\
                 <p:bodyStyle><a:lvl1pPr marL=\"342900\" indent=\"-342900\"><a:buChar char=\"&#8226;\"/><a:defRPr sz=\"3200\"/></a:lvl1pPr><a:lvl2pPr marL=\"742950\"><a:buChar char=\"-\"/><a:defRPr sz=\"2800\"/></a:lvl2pPr></p:bodyStyle>\
                 <p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\"/></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>",
                self.master_bg, self.master_shapes, self.clr_map
            ),
        );
        add("ppt/slideMasters/_rels/slideMaster1.xml.rels", format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/theme\" Target=\"../theme/theme1.xml\"/></Relationships>"));
        let layout = |name: &str, body: &str| {
            format!("<p:sldLayout {NS} {}><p:cSld name=\"{name}\"><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{body}{}</p:spTree></p:cSld></p:sldLayout>", self.layout_attrs, self.layout_shapes)
        };
        add("ppt/slideLayouts/slideLayout1.xml", layout("Blank", ""));
        add(
            "ppt/slideLayouts/slideLayout2.xml",
            layout(
                "Title and Content",
                "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/></p:txBody></p:sp>\
                 <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Content\"/><p:cNvSpPr/><p:nvPr><p:ph idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"914400\" y=\"1828800\"/><a:ext cx=\"5486400\" cy=\"3657600\"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz=\"2400\"/></a:lvl1pPr></a:lstStyle></p:txBody></p:sp>",
            ),
        );
        for n in [1, 2] {
            add(
                &format!("ppt/slideLayouts/_rels/slideLayout{n}.xml.rels"),
                format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/></Relationships>"),
            );
        }
        for (i, s) in self.slides.iter().enumerate() {
            let n = i + 1;
            add(
                &format!("ppt/slides/slide{n}.xml"),
                format!(
                    "<p:sld {NS} {}><p:cSld {}>{}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld>{}</p:sld>",
                    s.attrs, s.cname, s.bg, s.shapes, s.after
                ),
            );
            let mut rels = format!("<Relationship Id=\"rIdL\" Type=\"{REL}/slideLayout\" Target=\"../slideLayouts/slideLayout{}.xml\"/>", if s.titled { 2 } else { 1 });
            if s.notes.is_some() {
                rels.push_str(&format!("<Relationship Id=\"rIdN\" Type=\"{REL}/notesSlide\" Target=\"../notesSlides/notesSlide{n}.xml\"/>"));
            }
            for (id, kind, target, external) in &s.rels {
                let mode = if *external { " TargetMode=\"External\"" } else { "" };
                rels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"{mode}/>"));
            }
            add(&format!("ppt/slides/_rels/slide{n}.xml.rels"), format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>"));
            if let Some(text) = &s.notes {
                let paras: String = text.lines().map(|l| format!("<a:p><a:r><a:t>{}</a:t></a:r></a:p>", l.replace('&', "&amp;"))).collect();
                add(
                    &format!("ppt/notesSlides/notesSlide{n}.xml"),
                    format!(
                        "<p:notes {NS}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"img\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>\
                         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>\
                         <p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Num\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"sldNum\" idx=\"10\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld type=\"slidenum\"><a:t>{n}</a:t></a:fld></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"
                    ),
                );
            }
        }
        let mut all: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
        all.extend(self.files.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
        zip_of(&all)
    }
}

/// A text box shape.
pub fn text_box(id: u32, name: &str, x: i64, y: i64, cx: i64, cy: i64, body: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
         <p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:lstStyle/>{body}</p:txBody></p:sp>"
    )
}

/// One paragraph with one run.
pub fn para(rpr: &str, text: &str) -> String {
    format!("<a:p><a:r><a:rPr {rpr}/><a:t>{text}</a:t></a:r></a:p>")
}

/// A preset shape with a solid fill and no text.
#[allow(clippy::too_many_arguments)]
pub fn shape(id: u32, name: &str, prst: &str, x: i64, y: i64, cx: i64, cy: i64, fill: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"{prst}\"><a:avLst/></a:prstGeom>{fill}</p:spPr></p:sp>"
    )
}

pub fn solid(hex: &str) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{hex}\"/></a:solidFill>")
}

/// A picture shape embedding relationship `rid`.
#[allow(clippy::too_many_arguments)]
pub fn picture(id: u32, name: &str, rid: &str, x: i64, y: i64, cx: i64, cy: i64, extra_blip_fill: &str) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{name}\" descr=\"alt {name}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\"/>{extra_blip_fill}<a:stretch><a:fillRect/></a:stretch></p:blipFill>\
         <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
    )
}
