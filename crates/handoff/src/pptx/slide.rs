//! A slide and the shapes on it.

use std::rc::Rc;

use scormcraft_core::schema::{BorderStyle, ScalarValue, TextAlign, TextStyle, TransitionType, Trigger, TriggerAction, TriggerEvent, VerticalAlign};

use super::timing::{self, Moved, Playing};
use super::{parts, Page, Project, Rels, HEAD, NS};
use crate::color::{self, Rgba};
use crate::flat::{Kind, Line, Object, Outline, Paint, Shape};
use crate::picture::{self, File};
use crate::text::{List, Para, Run, INDENT};
use crate::xml::esc;

type Result<T> = std::result::Result<T, crate::HandoffError>;

/// The picture a sound or a video shows until it plays.
const POSTER: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 320 180\"><rect width=\"320\" height=\"180\" fill=\"#1f2937\"/><circle cx=\"160\" cy=\"90\" r=\"40\" fill=\"#ffffff\" fill-opacity=\"0.9\"/><path d=\"M148 68L184 90L148 112Z\" fill=\"#1f2937\"/></svg>";

pub fn write(p: &mut Project, page: &Page, rels: &mut Rels, poster: &mut Option<Rc<File>>) -> Result<String> {
    let s = page.slide;
    let mut shapes = String::new();
    let mut moves = Vec::new();
    let mut sounds = Vec::new();
    // A layer lies over the slide as it is at rest: only its own objects move.
    let base = s.objects.iter().map(|o| (o, page.layer.is_none(), page.layer.is_some_and(|l| l.modal)));
    let over = page.layer.iter().flat_map(|l| &l.objects).map(|o| (o, true, false));
    for (i, (o, live, blocked)) in base.chain(over).enumerate() {
        let id = i + 2;
        // What has left by the end isn't there when a layer opens.
        if !live && (o.end.is_some() || matches!(o.kind, Kind::Sound { .. } | Kind::Video(_))) {
            continue;
        }
        let click = if blocked { None } else { click(p, page, o, rels) };
        shapes.push_str(&object(p, o, id, click.as_deref(), rels, poster)?);
        if shapes.len() > crate::MAX_SLIDE_XML {
            return Err(crate::HandoffError::TooMuch);
        }
        if !live {
            continue;
        }
        moves.push(Moved { id, object: o });
        match o.kind {
            Kind::Sound { plays, .. } => sounds.push(Playing { id, video: false, starts: plays.then_some(o.start) }),
            Kind::Video(ref f) if f.ext != "webm" => sounds.push(Playing { id, video: true, starts: None }),
            _ => {}
        }
    }
    if s.triggers.iter().any(|t| t.enabled && !matches!(t.event, TriggerEvent::Click { .. } | TriggerEvent::NextButton | TriggerEvent::PrevButton)) {
        p.notes.add("Triggers on anything but a click (the timeline, states, variables, keys) were left out");
    }
    let name = match page.layer {
        Some(l) => format!("{}: {}", s.name, l.name),
        None => s.name.clone(),
    };
    let hidden = if page.layer.is_some() { " show=\"0\"" } else { "" };
    let (change, time) = (transition(p, page), timing::write(p, &moves, &sounds));
    Ok(format!(
        "{HEAD}<p:sld {NS}{hidden}><p:cSld name=\"{}\"><p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{change}{time}</p:sld>",
        esc(&name),
        solid(s.background),
        parts::tree(&shapes),
    ))
}

fn transition(p: &mut Project, page: &Page) -> String {
    use TransitionType as T;
    let after = if page.slide.auto_advance && page.layer.is_none() { format!(" advTm=\"{}\"", page.slide.length.round()) } else { String::new() };
    let kind = page.slide.transition.filter(|_| page.layer.is_none());
    let inner = kind.map(|(kind, _)| match kind {
        T::Fade => "<p:fade/>",
        T::SlideLeft | T::Push => "<p:push dir=\"l\"/>",
        T::SlideRight => "<p:push dir=\"r\"/>",
        T::SlideUp => "<p:push dir=\"u\"/>",
        T::SlideDown => "<p:push dir=\"d\"/>",
        T::Cover => "<p:cover dir=\"l\"/>",
        T::Uncover => "<p:pull dir=\"l\"/>",
        T::Zoom => "<p:zoom dir=\"in\"/>",
        T::ZoomOut => "<p:zoom dir=\"out\"/>",
        T::Dissolve => "<p:dissolve/>",
        _ => {
            p.notes.add("Slide transitions PowerPoint has no match for became a fade");
            "<p:fade/>"
        }
    });
    let Some((inner, ms)) = inner.zip(kind.map(|k| k.1)) else {
        return if after.is_empty() { String::new() } else { format!("<p:transition{after}/>") };
    };
    let speed = if ms < 600.0 { "fast" } else if ms < 900.0 { "med" } else { "slow" };
    // The time to the millisecond is newer than the rest.
    format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" Requires=\"p14\">\
         <p:transition spd=\"{speed}\" p14:dur=\"{}\"{after}>{inner}</p:transition></mc:Choice><mc:Fallback><p:transition spd=\"{speed}\"{after}>{inner}</p:transition></mc:Fallback></mc:AlternateContent>",
        ms.round()
    )
}

/// What a click on `o` does, as an `a:hlinkClick`: the first thing that can be done.
fn click(p: &mut Project, page: &Page, o: &Object, rels: &mut Rels) -> Option<String> {
    let triggers: Vec<&Trigger> = page.slide.triggers.iter().filter(|t| t.enabled && matches!(&t.event, TriggerEvent::Click { target_id } if o.is(target_id))).collect();
    let mut found = None;
    for t in triggers {
        if !(t.conditions.is_empty() && t.state_conditions.is_empty()) {
            p.notes.add("Clicks that depend on a condition were left out");
            continue;
        }
        for a in &t.actions {
            let made = link(p, page, a, rels);
            if made.is_none() || found.is_some() {
                p.notes.add("Clicks do one thing in PowerPoint: go to a slide, or open a page. The rest of what they did was left out");
            }
            found = found.or(made);
        }
    }
    found
}

fn link(p: &Project, page: &Page, a: &TriggerAction, rels: &mut Rels) -> Option<String> {
    let mut to = |n: usize| {
        let id = rels.add("slide", format!("slide{}.xml", n + 1), false);
        format!("<a:hlinkClick r:id=\"{id}\" action=\"ppaction://hlinksldjump\"/>")
    };
    let show = |what: &str| format!("<a:hlinkClick r:id=\"\" action=\"ppaction://hlinkshowjump?jump={what}\"/>");
    match a {
        TriggerAction::GoToSlide { slide_id } | TriggerAction::OpenLightbox { slide_id } => p.slides.get(slide_id).map(|n| to(*n)),
        TriggerAction::GoToScene { scene_id } => p.scenes.get(scene_id).map(|n| to(*n)),
        TriggerAction::ShowLayer { layer_id } | TriggerAction::ToggleLayer { layer_id } => p.layers.get(layer_id).map(|n| to(*n)),
        TriggerAction::HideLayer { layer_id } if page.layer.is_some_and(|l| &l.id == layer_id) => p.slides.get(&page.slide.id).map(|n| to(*n)),
        TriggerAction::NextSlide if page.layer.is_some() => p.deck.slides().skip_while(|s| s.id != page.slide.id).nth(1).and_then(|s| p.slides.get(&s.id)).map(|n| to(*n)),
        TriggerAction::NextSlide => Some(show("nextslide")),
        TriggerAction::PrevSlide => Some(show("previousslide")),
        TriggerAction::RestartCourse => Some(show("firstslide")),
        TriggerAction::ExitCourse => Some(show("endshow")),
        TriggerAction::OpenUrl { url, .. } if url.starts_with("https://") => {
            let id = rels.add("hyperlink", url.clone(), true);
            Some(format!("<a:hlinkClick r:id=\"{id}\"/>"))
        }
        _ => None,
    }
}

fn paint(c: Rgba) -> String {
    if c.a < 0.996 {
        format!("<a:srgbClr val=\"{}\"><a:alpha val=\"{}\"/></a:srgbClr>", c.hex(), (c.a * 100_000.0).round())
    } else {
        format!("<a:srgbClr val=\"{}\"/>", c.hex())
    }
}

fn solid(c: Rgba) -> String {
    format!("<a:solidFill>{}</a:solidFill>", paint(c))
}

/// Degrees as the file counts them, a full turn being none.
fn angle(degrees: f64) -> i64 {
    (degrees.rem_euclid(360.0) * 60_000.0).round() as i64 % 21_600_000
}

fn frame(p: &Project, o: &Object) -> String {
    let turn = if angle(o.rotation) == 0 { String::new() } else { format!(" rot=\"{}\"", angle(o.rotation)) };
    let flip = if o.flip { " flipH=\"1\"" } else { "" };
    format!("<a:xfrm{turn}{flip}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>", p.emu(o.x), p.emu(o.y), p.emu(o.w).max(0), p.emu(o.h).max(0))
}

fn object(p: &mut Project, o: &Object, id: usize, click: Option<&str>, rels: &mut Rels, poster: &mut Option<Rc<File>>) -> Result<String> {
    if o.states.iter().any(|(n, _)| n != "normal") {
        p.notes.add("Objects have their normal look only: PowerPoint has no states");
    }
    let hidden = if o.initial.as_deref() == Some("hidden") {
        p.notes.add("Objects that start hidden are hidden on the slide: the Selection Pane shows them");
        " hidden=\"1\""
    } else {
        ""
    };
    let named = |click: &str| format!("<p:cNvPr id=\"{id}\" name=\"{}\" descr=\"{}\"{hidden}>{click}</p:cNvPr>", esc(&o.name), esc(&o.alt));
    let at = frame(p, o);
    Ok(match &o.kind {
        Kind::Shape(s) => shape(p, o, s, &named(click.unwrap_or_default()), rels),
        Kind::Hotspot { round } => {
            let s = Shape { paint: Some(Paint::Solid(Rgba { a: 0.0, ..color::WHITE })), ..Shape::plain(if *round { Outline::Oval } else { Outline::Rect }) };
            shape(p, o, &s, &named(click.unwrap_or_default()), rels)
        }
        Kind::Picture(f) => {
            let file = rels.add("image", p.file(f)?, false);
            picture(&named(click.unwrap_or_default()), "", &file, &at)
        }
        Kind::Sound { file, .. } => media(p, "audio", file, &named("<a:hlinkClick r:id=\"\" action=\"ppaction://media\"/>"), &at, rels, poster)?,
        Kind::Video(f) if f.ext != "webm" => media(p, "video", f, &named("<a:hlinkClick r:id=\"\" action=\"ppaction://media\"/>"), &at, rels, poster)?,
        Kind::Video(_) | Kind::WebVideo(_) => {
            let said = match &o.kind {
                Kind::WebVideo(u) => {
                    p.notes.add("Videos on the web became a box that opens them");
                    u.clone()
                }
                _ => {
                    p.notes.add("WebM videos became a box: PowerPoint can't play them");
                    "Video".into()
                }
            };
            let open = match (&o.kind, click) {
                (_, Some(c)) => c.to_owned(),
                (Kind::WebVideo(u), None) if u.starts_with("https://") => format!("<a:hlinkClick r:id=\"{}\"/>", rels.add("hyperlink", u.clone(), true)),
                _ => String::new(),
            };
            let style = TextStyle { font_size: 16.0, color: scormcraft_core::Color::hex("#ffffff"), text_align: TextAlign::Center, ..TextStyle::default() };
            let s = Shape { paint: Some(Paint::Solid(color::BLACK)), text: crate::text::plain(&said, &style, &Default::default()), anchor: VerticalAlign::Center, ..Shape::plain(Outline::Rect) };
            shape(p, o, &s, &named(&open), rels)
        }
    })
}

fn picture(named: &str, extra: &str, file: &str, at: &str) -> String {
    format!(
        "<p:pic><p:nvPicPr>{named}<p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr>{extra}</p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed=\"{file}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
         <p:spPr>{at}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
    )
}

fn media(p: &mut Project, kind: &str, f: &Rc<File>, named: &str, at: &str, rels: &mut Rels, poster: &mut Option<Rc<File>>) -> Result<String> {
    let path = p.file(f)?;
    let own = rels.add(kind, path.clone(), false);
    let embed = rels.add("http://schemas.microsoft.com/office/2007/relationships/media", path, false);
    if poster.is_none() {
        let (bytes, size) = picture::raster(POSTER.as_bytes(), (320.0, 180.0)).unwrap_or_default();
        *poster = Some(Rc::new(File { kind: picture::Kind::Picture, bytes, ext: "png", mime: "image/png", size: Some(size), name: "Poster.png".into() }));
    }
    let face = match poster {
        Some(f) => rels.add("image", p.file(f)?, false),
        None => String::new(),
    };
    let extra = format!(
        "<a:{kind}File r:link=\"{own}\"/><p:extLst><p:ext uri=\"{{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}}\"><p14:media xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" r:embed=\"{embed}\"/></p:ext></p:extLst>"
    );
    Ok(picture(named, &extra, &face, at))
}

fn line(p: &Project, l: Option<Line>) -> String {
    let Some(l) = l else { return "<a:ln><a:noFill/></a:ln>".into() };
    let dash = match l.style {
        BorderStyle::Dashed => "dash",
        BorderStyle::Dotted => "sysDot",
        _ => "solid",
    };
    format!("<a:ln w=\"{}\">{}<a:prstDash val=\"{dash}\"/></a:ln>", p.emu(l.width).clamp(0, 20_116_800), solid(l.color))
}

fn shape(p: &mut Project, o: &Object, s: &Shape, named: &str, rels: &mut Rels) -> String {
    let short = o.w.min(o.h).max(1.0);
    let (preset, adjust) = match s.outline {
        Outline::Rect if s.radius >= 0.5 => ("roundRect", format!("<a:gd name=\"adj\" fmla=\"val {}\"/>", ((s.radius / short).min(0.5) * 100_000.0).round())),
        Outline::Rect => ("rect", String::new()),
        Outline::Oval => ("ellipse", String::new()),
        Outline::Triangle => ("triangle", String::new()),
        Outline::RightTriangle => ("rtTriangle", String::new()),
        Outline::Star => ("star5", String::new()),
        Outline::Line => ("line", String::new()),
    };
    let fill = match &s.paint {
        Some(Paint::Solid(c)) => solid(*c),
        Some(Paint::Gradient { angle: turn, stops }) => {
            let mut stops = stops.clone();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            // At least two, or the file is damaged.
            if let [one] = stops.as_slice() {
                stops.push(*one);
            }
            let list: String = stops.iter().map(|(at, c)| format!("<a:gs pos=\"{}\">{}</a:gs>", (at * 100_000.0).round(), paint(*c))).collect();
            if list.is_empty() { "<a:noFill/>".into() } else { format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{list}</a:gsLst><a:lin ang=\"{}\" scaled=\"0\"/></a:gradFill>", angle(turn - 90.0)) }
        }
        None => "<a:noFill/>".into(),
    };
    let shadow = s.shadow.map_or(String::new(), |d| {
        format!(
            "<a:effectLst><a:outerShdw blurRad=\"{}\" dist=\"{}\" dir=\"{}\" algn=\"ctr\" rotWithShape=\"0\">{}</a:outerShdw></a:effectLst>",
            p.emu(d.blur).max(0),
            p.emu(d.x.hypot(d.y)).max(0),
            angle(d.y.atan2(d.x).to_degrees()),
            paint(d.color)
        )
    });
    let bare = s.paint.is_none() && s.line.is_none();
    let edge = s.line.map_or(0.0, |l| l.width);
    let anchor = match s.anchor {
        VerticalAlign::Top => "t",
        VerticalAlign::Center => "ctr",
        VerticalAlign::Bottom => "b",
    };
    // PowerPoint keeps text clear of round corners and ovals by itself, so
    // that much less is asked for; a label on one line there never breaks.
    let corner = match s.outline {
        Outline::Rect => s.radius.min(short / 2.0) * 0.292_9,
        _ => 0.0,
    };
    let label = corner > 0.0 && s.text.len() == 1 && crate::text::measure(&s.text, (o.w - s.inset.left - s.inset.right).max(1.0)).1 < s.text[0].size() * s.text[0].line * 1.5;
    let inset = |side: f64| (side + edge - corner).max(0.0);
    let mut words: String = s.text.iter().map(|x| para(p, x, rels)).collect();
    if words.is_empty() {
        words = "<a:p><a:endParaRPr/></a:p>".into();
    }
    format!(
        "<p:sp><p:nvSpPr>{named}<p:cNvSpPr{}/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"{preset}\"><a:avLst>{adjust}</a:avLst></a:prstGeom>{fill}{}{shadow}</p:spPr>\
         <p:txBody><a:bodyPr wrap=\"{}\" lIns=\"{}\" tIns=\"{}\" rIns=\"{}\" bIns=\"{}\" anchor=\"{anchor}\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{words}</p:txBody></p:sp>",
        if bare && !s.text.is_empty() { " txBox=\"1\"" } else { "" },
        frame(p, o),
        line(p, s.line),
        if label { "none" } else { "square" },
        p.emu(inset(s.inset.left)),
        p.emu(inset(s.inset.top)),
        p.emu(inset(s.inset.right)),
        p.emu(inset(s.inset.bottom)),
    )
}

fn para(p: &mut Project, x: &Para, rels: &mut Rels) -> String {
    let align = match x.align {
        TextAlign::Left => "l",
        TextAlign::Center => "ctr",
        TextAlign::Right => "r",
        TextAlign::Justify => "just",
    };
    let step = p.emu(INDENT * x.size());
    let (indent, mark) = match x.list {
        None => (String::new(), "<a:buNone/>"),
        Some(l) => (
            format!(" marL=\"{}\" indent=\"-{step}\" lvl=\"{}\"", step * i64::from(x.level + 1), x.level.min(8)),
            if l == List::Bullet { "<a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/>" } else { "<a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"arabicPeriod\"/>" },
        ),
    };
    // PowerPoint counts a single line as about 1.2 of the font's size.
    let mut s = format!(
        "<a:p><a:pPr{indent} algn=\"{align}\" rtl=\"{}\"><a:lnSpc><a:spcPct val=\"{}\"/></a:lnSpc><a:spcBef><a:spcPts val=\"{}\"/></a:spcBef><a:spcAft><a:spcPts val=\"0\"/></a:spcAft>{mark}</a:pPr>",
        u8::from(p.deck.rtl),
        (x.line / 1.2 * 100_000.0).round(),
        (points(p, x.before) * 100.0).round().clamp(0.0, 158_400.0),
    );
    for r in &x.runs {
        let text = with_values(p, &r.text);
        for (i, piece) in text.split('\n').enumerate() {
            let look = look(p, r, rels);
            if i > 0 {
                s.push_str(&format!("<a:br>{look}</a:br>"));
            }
            if !piece.is_empty() {
                s.push_str(&format!("<a:r>{look}<a:t>{}</a:t></a:r>", esc(piece)));
            }
        }
    }
    s + "</a:p>"
}

/// Stage pixels as points.
fn points(p: &Project, px: f64) -> f64 {
    px * p.unit / 12_700.0
}

fn look(p: &Project, r: &Run, rels: &mut Rels) -> String {
    let link = r.link.as_ref().map(|u| format!("<a:hlinkClick r:id=\"{}\"/>", rels.add("hyperlink", u.clone(), true))).unwrap_or_default();
    let font = esc(&r.font);
    format!(
        "<a:rPr lang=\"{}\" sz=\"{}\" b=\"{}\" i=\"{}\"{}{}{}{} dirty=\"0\">{}<a:latin typeface=\"{font}\"/><a:cs typeface=\"{font}\"/>{link}</a:rPr>",
        esc(&p.deck.language),
        (points(p, r.size) * 100.0).round().clamp(100.0, 400_000.0),
        u8::from(r.bold),
        u8::from(r.italic),
        if r.underline { " u=\"sng\"" } else { "" },
        if r.strike { " strike=\"sngStrike\"" } else { "" },
        match r.shift {
            1 => " baseline=\"30000\"",
            -1 => " baseline=\"-25000\"",
            _ => "",
        },
        if r.spacing == 0.0 { String::new() } else { format!(" spc=\"{}\"", (points(p, r.spacing) * 100.0).round().clamp(-400_000.0, 400_000.0)) },
        solid(r.color),
    )
}

/// Most of a variable's value that is shown in place of its name.
const MAX_VALUE: usize = 500;

/// `%Name%` with what the variable starts as: a slide can't show one. A value
/// goes in as it is, whatever names it holds itself.
fn with_values(p: &mut Project, text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let from = &rest[at + 1..];
        let named = from.find('%').and_then(|end| Some((end, p.deck.variables.iter().find(|v| v.name == from[..end])?)));
        match named {
            Some((end, v)) => {
                match &v.default_value {
                    ScalarValue::String(s) => {
                        out.extend(s.chars().take(MAX_VALUE));
                        if s.chars().nth(MAX_VALUE).is_some() {
                            p.notes.add("Variables that start with a long text show the beginning of it");
                        }
                    }
                    ScalarValue::Number(n) => out.push_str(&n.to_string()),
                    ScalarValue::Bool(b) => out.push_str(&b.to_string()),
                }
                p.notes.add("Variables in text show what they start as");
                rest = &from[end + 1..];
            }
            None => {
                out.push('%');
                rest = from;
            }
        }
    }
    out.push_str(rest);
    out
}
