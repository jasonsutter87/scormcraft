//! A slide's timeline as PowerPoint animations: one run that starts with the
//! slide, each effect with its own delay.

use scormcraft_core::schema::AnimationType;

use super::Project;
use crate::flat::{Effect, Kind, Object};

/// A shape of the slide with the object it was made from.
pub struct Moved<'a> {
    pub id: usize,
    pub object: &'a Object,
}

/// A sound or a video, and when it starts by itself.
pub struct Playing {
    pub id: usize,
    pub video: bool,
    pub starts: Option<f64>,
}

struct Clock(usize);

impl Clock {
    fn id(&mut self) -> usize {
        self.0 += 1;
        self.0
    }
}

pub fn write(p: &mut Project, moved: &[Moved], playing: &[Playing]) -> String {
    let mut c = Clock(4);
    let mut run = String::new();
    let mut built = String::new();
    // In the order they start.
    let mut steps: Vec<(f64, usize, &Object, Option<Effect>, bool)> = Vec::new();
    for m in moved {
        let o = m.object;
        if matches!(o.kind, Kind::Sound { .. }) {
            continue;
        }
        if o.enter.is_some() || o.start > 0.0 {
            steps.push((o.start, m.id, o, o.enter, false));
        }
        if let Some(end) = o.end {
            let ms = o.exit.map_or(0.0, |e| e.ms);
            steps.push(((end - ms).max(0.0), m.id, o, o.exit, true));
        }
    }
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (at, id, o, effect, exit) in steps {
        let shape = matches!(o.kind, Kind::Shape(_) | Kind::Hotspot { .. } | Kind::WebVideo(_));
        // An object's way in and way out are two builds of it.
        let group = shape.then(|| usize::from(exit && (o.enter.is_some() || o.start > 0.0)));
        run.push_str(&step(p, &mut c, at, id, effect, exit, group));
        if let Some(g) = group {
            let filled = !matches!(&o.kind, Kind::Shape(s) if s.paint.is_none() && s.line.is_none());
            built.push_str(&format!("<p:bldP spid=\"{id}\" grpId=\"{g}\"{}/>", if filled { " animBg=\"1\"" } else { "" }));
        }
    }
    for x in playing {
        if let Some(at) = x.starts {
            run.push_str(&format!(
                "<p:par><p:cTn id=\"{}\" presetID=\"1\" presetClass=\"mediacall\" presetSubtype=\"0\" fill=\"hold\" nodeType=\"withEffect\"><p:stCondLst><p:cond delay=\"{}\"/></p:stCondLst><p:childTnLst>\
                 <p:cmd type=\"call\" cmd=\"playFrom(0.0)\"><p:cBhvr><p:cTn id=\"{}\" dur=\"1\" fill=\"hold\"/>{}</p:cBhvr></p:cmd></p:childTnLst></p:cTn></p:par>",
                c.id(),
                at.round(),
                c.id(),
                target(x.id)
            ));
        }
    }
    if run.is_empty() && playing.is_empty() {
        return String::new();
    }
    let mut s = String::from("<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst>");
    if !run.is_empty() {
        s.push_str(&format!(
            "<p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst><p:par><p:cTn id=\"3\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/>\
             <p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond></p:stCondLst><p:childTnLst><p:par><p:cTn id=\"4\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{run}</p:childTnLst></p:cTn></p:par>\
             </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst>\
             <p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq>"
        ));
    }
    for x in playing {
        let tag = if x.video { "video" } else { "audio" };
        s.push_str(&format!(
            "<p:{tag}><p:cMediaNode vol=\"80000\"><p:cTn id=\"{}\" fill=\"hold\" display=\"0\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst></p:cTn>{}</p:cMediaNode></p:{tag}>",
            c.id(),
            target(x.id)
        ));
    }
    s.push_str("</p:childTnLst></p:cTn></p:par></p:tnLst>");
    if !built.is_empty() {
        s.push_str(&format!("<p:bldLst>{built}</p:bldLst>"));
    }
    s + "</p:timing>"
}

fn target(id: usize) -> String {
    format!("<p:tgtEl><p:spTgt spid=\"{id}\"/></p:tgtEl>")
}

enum Look {
    /// There at once.
    Cut,
    Filter(&'static str),
    /// From, or to, a place off the slide.
    Fly(&'static str, &'static str),
    Zoom,
}

fn step(p: &mut Project, c: &mut Clock, at: f64, id: usize, effect: Option<Effect>, exit: bool, group: Option<usize>) -> String {
    use AnimationType as A;
    const HERE: (&str, &str) = ("#ppt_x", "#ppt_y");
    const LEFT: &str = "0-#ppt_w/2";
    const RIGHT: &str = "1+#ppt_w/2";
    const TOP: &str = "0-#ppt_h/2";
    const BOTTOM: &str = "1+#ppt_h/2";
    let ms = effect.map_or(0.0, |e| e.ms.round());
    let (preset, sub, look) = match effect.filter(|_| ms > 1.0).map(|e| e.kind) {
        None => (1, 0, Look::Cut),
        Some(A::FadeIn | A::FadeOut) => (10, 0, Look::Filter("fade")),
        Some(A::SlideUp | A::SlideOutDown) => (2, 4, Look::Fly(HERE.0, BOTTOM)),
        Some(A::SlideDown | A::SlideOutUp) => (2, 1, Look::Fly(HERE.0, TOP)),
        Some(A::SlideRight | A::SlideOutLeft) => (2, 8, Look::Fly(LEFT, HERE.1)),
        Some(A::SlideLeft | A::SlideOutRight) => (2, 2, Look::Fly(RIGHT, HERE.1)),
        Some(A::ZoomIn | A::ZoomOut | A::Grow | A::Shrink) => (23, if exit { 32 } else { 16 }, Look::Zoom),
        Some(A::Wipe | A::Typewriter) => (22, 8, Look::Filter("wipe(left)")),
        Some(_) => {
            p.notes.add("Animations PowerPoint has no match for became a fade");
            (10, 0, Look::Filter("fade"))
        }
    };
    let to = target(id);
    let mut inner = String::new();
    let shown = |c: &mut Clock| {
        let (value, late) = if exit { ("hidden", (ms - 1.0).max(0.0)) } else { ("visible", 0.0) };
        format!(
            "<p:set><p:cBhvr><p:cTn id=\"{}\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{late}\"/></p:stCondLst></p:cTn>{to}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr>\
             <p:to><p:strVal val=\"{value}\"/></p:to></p:set>",
            c.id()
        )
    };
    let own = c.id();
    if !exit {
        inner.push_str(&shown(c));
    }
    let slide = |c: &mut Clock, name: &str, away: &str, here: &str| {
        // On the way out the names stand for where it is, without the hash.
        let (from, until) = if exit { (here.replace('#', ""), away.replace('#', "")) } else { (away.to_owned(), here.to_owned()) };
        let value = |v: &str| if v == "0" { "<p:fltVal val=\"0\"/>".to_owned() } else { format!("<p:strVal val=\"{v}\"/>") };
        let additive = if here.ends_with(['x', 'y']) { " additive=\"base\"" } else { "" };
        format!(
            "<p:anim calcmode=\"lin\" valueType=\"num\"><p:cBhvr{additive}><p:cTn id=\"{}\" dur=\"{ms}\" fill=\"hold\"/>{to}<p:attrNameLst><p:attrName>{name}</p:attrName></p:attrNameLst></p:cBhvr>\
             <p:tavLst><p:tav tm=\"0\"><p:val>{}</p:val></p:tav><p:tav tm=\"100000\"><p:val>{}</p:val></p:tav></p:tavLst></p:anim>",
            c.id(),
            value(&from),
            value(&until)
        )
    };
    match look {
        Look::Cut => {}
        Look::Filter(f) => inner.push_str(&format!(
            "<p:animEffect transition=\"{}\" filter=\"{f}\"><p:cBhvr><p:cTn id=\"{}\" dur=\"{ms}\"/>{to}</p:cBhvr></p:animEffect>",
            if exit { "out" } else { "in" },
            c.id()
        )),
        Look::Fly(x, y) => {
            inner.push_str(&slide(c, "ppt_x", x, HERE.0));
            inner.push_str(&slide(c, "ppt_y", y, HERE.1));
        }
        Look::Zoom => {
            inner.push_str(&slide(c, "ppt_w", "0", "#ppt_w"));
            inner.push_str(&slide(c, "ppt_h", "0", "#ppt_h"));
        }
    }
    if exit {
        inner.push_str(&shown(c));
    }
    format!(
        "<p:par><p:cTn id=\"{own}\" presetID=\"{preset}\" presetClass=\"{}\" presetSubtype=\"{sub}\" fill=\"hold\"{} nodeType=\"withEffect\"><p:stCondLst><p:cond delay=\"{}\"/></p:stCondLst><p:childTnLst>{inner}</p:childTnLst></p:cTn></p:par>",
        if exit { "exit" } else { "entr" },
        group.map(|g| format!(" grpId=\"{g}\"")).unwrap_or_default(),
        at.round()
    )
}
