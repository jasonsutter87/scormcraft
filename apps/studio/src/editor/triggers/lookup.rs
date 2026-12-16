//! Names for the things a trigger points at. A trigger stores ids; the
//! editor shows what they currently resolve to on the open slide, so a
//! reference to something deleted can be told apart from one that is fine.

use scormcraft_core::schema::{Block, Course, ScalarValue, Slide, SlideKind, Variable};
use scormcraft_core::Id;

/// The course and slide a trigger is read against.
#[derive(Clone, Copy)]
pub struct Lookup<'a> {
    pub course: &'a Course,
    pub slide: &'a Slide,
}

impl<'a> Lookup<'a> {
    pub fn new(course: &'a Course, slide: &'a Slide) -> Self {
        Self { course, slide }
    }

    pub fn block(&self, id: &Id) -> Option<&'a Block> {
        self.slide.all_blocks().into_iter().find(|b| b.id() == id)
    }

    /// The block's name, or its kind and place among blocks of that kind
    /// ("Button 2"), counted in slide order.
    pub fn block_label(&self, id: &Id) -> Option<String> {
        let blocks = self.slide.all_blocks();
        let block = blocks.iter().find(|b| b.id() == id)?;
        Some(label_of(&blocks, block))
    }

    /// Every block on the slide with its label, in slide order.
    pub fn block_labels(&self) -> Vec<(Id, String)> {
        let blocks = self.slide.all_blocks();
        blocks.iter().map(|b| (b.id().clone(), label_of(&blocks, b))).collect()
    }

    pub fn layer_name(&self, id: &Id) -> Option<&'a str> {
        self.slide.base.layers.iter().find(|l| &l.id == id).map(|l| l.name.as_str())
    }

    pub fn slide_name(&self, id: &Id) -> Option<&'a str> {
        self.course.find_slide(id).map(|s| s.base.name.as_str())
    }

    pub fn scene_name(&self, id: &Id) -> Option<&'a str> {
        self.course.scenes.iter().find(|s| &s.id == id).map(|s| s.name.as_str())
    }

    pub fn variable(&self, id: &Id) -> Option<&'a Variable> {
        self.course.variables.iter().find(|v| &v.id == id)
    }

    /// A cue point's label, or its time ("2.5 s") when it has none.
    /// A motion path as it reads in a sentence: its object and its shape.
    pub fn path_label(&self, id: &Id) -> Option<String> {
        self.paths().into_iter().find(|(p, _)| p == id).map(|(_, label)| label)
    }

    /// The motion paths on the slide, with labels.
    pub fn paths(&self) -> Vec<(Id, String)> {
        let mut out = Vec::new();
        for b in self.slide.all_blocks() {
            let name = b.base.name.clone().unwrap_or_else(|| crate::editor::inspector::type_label(b.kind.type_name()));
            for m in &b.base.motion_paths {
                out.push((m.id.clone(), crate::trf!("{name} path ({shape})", name = name, shape = crate::editor::effects::path_name(m.kind).to_lowercase())));
            }
        }
        out
    }

    pub fn cue_label(&self, id: &Id) -> Option<String> {
        let own = self.slide.base.timeline.iter();
        let layers = self.slide.base.layers.iter().filter_map(|l| l.timeline.as_ref());
        own.chain(layers).flat_map(|t| &t.cue_points).find(|c| &c.id == id).map(|c| match c.label.as_deref() {
            Some(l) if !l.trim().is_empty() => l.to_owned(),
            _ => seconds(c.time),
        })
    }

    /// The question on a quiz slide, named by its place on the slide.
    pub fn question_id(&self) -> Option<&'a Id> {
        match &self.slide.kind {
            SlideKind::Quiz { question } => Some(&question.base.id),
            _ => None,
        }
    }
}

fn label_of(all: &[&Block], block: &Block) -> String {
    if let Some(name) = block.base.name.as_deref().filter(|n| !n.trim().is_empty()) {
        return name.to_owned();
    }
    let kind = block.kind.type_name();
    let same: Vec<_> = all.iter().filter(|b| b.kind.type_name() == kind).collect();
    let n = same.iter().position(|b| b.id() == block.id()).map_or(1, |i| i + 1);
    format!("{} {n}", capitalise(&kind.replace('-', " ")))
}

fn capitalise(s: &str) -> String {
    let mut cs = s.chars();
    cs.next().map(|c| c.to_uppercase().chain(cs).collect()).unwrap_or_default()
}

/// Milliseconds as seconds, trimmed ("2.5 s", "3 s").
pub fn seconds(ms: f64) -> String {
    format!("{} s", number(ms / 1000.0))
}

/// A number without a trailing ".0".
pub fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{:.4}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// A value as it reads in a sentence.
pub fn value_text(v: &ScalarValue) -> String {
    match v {
        ScalarValue::Bool(b) => b.to_string(),
        ScalarValue::Number(n) => number(*n),
        ScalarValue::String(s) => format!("“{s}”"),
    }
}


/// A small course for the module tests: two slides, a layer, two
/// variables and three blocks on the first slide.
#[cfg(test)]
pub(crate) mod fixture {
    use scormcraft_core::schema::Course;
    use scormcraft_core::Validate;
    use scormcraft_core::Id;
    use serde_json::json;

    pub fn id(n: u32) -> Id {
        Id::try_from(format!("{n:08x}-0000-4000-8000-000000000000")).expect("valid id")
    }

    fn block(n: u32, kind: &str, name: Option<&str>) -> serde_json::Value {
        let mut b = json!({ "id": id(n), "type": kind, "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 } });
        if kind == "button" {
            b["label"] = json!({ "en": "Go" });
        }
        if kind == "text" {
            b["content"] = json!({ "en": "Hi" });
        }
        if let Some(n) = name {
            b["name"] = json!(n);
        }
        b
    }

    /// Slide 3 "Welcome": button 4 "Start", text 8, button 9, layer 5
    /// "Popup", variables 50 `score` (number) and 51 `done` (boolean).
    /// Slide 7 "Done" in scene 2 "Intro".
    pub fn course() -> Course {
        let v = json!({
            "id": id(1),
            "metadata": { "title": { "en": "Safety 101" } },
            "variables": [
                { "id": id(50), "name": "score", "type": "number", "defaultValue": 0 },
                { "id": id(51), "name": "done", "type": "boolean", "defaultValue": false }
            ],
            "scenes": [{
                "id": id(2), "name": "Intro",
                "slides": [
                    {
                        "id": id(3), "name": "Welcome", "type": "content",
                        "blocks": [block(4, "button", Some("Start")), block(8, "text", None), block(9, "button", None)],
                        "layers": [{ "id": id(5), "name": "Popup" }]
                    },
                    { "id": id(7), "name": "Done", "type": "results" }
                ]
            }]
        });
        let c: Course = serde_json::from_value(v).expect("fixture parses");
        c.check().expect("fixture is valid");
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_drop_trailing_zeros() {
        assert_eq!(number(80.0), "80");
        assert_eq!(number(2.5), "2.5");
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(-4.0), "-4");
    }

    #[test]
    fn seconds_read_naturally() {
        assert_eq!(seconds(2500.0), "2.5 s");
        assert_eq!(seconds(3000.0), "3 s");
    }

    #[test]
    fn values_read_by_type() {
        assert_eq!(value_text(&ScalarValue::Bool(true)), "true");
        assert_eq!(value_text(&ScalarValue::Number(80.0)), "80");
        assert_eq!(value_text(&ScalarValue::String("hi".into())), "“hi”");
    }

    #[test]
    fn blocks_are_named_or_numbered_by_kind() {
        use fixture::{course, id};
        let c = course();
        let slide = c.find_slide(&id(3)).unwrap();
        let l = Lookup::new(&c, slide);
        assert_eq!(l.block_label(&id(4)).as_deref(), Some("Start"));
        assert_eq!(l.block_label(&id(8)).as_deref(), Some("Text 1"));
        // Numbering counts every button, named or not.
        assert_eq!(l.block_label(&id(9)).as_deref(), Some("Button 2"));
        assert_eq!(l.block_label(&id(99)), None);
        assert_eq!(l.layer_name(&id(5)), Some("Popup"));
        assert_eq!(l.slide_name(&id(7)), Some("Done"));
        assert_eq!(l.scene_name(&id(2)), Some("Intro"));
        assert_eq!(l.variable(&id(50)).map(|v| v.name.as_str()), Some("score"));
    }

    #[test]
    fn capitalise_handles_empty_and_words() {
        assert_eq!(capitalise(""), "");
        assert_eq!(capitalise("scroll panel"), "Scroll panel");
    }
}
