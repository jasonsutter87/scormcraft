//! Building a slide from its content in one design.
//!
//! Every design is a flow tree under one page container at the stage's
//! top-left (so the slide reflows on phones), drawn with theme colours and
//! fonts. Sizes are for a 1280 x 720 stage and scale with the real one.

use scormcraft_core::schema::{Slide, StageSize};
use scormcraft_core::Id;
use serde_json::{json, Map, Value};

use crate::content::{plain, Content, Item};
use crate::{Design, Refusal};

/// The page container's name starts with this, then the design's id.
pub(crate) const DESIGN_PREFIX: &str = "Design: ";

const HEADING: &str = "var(--pd-font-heading)";
const BODY: &str = "var(--pd-font-body)";
const INK: &str = "var(--pd-text)";
const SOFT: &str = "var(--pd-text-light)";
const ACCENT: &str = "var(--pd-accent)";
const PAPER: &str = "var(--pd-background)";
const CARD: &str = "var(--pd-surface)";

/// How a text is drawn in a design.
#[derive(Clone, Copy)]
struct Look {
    size: f64,
    weight: &'static str,
    color: &'static str,
    font: &'static str,
    align: &'static str,
    line: f64,
    spacing: f64,
    upper: bool,
}

impl Look {
    fn new(size: f64, weight: &'static str, color: &'static str, font: &'static str, line: f64) -> Self {
        Look { size, weight, color, font, align: "left", line, spacing: 0.0, upper: false }
    }
    fn centred(mut self) -> Self {
        self.align = "center";
        self
    }
    fn coloured(mut self, c: &'static str) -> Self {
        self.color = c;
        self
    }
}

/// Sizes for this slide: a long title or many items get smaller type.
struct Scale {
    k: f64,
    many: bool,
}

impl Scale {
    fn px(&self, v: f64) -> f64 {
        (v * self.k).round()
    }
}

fn eyebrow_look(s: &Scale) -> Look {
    Look { spacing: 2.5, upper: true, ..Look::new(s.px(14.0), "700", ACCENT, BODY, 1.4) }
}
fn hero_title(s: &Scale, len: usize) -> Look {
    let size = if len > 60 { 46.0 } else if len > 36 { 54.0 } else { 64.0 };
    Look { spacing: -1.0, ..Look::new(s.px(size), "800", INK, HEADING, 1.05) }
}
fn section_title(s: &Scale, len: usize) -> Look {
    let size = if len > 50 { 34.0 } else { 42.0 };
    Look { spacing: -0.5, ..Look::new(s.px(size), "800", INK, HEADING, 1.1) }
}
fn lead_look(s: &Scale) -> Look {
    Look::new(s.px(20.0), "400", SOFT, BODY, 1.5)
}
fn item_title(s: &Scale) -> Look {
    Look::new(s.px(if s.many { 18.0 } else { 21.0 }), "700", INK, HEADING, 1.25)
}
fn item_body(s: &Scale) -> Look {
    Look::new(s.px(if s.many { 14.0 } else { 16.0 }), "400", SOFT, BODY, 1.5)
}

fn new_id(prefix: &str) -> String {
    Id::with_prefix(prefix).to_string()
}

/// Base fields that belong to a block's old place, not to its content.
const PLACE: [&str; 11] =
    ["background", "border", "shadow", "shadows", "fill", "rotation", "outline", "clip", "colSpan", "flipH", "flipV"];

fn flow(w: Value, h: Value) -> Value {
    json!({ "width": w, "height": h })
}

/// `t`, an original text block, restyled as `look` and named `name`.
fn text(t: &Value, name: &str, look: Look) -> Value {
    let mut b = t.clone();
    let o = b.as_object_mut().expect("a block is an object");
    for k in PLACE {
        o.remove(k);
    }
    o.insert("name".into(), json!(name));
    o.insert("flow".into(), flow(json!("fill"), json!("hug")));
    let style = o.entry("style").or_insert_with(|| json!({}));
    if let Some(st) = style.as_object_mut() {
        st.remove("preset");
        st.insert("fontFamily".into(), json!(look.font));
        st.insert("fontSize".into(), json!(look.size));
        st.insert("fontWeight".into(), json!(look.weight));
        st.insert("color".into(), json!(look.color));
        st.insert("textAlign".into(), json!(look.align));
        st.insert("verticalAlign".into(), json!("top"));
        st.insert("lineHeight".into(), json!(look.line));
        st.insert("letterSpacing".into(), json!(look.spacing));
        st.insert("textTransform".into(), json!(if look.upper { "uppercase" } else { "none" }));
    }
    b
}

/// A new text block a design adds: an item's number or check.
fn added(name: &str, html: &str, look: Look) -> Value {
    let mut t = json!({
        "id": new_id("text"), "type": "text", "content": { "en": html },
        "position": { "x": 0, "y": 0 }, "size": { "width": 48, "height": 48 }, "style": {}
    });
    t = text(&t, name, look);
    t
}

/// A circle badge around a short text (a number or a check).
fn badge(mut t: Value, d: f64, fill: &str) -> Value {
    let o = t.as_object_mut().expect("object");
    o.insert("flow".into(), flow(json!({ "fixed": d }), json!({ "fixed": d })));
    o.insert("background".into(), json!({ "kind": "solid", "color": fill }));
    o.insert("border".into(), json!({ "width": 0, "color": "#000000", "style": "solid", "radius": d / 2.0 }));
    if let Some(st) = o.get_mut("style").and_then(Value::as_object_mut) {
        st.insert("textAlign".into(), json!("center"));
        st.insert("verticalAlign".into(), json!("center"));
        st.insert("lineHeight".into(), json!(1.0));
    }
    t
}

fn fixed_width(mut b: Value, w: f64) -> Value {
    if let Some(f) = b.get_mut("flow").and_then(Value::as_object_mut) {
        f.insert("width".into(), json!({ "fixed": w }));
    }
    b
}

/// A flow container. `extra` adds or overrides fields.
fn boxed(layout: &str, children: Vec<Value>, extra: Value) -> Value {
    let mut b = json!({
        "id": new_id("container"), "type": "container", "layout": layout,
        "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 100 },
        "flow": flow(json!("fill"), json!("hug")), "children": children
    });
    if let (Some(o), Value::Object(e)) = (b.as_object_mut(), extra) {
        o.extend(e);
    }
    b
}

fn pad(top: f64, right: f64, bottom: f64, left: f64) -> Value {
    json!({ "top": top, "right": right, "bottom": bottom, "left": left })
}

fn card_look(fill: &str, radius: f64, padding: f64, shadow: bool) -> Value {
    let mut m = Map::new();
    m.insert("fill".into(), json!(fill));
    m.insert("border".into(), json!({ "width": 0, "color": "#000000", "style": "solid", "radius": radius }));
    m.insert("paddingSides".into(), pad(padding, padding, padding, padding));
    if shadow {
        m.insert("shadow".into(), json!({ "offsetX": 0, "offsetY": 8, "blur": 24, "spread": 0, "color": "rgba(15,23,42,0.10)", "inset": false }));
    }
    Value::Object(m)
}

fn merge(a: Value, b: Value) -> Value {
    match (a, b) {
        (Value::Object(mut a), Value::Object(b)) => {
            a.extend(b);
            Value::Object(a)
        }
        (a, _) => a,
    }
}

/// The heading group: eyebrow, title, lead and extra paragraphs.
fn head(c: &Content, s: &Scale, hero: bool, centred: bool, on: Option<&'static str>) -> Vec<Value> {
    let mut out = Vec::new();
    let tint = |l: Look| {
        let l = if centred { l.centred() } else { l };
        match on {
            Some(col) => l.coloured(col),
            None => l,
        }
    };
    if let Some(e) = &c.eyebrow {
        let l = if centred { eyebrow_look(s).centred() } else { eyebrow_look(s) };
        out.push(text(e, "Eyebrow", l));
    }
    if let Some(t) = &c.title {
        let len = plain(t).chars().count();
        out.push(text(t, "Title", tint(if hero { hero_title(s, len) } else { section_title(s, len) })));
    }
    if let Some(l) = &c.lead {
        out.push(text(l, "Lead", tint(lead_look(s))));
    }
    for x in &c.extras {
        out.push(text(x, "Extra", tint(lead_look(s))));
    }
    out
}

/// The narrowest a design makes a button.
const MIN_BUTTON_WIDTH: f64 = 160.0;

fn actions(c: &Content, centred: bool) -> Option<Value> {
    if c.buttons.is_empty() {
        return None;
    }
    let buttons = c
        .buttons
        .iter()
        .map(|b| {
            let mut b = b.clone();
            if let Some(o) = b.as_object_mut() {
                o.remove("rotation");
                // Hugging its label alone, a short one ("Start") makes a sliver of a button.
                let min = o.get("flow").and_then(|f| f.get("minWidth")).cloned().unwrap_or(json!(MIN_BUTTON_WIDTH));
                let mut f = flow(json!("hug"), json!({ "fixed": 48 }));
                f["minWidth"] = min;
                o.insert("flow".into(), f);
            }
            b
        })
        .collect();
    let mut extra = json!({ "name": "Actions", "gap": 12, "wrap": true });
    if centred {
        extra["justify"] = json!("center");
    }
    Some(boxed("row", buttons, extra))
}

fn media(c: &Content, height: f64) -> Vec<Value> {
    c.media
        .iter()
        .map(|m| {
            let mut m = m.clone();
            if let Some(o) = m.as_object_mut() {
                o.remove("rotation");
                o.insert("flow".into(), flow(json!("fill"), json!({ "fixed": height })));
                if o.get("type").and_then(Value::as_str) == Some("image") {
                    o.insert("fit".into(), json!("cover"));
                }
                o.insert("border".into(), json!({ "width": 0, "color": "#000000", "style": "solid", "radius": 16 }));
            }
            m
        })
        .collect()
}

/// An item's mark as written, else its number, as a badge or plain.
fn mark(it: &Item, n: usize, look: Look, generate: bool) -> Option<Value> {
    match &it.mark {
        Some(m) => Some(text(m, &format!("Item {n} mark"), look)),
        None if generate => Some(added(&format!("Item {n} number"), &n.to_string(), look)),
        None => None,
    }
}

/// An item's title and body texts.
fn words(it: &Item, n: usize, s: &Scale, centred: bool, on: Option<&'static str>) -> Vec<Value> {
    let tint = |l: Look| {
        let l = if centred { l.centred() } else { l };
        on.map_or(l, |c| l.coloured(c))
    };
    let mut out = Vec::new();
    if let Some(t) = &it.title {
        out.push(text(t, &format!("Item {n} title"), tint(item_title(s))));
    }
    for b in &it.body {
        out.push(text(b, &format!("Item {n} body"), tint(item_body(s))));
    }
    out
}

fn number_look(s: &Scale) -> Look {
    Look::new(s.px(18.0), "800", INK, HEADING, 1.0).centred()
}

// ---------------------------------------------------------------------------
// The designs
// ---------------------------------------------------------------------------

/// Items as compact rows: a check or number beside the words.
fn compact_rows(c: &Content, s: &Scale, numbered: bool) -> Vec<Value> {
    c.items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 1;
            let m = match (&it.mark, numbered) {
                (Some(_), _) | (None, true) => mark(it, n, number_look(s), true).map(|m| badge(m, s.px(32.0), ACCENT)),
                (None, false) => Some(badge(added(&format!("Item {n} check"), "✓", number_look(s)), s.px(28.0), ACCENT)),
            };
            let words = boxed("column", words(it, n, s, false, None), json!({ "gap": 2 }));
            boxed("row", m.into_iter().chain([words]).collect(), json!({ "gap": 12, "align": "start" }))
        })
        .collect()
}

fn split(c: &Content, s: &Scale, reverse: bool) -> Value {
    let mut text_col = head(c, s, true, false, None);
    let figure = if !c.media.is_empty() {
        if !c.items.is_empty() {
            text_col.push(boxed("column", compact_rows(c, s, false), json!({ "gap": 10 })));
        }
        Some(boxed("column", media(c, s.px(400.0)), json!({ "gap": 12 })))
    } else if !c.items.is_empty() {
        Some(fixed_width(
            boxed("column", compact_rows(c, s, false), merge(json!({ "name": "Figure", "gap": 14 }), card_look(CARD, 16.0, 24.0, true))),
            s.px(460.0),
        ))
    } else {
        None
    };
    text_col.extend(actions(c, false));
    let text_col = boxed("column", text_col, json!({ "gap": 18 }));
    let mut row = vec![text_col];
    if let Some(f) = figure {
        if reverse { row.insert(0, f) } else { row.push(f) }
    }
    boxed("row", row, json!({ "gap": 56, "align": "center" }))
}

/// Items as a grid of small cells, `cols` wide.
fn cells(c: &Content, s: &Scale, cols: usize, centred: bool, look: Value, on: Option<&'static str>) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let cols = cols.min(c.items.len()).max(1);
    let cells = c
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 1;
            let mut kids: Vec<Value> = mark(it, n, Look { upper: true, ..eyebrow_look(s) }, false).into_iter().collect();
            kids.extend(words(it, n, s, centred, on));
            boxed("column", kids, merge(json!({ "gap": 6 }), look.clone()))
        })
        .collect();
    Some(boxed("grid", cells, json!({ "columns": vec![json!({ "fr": 1 }); cols], "gap": 16, "align": "stretch" })))
}

fn centre(c: &Content, s: &Scale) -> Value {
    let mut kids = head(c, s, true, true, None);
    kids.extend(actions(c, true));
    kids.extend(media(c, s.px(300.0)));
    kids.extend(cells(c, s, 4, true, card_look(CARD, 14.0, 18.0, false), None));
    boxed("column", kids, json!({ "gap": 18, "align": "center" }))
}

fn minimal(c: &Content, s: &Scale) -> Value {
    let mut kids = head(c, s, true, false, None);
    let rows = c.items.iter().enumerate().map(|(i, it)| {
        let n = i + 1;
        let mut ws: Vec<Value> = mark(it, n, Look { upper: true, ..eyebrow_look(s) }, false).into_iter().map(|m| fixed_width(m, s.px(48.0))).collect();
        ws.extend(words(it, n, s, false, None));
        boxed("row", ws, json!({ "gap": 14, "wrap": true, "align": "baseline" }))
    });
    let rows: Vec<Value> = rows.collect();
    if !rows.is_empty() {
        kids.push(boxed("column", rows, json!({ "gap": 10 })));
    }
    kids.extend(actions(c, false));
    kids.extend(media(c, s.px(260.0)));
    boxed("column", kids, json!({ "gap": 20 }))
}

fn colour_card(c: &Content, s: &Scale) -> Value {
    let mut inner = head(c, s, true, true, Some(INK));
    inner.extend(actions(c, true));
    inner.extend(cells(c, s, 4, true, json!({}), Some(INK)));
    let card = boxed("column", inner, merge(json!({ "gap": 18, "align": "center" }), card_look(ACCENT, 24.0, s.px(52.0), true)));
    let mut kids = vec![card];
    kids.extend(media(c, s.px(220.0)));
    boxed("column", kids, json!({ "gap": 20 }))
}

fn panel(c: &Content, s: &Scale) -> Value {
    let mut kids = head(c, s, true, true, Some(PAPER));
    kids.extend(actions(c, true));
    let line = json!({ "border": { "width": 0, "color": "#000000", "style": "solid", "radius": 0 }, "paddingSides": pad(14.0, 0.0, 0.0, 0.0) });
    kids.extend(cells(c, s, 4, true, line, Some(PAPER)));
    kids.extend(media(c, s.px(260.0)));
    boxed("column", kids, json!({ "gap": 20, "align": "center" }))
}

fn strip(c: &Content, s: &Scale) -> Value {
    let mut kids = head(c, s, true, true, None);
    kids.extend(actions(c, true));
    kids.extend(media(c, s.px(240.0)));
    if !c.items.is_empty() {
        let cols = c.items.len().min(4);
        let cells = c
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let n = i + 1;
                let mut ws: Vec<Value> = mark(it, n, Look::new(s.px(30.0), "800", ACCENT, HEADING, 1.0), false).into_iter().collect();
                ws.extend(words(it, n, s, false, None));
                boxed("column", ws, merge(json!({ "gap": 6 }), card_look(CARD, if cols == 1 { 14.0 } else { 0.0 }, s.px(20.0), false)))
            })
            .collect();
        kids.push(boxed(
            "grid",
            cells,
            json!({ "columns": vec![json!({ "fr": 1 }); cols], "gap": 2, "align": "stretch" }),
        ));
    }
    boxed("column", kids, json!({ "gap": 22, "align": "center" }))
}

fn editorial(c: &Content, s: &Scale) -> Value {
    let rule = boxed("row", vec![], json!({ "name": "Rule", "fill": ACCENT, "flow": flow(json!({ "fixed": s.px(120.0) }), json!({ "fixed": 6 })) }));
    let mut left = Vec::new();
    if let Some(e) = &c.eyebrow {
        left.push(text(e, "Eyebrow", eyebrow_look(s)));
    }
    if let Some(t) = &c.title {
        let len = plain(t).chars().count();
        let l = hero_title(s, len);
        left.push(text(t, "Title", Look { size: (l.size * 1.15).round(), line: 1.0, ..l }));
    }
    let mut right = Vec::new();
    if let Some(l) = &c.lead {
        right.push(text(l, "Lead", lead_look(s)));
    }
    for x in &c.extras {
        right.push(text(x, "Extra", lead_look(s)));
    }
    if !c.items.is_empty() {
        right.push(boxed("column", compact_rows(c, s, true), json!({ "gap": 10 })));
    }
    right.extend(actions(c, false));
    let row = boxed(
        "row",
        vec![boxed("column", left, json!({ "gap": 14 })), boxed("column", right, json!({ "gap": 16 }))],
        json!({ "gap": 48, "align": "end" }),
    );
    let mut kids = vec![rule, row];
    kids.extend(media(c, s.px(220.0)));
    boxed("column", kids, json!({ "gap": 28 }))
}

/// A content slide: the heading, then `items`, then actions and media.
fn content(c: &Content, s: &Scale, items: Option<Value>) -> Value {
    let mut kids = head(c, s, false, false, None);
    kids.extend(items);
    kids.extend(actions(c, false));
    kids.extend(media(c, s.px(220.0)));
    boxed("column", kids, json!({ "gap": 22 }))
}

fn numbered_grid(c: &Content, s: &Scale) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let cards = c
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 1;
            let m = mark(it, n, number_look(s), true).map(|m| badge(m, s.px(48.0), ACCENT));
            let ws = boxed("column", words(it, n, s, false, None), json!({ "gap": 6 }));
            boxed("row", m.into_iter().chain([ws]).collect(), merge(json!({ "gap": 18, "align": "start", "flow": flow(json!("fill"), json!("fill")) }), card_look(CARD, 18.0, s.px(24.0), true)))
        })
        .collect();
    let cols = if c.items.len() >= 2 { 2 } else { 1 };
    Some(boxed("grid", cards, json!({ "columns": vec![json!({ "fr": 1 }); cols], "gap": 20, "align": "stretch" })))
}

fn cards(c: &Content, s: &Scale) -> Option<Value> {
    let cols = match c.items.len() {
        4 => 2,
        n => n.min(3),
    };
    let look = card_look(CARD, 18.0, s.px(26.0), true);
    let mut g = cells(c, s, cols.max(1), false, look, None)?;
    g["gap"] = json!(20);
    Some(g)
}

fn rule(_s: &Scale) -> Value {
    boxed("row", vec![], json!({ "name": "Rule", "fill": SOFT, "opacity": 0.35, "flow": flow(json!("fill"), json!({ "fixed": 1 })) }))
}

fn rows(c: &Content, s: &Scale) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for (i, it) in c.items.iter().enumerate() {
        let n = i + 1;
        if i > 0 {
            out.push(rule(s));
        }
        let m = mark(it, n, Look::new(s.px(26.0), "800", ACCENT, HEADING, 1.1), true).map(|m| fixed_width(m, s.px(56.0)));
        let ws = boxed("column", words(it, n, s, false, None), json!({ "gap": 4 }));
        out.push(boxed("row", m.into_iter().chain([ws]).collect(), json!({ "gap": 20, "align": "start" })));
    }
    Some(boxed("column", out, json!({ "gap": s.px(14.0) })))
}

fn checklist(c: &Content, s: &Scale) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let rows = compact_rows(c, s, false);
    let cols = if c.items.len() >= 4 { 2 } else { 1 };
    Some(boxed("grid", rows, json!({ "columns": vec![json!({ "fr": 1 }); cols], "rowGap": 18, "columnGap": 40, "gap": 18 })))
}

fn bento(c: &Content, s: &Scale) -> Option<Value> {
    let mut g = cells(c, s, 3, false, card_look(CARD, 18.0, s.px(24.0), true), None)?;
    let n = c.items.len();
    if let Some(kids) = g.get_mut("children").and_then(Value::as_array_mut) {
        for (i, k) in kids.iter_mut().enumerate() {
            // The first and fourth tiles are wide, when the row has room.
            if (i == 0 && n >= 2) || (i == 3 && n >= 4) {
                k["colSpan"] = json!(2);
            }
        }
    }
    g["columns"] = json!(vec![json!({ "fr": 1 }); n.clamp(1, 3)]);
    Some(g)
}

fn big_and_small(c: &Content, s: &Scale) -> Option<Value> {
    let (first, rest) = c.items.split_first()?;
    let mut lead_kids: Vec<Value> = mark(first, 1, Look { upper: true, ..eyebrow_look(s) }, false).into_iter().collect();
    if let Some(t) = &first.title {
        lead_kids.push(text(t, "Item 1 title", Look::new(s.px(30.0), "800", PAPER, HEADING, 1.1)));
    }
    for b in &first.body {
        lead_kids.push(text(b, "Item 1 body", Look::new(s.px(17.0), "400", PAPER, BODY, 1.5)));
    }
    let big = boxed("column", lead_kids, merge(json!({ "gap": 10, "justify": "end", "flow": flow(json!("fill"), json!("fill")) }), card_look(INK, 20.0, s.px(34.0), true)));
    let small: Vec<Value> = rest
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 2;
            let mut kids: Vec<Value> = mark(it, n, Look { upper: true, ..eyebrow_look(s) }, false).into_iter().collect();
            kids.extend(words(it, n, s, false, None));
            boxed("column", kids, merge(json!({ "gap": 4 }), card_look(CARD, 16.0, s.px(18.0), false)))
        })
        .collect();
    let mut row = vec![big];
    if !small.is_empty() {
        row.push(boxed("column", small, json!({ "gap": 12 })));
    }
    Some(boxed("row", row, json!({ "gap": 20, "align": "stretch" })))
}

fn steps(c: &Content, s: &Scale) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let cols = c
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 1;
            let m = mark(it, n, number_look(s), true).map(|m| badge(m, s.px(44.0), ACCENT));
            let mut kids: Vec<Value> = m.into_iter().collect();
            kids.extend(words(it, n, s, false, None));
            boxed("column", kids, json!({ "gap": 10 }))
        })
        .collect();
    Some(boxed("row", cols, json!({ "gap": 24, "align": "start" })))
}

fn bands(c: &Content, s: &Scale) -> Option<Value> {
    if c.items.is_empty() {
        return None;
    }
    let rows = c
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let n = i + 1;
            let m = mark(it, n, Look::new(s.px(36.0), "800", ACCENT, HEADING, 1.0), true).map(|m| fixed_width(m, s.px(80.0)));
            let mut kids: Vec<Value> = m.into_iter().collect();
            if let Some(t) = &it.title {
                kids.push(fixed_width(text(t, &format!("Item {n} title"), item_title(s)), s.px(320.0)));
            }
            let body: Vec<Value> = it.body.iter().map(|b| text(b, &format!("Item {n} body"), item_body(s))).collect();
            if !body.is_empty() {
                kids.push(boxed("column", body, json!({ "gap": 4 })));
            }
            boxed("row", kids, merge(json!({ "gap": 28, "align": "baseline" }), card_look(if i % 2 == 0 { CARD } else { PAPER }, 0.0, s.px(16.0), false)))
        })
        .collect();
    Some(boxed("column", rows, json!({ "gap": 0 })))
}

/// The ids in a block tree.
pub(crate) fn ids(v: &Value, out: &mut Vec<String>) {
    if let Some(id) = v.get("id").and_then(Value::as_str) {
        out.push(id.to_owned());
    }
    if let Some(kids) = v.get("children").and_then(Value::as_array) {
        kids.iter().for_each(|k| ids(k, out));
    }
}

pub(crate) fn build(slide: &Slide, c: &Content, design: &Design, stage: StageSize) -> Result<Slide, Refusal> {
    let (w, h) = (f64::from(stage.width), f64::from(stage.height));
    let s = Scale { k: (h / 720.0).clamp(0.5, 2.0), many: c.items.len() > 6 };
    let main = match design.id {
        "split" => split(c, &s, false),
        "reverse" => split(c, &s, true),
        "center" => centre(c, &s),
        "minimal" => minimal(c, &s),
        "card" => colour_card(c, &s),
        "panel" => panel(c, &s),
        "strip" => strip(c, &s),
        "editorial" => editorial(c, &s),
        "grid" => content(c, &s, numbered_grid(c, &s)),
        "cards" => content(c, &s, cards(c, &s)),
        "list" => content(c, &s, rows(c, &s)),
        "check" => content(c, &s, checklist(c, &s)),
        "bento" => content(c, &s, bento(c, &s)),
        "big" => content(c, &s, big_and_small(c, &s)),
        "steps" => content(c, &s, steps(c, &s)),
        "bands" => content(c, &s, bands(c, &s)),
        _ => return Err(Refusal::UnknownDesign),
    };
    // Title slides sit in the middle of the page; content starts at the top.
    let main = merge(main, json!({ "name": "Body", "flow": flow(json!("fill"), json!("fill")), "justify": if design.family == crate::Family::Title { "center" } else { "start" } }));
    let mut page_kids = vec![main];
    if let Some(f) = &c.footer {
        page_kids.push(text(f, "Footer", Look { upper: true, spacing: 1.5, ..Look::new(s.px(12.0), "600", SOFT, BODY, 1.4) }));
    }
    let mut page = boxed(
        "column",
        page_kids,
        json!({
            "name": format!("{DESIGN_PREFIX}{}", design.id),
            "position": { "x": 0, "y": 0 }, "size": { "width": w, "height": h },
            "paddingSides": pad(s.px(56.0), s.px(80.0), s.px(36.0), s.px(80.0)),
            "gap": 20, "justify": "space-between"
        }),
    );
    page.as_object_mut().expect("object").remove("flow");
    // A design paints its own page, so its text reads whatever the slide's
    // background was.
    page["fill"] = json!(if design.id == "panel" { INK } else { PAPER });

    let mut v = serde_json::to_value(slide).map_err(|_| Refusal::NoContent)?;
    let mut blocks = vec![page];
    blocks.extend(c.kept.iter().cloned());
    let mut present = Vec::new();
    blocks.iter().for_each(|b| ids(b, &mut present));
    v["blocks"] = json!(blocks);
    // Animations of decoration that is gone go with it.
    if let Some(entries) = v.pointer_mut("/timeline/entries").and_then(Value::as_array_mut) {
        entries.retain(|e| e.get("objectId").and_then(Value::as_str).is_some_and(|id| present.iter().any(|p| p == id)));
    }
    serde_json::from_value(v).map_err(|_| Refusal::NoContent)
}
