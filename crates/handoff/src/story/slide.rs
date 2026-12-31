//! A slide, its layers and the objects on them.

use scormcraft_core::schema::{AnimationType, BorderStyle, SlideRevisit, TextAlign, TextStyle, TransitionType, VerticalAlign};

use crate::guid::NONE;
use super::{parts, trigger, words, Project, HEAD};
use crate::color::{self, Rgba};
use crate::flat::{Effect, FlatLayer, FlatSlide, Kind, Line, Object, Outline, Paint, Shape};
use crate::picture::File;
use crate::xml::{esc, n};

pub struct Made {
    pub xml: String,
    /// The library entries the slide uses.
    pub media: Vec<usize>,
    pub thumb: String,
}

/// An object with the GUIDs a trigger may name it by.
pub struct Named<'a> {
    pub object: &'a Object,
    pub guid: String,
    /// The layer it is on, if not on the slide itself.
    pub layer: Option<&'a FlatLayer>,
}

pub fn write(p: &mut Project, s: &FlatSlide) -> Made {
    let mut named: Vec<Named> = s.objects.iter().map(|o| Named { object: o, guid: p.guids.next(), layer: None }).collect();
    for l in &s.layers {
        named.extend(l.objects.iter().map(|o| Named { object: o, guid: p.guids.next(), layer: Some(l) }));
    }
    let trigs = trigger::write(p, s, &named);
    let mut media = Vec::new();
    let thumb = p.guids.next();
    let g = p.slides[&s.id].clone();

    let mut x = format!(
        "{HEAD}<sld g=\"{g}\" verG=\"{}\" timeManagerVisibilityLocked=\"true\" typeName=\"\" id=\"0\" state=\"0\" showMasterSp=\"false\" name=\"{}\" role=\"\" resetMode=\"{}\" layoutG=\"{}\" stateG=\"{NONE}\" \
         showPlay=\"false\" clrScheme=\"def\" isDrawingThemeUpgraded=\"true\" assetG=\"{NONE}\" backVis=\"show\" layoutType=\"Content\" hideToc=\"{}\" fmGuid=\"{NONE}\" advMode=\"{}\" linkType=\"none\" \
         showInReview=\"true\" zoomTransDur=\"1000\" useNextTrans=\"true\">",
        p.guids.next(),
        esc(&s.name),
        match s.revisit {
            SlideRevisit::Reset => "y",
            SlideRevisit::Resume => "n",
            SlideRevisit::Auto => "auto",
        },
        p.layout,
        !s.in_menu,
        if s.auto_advance { "auto" } else { "user" },
    );
    x.push_str(&span(p, s.length, true));
    x.push_str("<sz w=\"0\" h=\"0\" />");
    x.push_str(&transition(p, s));
    x.push_str(&format!("<bg>{}{}</bg><shapeLst>", solid("solidFill", s.background), parts::PLAIN));
    for (z, o) in named.iter().filter(|o| o.layer.is_none()).enumerate() {
        if p.is_over(x.len()) {
            break;
        }
        x.push_str(&object(p, o, z, s.background, trigs.on.get(&o.guid), &mut media));
    }
    let (w, h) = (p.deck.width, p.deck.height);
    x.push_str(&format!(
        "</shapeLst><trigLst>{}</trigLst><propBag><prop><key>oldsize</key><val><sz w=\"{w}\" h=\"{h}\" /></val></prop></propBag><note>{}</note>\
         <szCalc mode=\"scale\" fillA=\"mc\" v=\"3\"><cropRect l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><currSz w=\"{w}\" h=\"{h}\" /><lastSz w=\"{w}\" h=\"{h}\" /></szCalc>\
         <navData prev=\"{}\" prevGesture=\"{}\" next=\"{}\" nextGesture=\"{}\" submit=\"false\" default=\"true\" menu=\"true\" res=\"true\" glos=\"false\" notes=\"false\" seek=\"false\" replay=\"false\" play=\"false\" search=\"false\" ltBxClse=\"true\" />",
        trigs.slide,
        esc(&words::plain(&s.notes)),
        s.show_prev,
        s.show_prev,
        s.show_next,
        s.show_next,
    ));
    x.push_str("<sldLayerLst nextIdx=\"0\">");
    for (i, l) in s.layers.iter().enumerate() {
        let own: Vec<&Named> = named.iter().filter(|o| o.layer.is_some_and(|x| std::ptr::eq(x, l))).collect();
        x.push_str(&layer(p, l, i, &own, s.background, &trigs, &mut media));
        if p.is_over(x.len()) {
            break;
        }
    }
    x.push_str(&format!(
        "</sldLayerLst><thumb g=\"{thumb}\" sz=\"300\" /><panTime g=\"{}\" verG=\"{}\" timeManagerVisibilityLocked=\"false\" typeName=\"\" hide=\"false\" lock=\"false\">\
         <tmProps g=\"{}\" verG=\"{}\" cur=\"0\" min=\"5000\" visible=\"true\" hideAll=\"false\" /><tmCtxLst version=\"4\" /></panTime><panRect g=\"{}\"><rect l=\"0\" t=\"0\" r=\"0\" b=\"0\" /></panRect></sld>",
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
    ));
    media.sort_unstable();
    media.dedup();
    Made { xml: x, media, thumb }
}

fn layer(p: &mut Project, l: &FlatLayer, i: usize, objects: &[&Named], under: Rgba, trigs: &trigger::Written, media: &mut Vec<usize>) -> String {
    let g = p.layers[&l.id].clone();
    let mut x = format!(
        "<sldLayer g=\"{g}\" verG=\"{}\" timeManagerVisibilityLocked=\"false\" typeName=\"\" id=\"{}\" state=\"0\" showMasterSp=\"false\" name=\"{}\" role=\"\" resetMode=\"{}\" layoutG=\"{}\" stateG=\"{NONE}\" \
         showPlay=\"false\" clrScheme=\"def\" isDrawingThemeUpgraded=\"true\" modal=\"{}\" pause=\"{}\" stop=\"true\" hideEnd=\"{}\" top=\"{}\" seek=\"auto\">",
        p.guids.next(),
        i + 1,
        esc(&l.name),
        if l.resumes { "n" } else { "y" },
        p.layout,
        l.modal,
        l.pauses_base,
        l.hides_at_end,
        l.hides_others,
    );
    x.push_str(&span(p, l.length, false));
    x.push_str(&format!("<sz w=\"0\" h=\"0\" /><trans /><bg>{}</bg><shapeLst>", parts::PLAIN));
    for (z, o) in objects.iter().enumerate() {
        if p.is_over(x.len()) {
            break;
        }
        x.push_str(&object(p, o, z, under, trigs.on.get(&o.guid), media));
    }
    x.push_str(&format!("</shapeLst><trigLst>{}</trigLst></sldLayer>", trigs.on.get(&g).map_or("", String::as_str)));
    x
}

/// How long a slide's or a layer's timeline is.
fn span(p: &mut Project, ms: f64, visible: bool) -> String {
    let ms = n(ms.round().max(1.0));
    format!(
        "<tmProps g=\"{}\" verG=\"{}\" cur=\"0\" min=\"{ms}\" visible=\"{visible}\" hideAll=\"false\"><markers nextId=\"0\" /></tmProps><tmCtxLst version=\"1\"><tmCtx g=\"{}\" verG=\"{}\" start=\"0\" dur=\"{ms}\" min=\"250\" max=\"0\" \
         hasMax=\"false\" alwysShw=\"false\" untilEnd=\"false\" assetStart=\"0\" name=\"\" /></tmCtxLst>",
        p.guids.next(),
        p.guids.next(),
        p.guids.next(),
        p.guids.next()
    )
}

/// `PT0.75S`.
pub fn seconds(ms: f64) -> String {
    format!("PT{}S", n(ms.max(0.0) / 1000.0))
}

fn transition(p: &mut Project, s: &FlatSlide) -> String {
    let Some((kind, ms)) = s.transition else { return "<trans />".into() };
    let t = seconds(ms);
    match kind {
        TransitionType::Uncover => return format!("<trans dur=\"{t}\"><uncover dur=\"{t}\" dir=\"r\" /></trans>"),
        TransitionType::Fade => {}
        _ => p.notes.add("Slide transitions other than a fade became a fade"),
    }
    format!("<trans dur=\"{t}\"><fade dur=\"{t}\" type=\"smooth\" /></trans>")
}

pub fn colour(c: Rgba) -> String {
    let alpha = if c.a < 0.996 { format!("<alpha val=\"{}\" />", (c.a * 100_000.0).round()) } else { String::new() };
    format!("<clr><srgbClr val=\"{}\" />{alpha}</clr>", c.hex())
}

pub fn solid(tag: &str, c: Rgba) -> String {
    format!("<{tag}>{}</{tag}>", colour(c))
}

fn effect(p: &mut Project, e: Effect, exit: bool) -> String {
    use AnimationType as A;
    let t = seconds(e.ms);
    let fly = |dir: &str| {
        let ease = if exit { "in" } else { "out" };
        format!("<fly dur=\"{t}\" lvl=\"none\" easingDir=\"{ease}\" easingType=\"cubic\" dir=\"{dir}\" />")
    };
    let plain = |tag: &str| format!("<{tag} dur=\"{t}\" lvl=\"none\" easingDir=\"none\" easingType=\"lin\" dir=\"none\" />");
    let inner = match e.kind {
        A::FadeIn | A::FadeOut => plain("fade"),
        // Named for where it moves to; Storyline names where it comes from.
        A::SlideUp | A::SlideOutDown => fly("b"),
        A::SlideDown | A::SlideOutUp => fly("t"),
        A::SlideLeft | A::SlideOutRight => fly("r"),
        A::SlideRight | A::SlideOutLeft => fly("l"),
        A::ZoomIn | A::ZoomOut => format!("<zoom dur=\"{t}\" lvl=\"none\" easingDir=\"none\" easingType=\"lin\" vp=\"sld\" />"),
        A::Grow | A::Shrink => plain("growShrink"),
        A::SpinIn | A::SpinOut => plain("growTurn"),
        A::Wipe | A::Typewriter => format!("<wipe dur=\"{t}\" lvl=\"none\" easingDir=\"none\" easingType=\"lin\" dir=\"none\" wd=\"l\" />"),
        _ => {
            p.notes.add("Animations Storyline has no match for became a fade");
            plain("fade")
        }
    };
    let tag = if exit { "exit" } else { "entr" };
    format!("<{tag}>{inner}</{tag}>")
}

fn line_style(l: Option<Line>) -> String {
    let (w, dash) = match l {
        Some(l) => (
            l.width,
            match l.style {
                BorderStyle::Dashed => "dash",
                BorderStyle::Dotted => "sysDot",
                _ => "sld",
            },
        ),
        None => (0.0, "sld"),
    };
    format!(
        "<lineStyle w=\"{0}\" scale=\"{0}\" cap=\"flat\" join=\"rnd\" dash=\"{dash}\" cmpnd=\"sng\"><arrow scale=\"{0}\"><begin type=\"none\" sz=\"size5\" /><end type=\"none\" sz=\"size5\" /></arrow></lineStyle>",
        n(w)
    )
}

/// A shape's fill, line and shadow.
fn look(p: &mut Project, s: &Shape) -> String {
    let fill = match &s.paint {
        Some(Paint::Solid(c)) => solid("solidFill", *c),
        Some(Paint::Gradient { angle, stops }) => {
            let mut x = format!(
                "<gradFill type=\"lin\" style=\"def\" rot=\"none\" angle=\"{}\"><centerPt x=\"-1\" y=\"-1\" /><fillRect l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><stops>",
                n((angle - 90.0).rem_euclid(360.0))
            );
            for (at, c) in stops {
                x.push_str(&format!("<stop g=\"{}\" verG=\"{}\" pos=\"{}\">{}</stop>", p.guids.next(), p.guids.next(), n(at * 100.0), colour(*c)));
            }
            x + "</stops></gradFill>"
        }
        None => "<noFill />".into(),
    };
    let line = s.line.map_or("<noLine />".to_owned(), |l| solid("solidLine", l.color));
    let shadow = match s.shadow {
        Some(d) => format!(
            "<shdw sz=\"100\" blur=\"{}\" angle=\"{}\" dist=\"{}\"><preset val=\"cstm\" mode=\"cstm\" />{}</shdw>",
            n(d.blur),
            n(d.y.atan2(d.x).to_degrees().rem_euclid(360.0)),
            n(d.x.hypot(d.y)),
            colour(d.color)
        ),
        None => parts::NO_SHADOW.into(),
    };
    format!("<bG shine=\"false\">{fill}{line}{}{shadow}</bG>", line_style(s.line))
}

/// The attributes and parts every object has, in the order Storyline keeps them.
struct Body<'a> {
    tag: &'a str,
    attrs: String,
    text: bool,
    look: String,
    /// The shape's own geometry.
    geometry: String,
    /// The document, not escaped.
    words: String,
    plain: String,
    /// Left, top, right, bottom.
    inset: [f64; 4],
    /// `l`, `c` or `r`, and `t`, `m` or `b`.
    align: &'static str,
    anchor: &'static str,
    /// What comes last.
    tail: String,
}

/// What one use of an object has besides its look: an object on a slide has
/// all of it, the picture of a state only a place.
#[derive(Default)]
struct Use<'a> {
    guid: String,
    name: &'a str,
    alt: &'a str,
    z: usize,
    initial: String,
    triggers: &'a str,
    states: String,
    start: f64,
    end: Option<f64>,
    effects: String,
    /// The object a state's picture belongs to.
    parent: Option<&'a str>,
}

fn object(p: &mut Project, o: &Named, z: usize, under: Rgba, trigs: Option<&String>, media: &mut Vec<usize>) -> String {
    let at = o.object;
    let mut states = String::new();
    for (name, drawn) in &at.states {
            let name = state_name(name);
            let mut inner = String::new();
            for (n, d) in drawn.iter().enumerate() {
                let face = body(p, d, &d.kind, under, media);
                let place = Place { x: d.x, y: d.y, w: d.w, h: d.h, rotation: d.rotation, flip: d.flip };
                let used = Use { guid: p.guids.next(), name: &d.name, alt: &d.alt, z: n, parent: Some(&o.guid), ..Use::default() };
                inner.push_str(&element(p, &face, &place, &used));
            }
            let ids: Vec<String> = (0..5).map(|_| p.guids.next()).collect();
            states.push_str(&format!(
                "<state g=\"{}\" verG=\"{}\" timeManagerVisibilityLocked=\"false\" typeName=\"\" id=\"0\" state=\"0\" showMasterSp=\"false\" name=\"{}\" role=\"\" resetMode=\"auto\" layoutG=\"{NONE}\" stateG=\"{NONE}\" \
                 showPlay=\"false\" clrScheme=\"def\" isDrawingThemeUpgraded=\"true\" defG=\"{NONE}\"><tmProps g=\"{}\" verG=\"{}\" cur=\"0\" min=\"5000\" visible=\"true\" hideAll=\"false\" /><tmCtxLst version=\"1\">\
                 <tmCtx g=\"{}\" verG=\"{}\" start=\"0\" dur=\"3000\" min=\"125\" max=\"0\" hasMax=\"false\" alwysShw=\"false\" untilEnd=\"false\" assetStart=\"0\" name=\"\" /></tmCtxLst><sz w=\"0\" h=\"0\" /><trans /><bg />\
                 <shapeLst>{inner}</shapeLst><trigLst /><text></text><shapeSz w=\"0\" h=\"0\" /></state>",
                ids[0],
                ids[1],
                esc(&name),
                ids[2],
                ids[3],
                ids[4],
                p.guids.next(),
            ));
    }
    let face = body(p, at, &at.kind, under, media);
    let mut effects = String::new();
    if let Some(e) = at.enter {
        effects.push_str(&effect(p, e, false));
    }
    if let Some(e) = at.exit {
        effects.push_str(&effect(p, e, true));
    }
    let used = Use {
        guid: o.guid.clone(),
        name: &at.name,
        alt: &at.alt,
        z,
        initial: at.initial.as_deref().map(state_name).unwrap_or_default(),
        triggers: trigs.map_or("", String::as_str),
        states,
        start: at.start,
        end: at.end,
        effects,
        parent: None,
    };
    element(p, &face, &Place { x: at.x, y: at.y, w: at.w, h: at.h, rotation: at.rotation, flip: at.flip }, &used)
}

/// The object as XML.
fn element(p: &mut Project, b: &Body, at: &Place, u: &Use) -> String {
    let ids: Vec<String> = (0..5).map(|_| p.guids.next()).collect();
    let (w, h) = (p.deck.width, p.deck.height);
    let parent = u.parent.map(|g| format!(" parentG=\"{g}\"")).unwrap_or_default();
    let mut x = format!(
        "<{} g=\"{}\" verG=\"{}\" timeManagerVisibilityLocked=\"false\" typeName=\"\" id=\"{}\" name=\"{}\" state=\"{}\" zOrder=\"{}\" editCtx=\"Normal\" initState=\"{}\" handCur=\"true\" rot=\"{}\" acc=\"true\"{}{parent}",
        b.tag,
        u.guid,
        ids[0],
        u.z + 1,
        esc(u.name),
        if b.tag == "sound" { 106_503 } else { 107_271 },
        u.z,
        esc(&u.initial),
        if at.rotation == 0.0 || b.tag == "line" { "-1".to_owned() } else { n(at.rotation) },
        b.attrs,
    );
    if b.text {
        x.push_str(&format!(
            " autoFit=\"none\" shdw=\"false\" wrap=\"true\" rtl=\"{}\" defHorzAlign=\"{}\" horzAlign=\"{}\" vertAlign=\"{}\" textDir=\"horz\"",
            p.deck.rtl, b.align, b.align, b.anchor
        ));
    }
    let context = match b.tag {
        "sound" => "sndTmCtx",
        _ if b.text => "txtTmCtx",
        _ => "tmCtx",
    };
    // An object that stays to the end keeps going with the slide however long it is made.
    let ends = u.end.map_or("true", |_| "false");
    let lasts = (u.end.unwrap_or(u.start + 5000.0) - u.start).max(1.0);
    x.push_str(&format!(
        "><tmProps g=\"{}\" verG=\"{}\" cur=\"0\" min=\"5000\" visible=\"true\" hideAll=\"false\" /><tmCtxLst version=\"2\"><{context} g=\"{}\" verG=\"{}\" start=\"{}\" dur=\"{}\" min=\"250\" max=\"0\" hasMax=\"false\" \
         alwysShw=\"false\" untilEnd=\"{ends}\" assetStart=\"0\" name=\"\"{} /></tmCtxLst>",
        ids[1],
        ids[2],
        ids[3],
        ids[4],
        n(u.start.round()),
        n(lasts.round()),
        if b.tag == "sound" { " audioStart=\"0\"" } else { "" },
    ));
    // Hotspots have no animations in Storyline.
    if !b.tag.starts_with("clkArea") {
        x.push_str(&format!("<animEffect>{}</animEffect>", u.effects));
    }
    x.push_str(&format!("<childLst /><trigLst>{}</trigLst><stateLst>{}</stateLst>{}<sldSz w=\"{w}\" h=\"{h}\" />", u.triggers, u.states, b.look));
    let (l, r) = if at.flip { (at.x + at.w, at.x) } else { (at.x, at.x + at.w) };
    let (l, t, r, bottom) = if b.tag == "line" {
        // A line has two ends and no turn.
        let (sin, cos) = at.rotation.to_radians().sin_cos();
        let (cx, cy, half) = (at.x + at.w / 2.0, at.y + at.h / 2.0, at.w / 2.0);
        (cx - half * cos, cy - half * sin, cx + half * cos, cy + half * sin)
    } else {
        (l, at.y, r, at.y + at.h)
    };
    x.push_str(&format!(
        "<loc l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\" /><hLink enabled=\"false\" trigG=\"{NONE}\" /><fmtText>{}</fmtText><propBag><prop><key>oldsize</key><val><sz w=\"{w}\" h=\"{h}\" /></val></prop></propBag>",
        n(l),
        n(t),
        n(r),
        n(bottom),
        esc(&b.words),
    ));
    if !u.alt.is_empty() {
        x.push_str(&format!("<alt>{}</alt>", esc(u.alt)));
    }
    x.push_str(&b.geometry);
    x.push_str(&format!(
        "<dialData dialType=\"None\" varG=\"{NONE}\" defVarG=\"{NONE}\" updateAction=\"drag\" increment=\"1\" rotation=\"180\" rotationIndicatorOffsetDegrees=\"0\" indicatorPaintMode=\"Always\">\
         <values start=\"0\" end=\"12\" /><rotationPoint xOffset=\"0\" yOffset=\"0\" /></dialData>"
    ));
    if b.text {
        let [l, t, r, bottom] = b.inset;
        x.push_str(&format!(
            "<textMargin l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\" /><bounds l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><resize fontNm=\"\" fontSz=\"0\" /><margins l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><parLst /><plain>{}</plain><hLinkLst />",
            n(l),
            n(t),
            n(r),
            n(bottom),
            esc(&b.plain)
        ));
    }
    x.push_str(&b.tail);
    x.push_str(&format!("</{}>", b.tag));
    x
}

#[derive(Default)]
struct Place {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rotation: f64,
    flip: bool,
}

/// A state as Storyline names its own ones.
pub fn state_name(s: &str) -> String {
    if scormcraft_core::schema::BUILTIN_STATES.contains(&s) {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    } else {
        s.to_owned()
    }
}

fn body(p: &mut Project, o: &Object, kind: &Kind, under: Rgba, media: &mut Vec<usize>) -> Body<'static> {
    let mut asset = |p: &mut Project, f: &std::rc::Rc<File>| {
        let i = p.media(f);
        media.push(i);
        p.media[i].guid.clone()
    };
    let none = Body {
        tag: "rect",
        attrs: String::new(),
        text: false,
        look: format!("<bG shine=\"false\"><noFill /><noLine />{}{}</bG>", line_style(None), parts::NO_SHADOW),
        geometry: String::new(),
        words: String::new(),
        plain: String::new(),
        inset: [0.0; 4],
        align: "l",
        anchor: "t",
        tail: String::new(),
    };
    match kind {
        Kind::Shape(s) => shape(p, o, s, under),
        Kind::Hotspot { round } => Body { tag: if *round { "clkAreaOval" } else { "clkAreaRect" }, text: true, ..none },
        Kind::Picture(f) => {
            let g = asset(p, f);
            Body {
                tag: "pic",
                attrs: format!(" assetG=\"{g}\" imgSet=\"true\" blend=\"srcCpy\" useFileName=\"true\" freeForm=\"false\""),
                tail: "<picFormat><offset /><tile mirror=\"Clamp\">Clamp</tile><sourceRect l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><pic><brightness /><contrast /><recolor><clr /></recolor><blend><clr /></blend></pic></picFormat>".into(),
                ..none
            }
        }
        Kind::Sound { file: f, plays } => {
            if !plays {
                p.notes.add("Sounds that waited for a click start by themselves");
            }
            let g = asset(p, f);
            Body {
                tag: "sound",
                attrs: format!(" assetG=\"{g}\""),
                tail: format!("<sndProps volume=\"50\" mute=\"false\" loop=\"false\" playAll=\"false\" advMode=\"auto\"><origFile>{}</origFile></sndProps>", esc(&f.name)),
                ..none
            }
        }
        Kind::Video(_) | Kind::WebVideo(_) => {
            let said = match kind {
                Kind::Video(f) => format!("Video: {}", f.name),
                Kind::WebVideo(u) => format!("Video: {u}"),
                _ => String::new(),
            };
            let style = TextStyle {
                font_size: 16.0,
                color: scormcraft_core::Color::hex("#ffffff"),
                text_align: TextAlign::Center,
                ..Default::default()
            };
            let s = Shape {
                paint: Some(Paint::Solid(color::BLACK)),
                text: crate::text::plain(&said, &style, &Default::default()),
                anchor: VerticalAlign::Center,
                ..Shape::plain(Outline::Rect)
            };
            shape(p, o, &s, under)
        }
    }
}

fn shape(p: &mut Project, o: &Object, s: &Shape, under: Rgba) -> Body<'static> {
    let short_side = o.w.min(o.h).max(1.0);
    let bare = s.paint.is_none() && s.line.is_none();
    let (tag, geometry) = match s.outline {
        Outline::Rect if s.radius >= 0.5 => (
            "roundRect",
            format!("<prstGeom><roundRect vertexSet=\"true\" radius=\"{}\" /></prstGeom>", ((s.radius / short_side).min(0.5) * 100_000.0).round() / 100_000.0),
        ),
        Outline::Rect if bare && !s.text.is_empty() => ("textBox", String::new()),
        Outline::Rect => ("rect", String::new()),
        Outline::Oval => ("oval", String::new()),
        Outline::Triangle => ("triangle", String::new()),
        Outline::RightTriangle => ("rightTriangle", String::new()),
        Outline::Star => ("star", String::new()),
        Outline::Line => ("line", String::new()),
    };
    let behind = match &s.paint {
        Some(Paint::Solid(c)) => color::over(*c, under),
        Some(Paint::Gradient { stops, .. }) => stops.first().map_or(under, |x| color::over(x.1, under)),
        None => under,
    };
    let rtl = p.deck.rtl;
    // An outline takes room inside a box here; there it straddles the edge.
    let bw = s.line.map_or(0.0, |l| l.width);
    Body {
        tag,
        attrs: String::new(),
        text: true,
        look: look(p, s),
        geometry,
        words: if s.text.is_empty() { String::new() } else { words::document(&s.text, rtl, behind) },
        plain: s.text.iter().map(|x| x.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n"),
        inset: [s.inset.left + bw, s.inset.top + bw, s.inset.right + bw, s.inset.bottom + bw],
        align: match s.text.first().map(|x| x.align) {
            Some(TextAlign::Center) => "c",
            Some(TextAlign::Right) => "r",
            _ => "l",
        },
        anchor: match s.anchor {
            VerticalAlign::Top => "t",
            VerticalAlign::Center => "m",
            VerticalAlign::Bottom => "b",
        },
        tail: String::new(),
    }
}
