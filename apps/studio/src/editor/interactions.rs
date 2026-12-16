//! Ready-made interactions: a reveal, a button bar and a carousel, each a
//! slide of its own. They are made of ordinary buttons, texts, layers,
//! states and triggers, so every part is edited like anything else on a slide.

use scormcraft_core::schema::{Slide, StageSize};
use scormcraft_core::Id;
use scormcraft_i18n::{lookup_player, Lang};
use serde_json::{json, Value};

/// Space round the slide's edge, and between what is on it.
const MARGIN: f64 = 80.0;
const GAP: f64 = 24.0;
const TITLE_Y: f64 = 48.0;
const TITLE_H: f64 = 70.0;
const BUTTON_H: f64 = 56.0;

/// How many topics each starts with.
const CARDS: usize = 3;
const PANELS: usize = 4;

/// The interactions a menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interaction {
    /// Cards that open when their heading is clicked, one at a time.
    RevealOne,
    /// The same, with as many open as the learner likes.
    RevealMany,
    /// A row of buttons, each with its own panel under it.
    ButtonBar,
    /// Panels the learner steps through with Back and Next.
    Carousel,
}

/// Where a block goes: left, top, width and height.
type Place = (f64, f64, f64, f64);

/// Makes blocks, in the course's language, on a stage of its size.
struct Maker<'a> {
    locale: &'a str,
    width: f64,
    height: f64,
}

impl Maker<'_> {
    fn block(&self, name: &str, (x, y, w, h): Place, kind: Value) -> Value {
        let mut b = json!({ "id": Id::new(), "name": name, "position": { "x": x.round(), "y": y.round() }, "size": { "width": w.round(), "height": h.round() } });
        b.as_object_mut().expect("an object").extend(kind.as_object().expect("an object").clone());
        b
    }

    fn text(&self, name: &str, html: &str, size: f64, bold: bool, place: Place) -> Value {
        let (weight, font) = if bold { ("700", "var(--pd-font-heading)") } else { ("400", "var(--pd-font-body)") };
        self.block(name, place, json!({ "type": "text", "content": { (self.locale): html }, "style": { "fontFamily": font, "fontSize": size, "fontWeight": weight, "color": "var(--pd-text)" } }))
    }

    fn title(&self, text: &str) -> Value {
        self.text("Title", &format!("<p>{text}</p>"), 36.0, true, (MARGIN, TITLE_Y, self.width - 2.0 * MARGIN, TITLE_H))
    }

    fn panel(&self, name: &str, place: Place) -> Value {
        self.block(name, place, json!({ "type": "shape", "shape": "rectangle", "fill": "var(--pd-surface)", "border": { "width": 1, "color": "var(--pd-text-light)", "radius": 12 } }))
    }

    /// A button that shows whether it is the chosen one. The two looks are the
    /// text's and the slide's colours, which every theme keeps apart.
    fn choice(&self, label: &str, place: Place) -> Value {
        self.block(label, place, json!({
            "type": "button",
            "label": { (self.locale): label },
            "style": { "fontFamily": "var(--pd-font-body)", "fontSize": 18, "fontWeight": "700", "color": "var(--pd-text)", "textAlign": "center", "verticalAlign": "center" },
            "fill": "var(--pd-background)",
            "border": { "width": 2, "color": "var(--pd-text)", "radius": 8 },
            "states": [{ "name": "selected", "overrides": { "fill": "var(--pd-text)", "textColor": "var(--pd-background)" } }],
        }))
    }
}

/// The lefts and width of `n` columns across the slide.
fn columns(width: f64, n: usize) -> (Vec<f64>, f64) {
    let w = (width - 2.0 * MARGIN - (n - 1) as f64 * GAP) / n as f64;
    ((0..n).map(|i| MARGIN + i as f64 * (w + GAP)).collect(), w)
}

fn set_state(block: &Value, state: &str) -> Value {
    json!({ "type": "setState", "targetId": block["id"], "state": state })
}

fn on_click(name: String, block: &Value, conditions: Vec<Value>, actions: Vec<Value>) -> Value {
    json!({ "id": Id::with_prefix("trigger"), "name": name, "event": { "type": "click", "targetId": block["id"] }, "stateConditions": conditions, "actions": actions })
}

fn slide_of(name: &str, blocks: Vec<Value>, layers: Vec<Value>, triggers: Vec<Value>) -> Slide {
    serde_json::from_value(json!({ "id": Id::new(), "name": name, "type": "content", "blocks": blocks, "layers": layers, "triggers": triggers })).expect("a valid slide")
}

/// A slide with `what` on it, in the course's language and colours.
pub fn slide(what: Interaction, name: &str, locale: &str, stage: StageSize) -> Slide {
    let m = Maker { locale, width: f64::from(stage.width), height: f64::from(stage.height) };
    match what {
        Interaction::RevealOne => reveal(&m, name, true),
        Interaction::RevealMany => reveal(&m, name, false),
        Interaction::ButtonBar => button_bar(&m, name),
        Interaction::Carousel => carousel(&m, name),
    }
}

/// Cards with a heading to click and a text that waits hidden under it.
fn reveal(m: &Maker, name: &str, one: bool) -> Slide {
    let (lefts, w) = columns(m.width, CARDS);
    let (y, pad) = (TITLE_Y + TITLE_H + GAP, 16.0);
    let h = m.height - y - MARGIN;
    let mut blocks = vec![m.title("Click each card to find out more")];
    let cards: Vec<(Value, Value)> = lefts
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let n = i + 1;
            blocks.push(m.panel(&format!("Card {n}"), (x, y, w, h)));
            let heading = m.choice(&format!("Topic {n}"), (x + pad, y + pad, w - 2.0 * pad, BUTTON_H));
            let top = y + pad + BUTTON_H + pad;
            let mut text = m.text(&format!("Topic {n} text"), "<p>Add what this card reveals.</p>", 20.0, false, (x + pad, top, w - 2.0 * pad, y + h - pad - top));
            text["states"] = json!([{ "name": "hidden" }]);
            text["initialState"] = json!("hidden");
            (heading, text)
        })
        .collect();
    let mut triggers = Vec::new();
    for (i, (heading, text)) in cards.iter().enumerate() {
        let n = i + 1;
        // The click has already turned the heading on or off; its text follows.
        let is_on = |negate: bool| vec![json!({ "targetId": heading["id"], "state": "selected", "negate": negate })];
        let mut open = vec![set_state(text, "normal")];
        if one {
            for (j, (other, hidden)) in cards.iter().enumerate() {
                if j != i {
                    open.extend([set_state(other, "normal"), set_state(hidden, "hidden")]);
                }
            }
        }
        triggers.push(on_click(format!("Open card {n}"), heading, is_on(false), open));
        triggers.push(on_click(format!("Close card {n}"), heading, is_on(true), vec![set_state(text, "hidden")]));
    }
    blocks.extend(cards.into_iter().flat_map(|(heading, text)| [heading, text]));
    slide_of(name, blocks, vec![], triggers)
}

/// A row of buttons; a layer under the row for each. The layers stop short of
/// the row, so its buttons can always be clicked.
fn button_bar(m: &Maker, name: &str) -> Slide {
    let (lefts, w) = columns(m.width, PANELS);
    let row = TITLE_Y + TITLE_H + GAP;
    let y = row + BUTTON_H + GAP;
    let (h, pad) = (m.height - y - MARGIN, 32.0);
    let mut buttons: Vec<Value> = lefts.iter().enumerate().map(|(i, &x)| m.choice(&format!("Topic {}", i + 1), (x, row, w, BUTTON_H))).collect();
    let inner = m.width - 2.0 * (MARGIN + pad);
    let layers: Vec<Value> = (1..=PANELS)
        .map(|n| {
            json!({
                "id": Id::with_prefix("layer"),
                "name": format!("Topic {n}"),
                "visible": n == 1,
                "hideOtherLayers": true,
                "widthPct": 100,
                "heightPct": (m.height - y + GAP / 2.0) / m.height * 100.0,
                "anchor": "bottom-left",
                "blocks": [
                    m.panel(&format!("Panel {n}"), (MARGIN, y, m.width - 2.0 * MARGIN, h)),
                    m.text(&format!("Heading {n}"), &format!("<p>Topic {n}</p>"), 28.0, true, (MARGIN + pad, y + pad, inner, 48.0)),
                    m.text(&format!("Text {n}"), "<p>Add what this button shows.</p>", 20.0, false, (MARGIN + pad, y + pad + 60.0, inner, h - 2.0 * pad - 60.0)),
                ],
            })
        })
        .collect();
    // A click turns a chosen button off again, so its own trigger turns it on.
    let triggers = (0..PANELS)
        .map(|i| {
            let mut actions = vec![json!({ "type": "showLayer", "layerId": layers[i]["id"] })];
            actions.extend(buttons.iter().enumerate().map(|(j, b)| set_state(b, if j == i { "selected" } else { "normal" })));
            on_click(format!("Show topic {}", i + 1), &buttons[i], vec![], actions)
        })
        .collect();
    buttons[0]["initialState"] = json!("selected");
    let mut blocks = vec![m.title("Click each button to find out more")];
    blocks.extend(buttons);
    slide_of(name, blocks, layers, triggers)
}

/// Panels that are layers, each with its own Back and Next: showing a layer
/// takes the keyboard to it, so the next button is always at hand.
fn carousel(m: &Maker, name: &str) -> Slide {
    let lang = Lang::nearest(m.locale).unwrap_or(Lang::En);
    let y = TITLE_Y + TITLE_H + GAP;
    let (h, pad, button_w) = (m.height - y - MARGIN, 32.0, 140.0);
    let inner = m.width - 2.0 * (MARGIN + pad);
    let foot = y + h - pad - BUTTON_H;
    let ids: Vec<Id> = (0..PANELS).map(|_| Id::with_prefix("layer")).collect();
    let mut triggers = Vec::new();
    let mut layers = Vec::new();
    for i in 0..PANELS {
        let n = i + 1;
        let count = lookup_player(lang, "{n} of {total}").replace("{n}", &n.to_string()).replace("{total}", &PANELS.to_string());
        let mut counter = m.text(&format!("Counter {n}"), &format!("<p>{count}</p>"), 18.0, false, (MARGIN + pad + button_w, foot + 14.0, inner - 2.0 * button_w, 30.0));
        counter["style"]["textAlign"] = json!("center");
        let mut blocks = vec![
            m.panel(&format!("Panel {n}"), (MARGIN, y, m.width - 2.0 * MARGIN, h)),
            m.text(&format!("Heading {n}"), &format!("<p>Step {n}</p>"), 28.0, true, (MARGIN + pad, y + pad, inner, 48.0)),
            m.text(&format!("Text {n}"), "<p>Add what this step says.</p>", 20.0, false, (MARGIN + pad, y + pad + 60.0, inner, foot - GAP - (y + pad + 60.0))),
            counter,
        ];
        let mut step = |label: &'static str, x: f64, to: usize| {
            let mut b = m.choice(lookup_player(lang, label), (x, foot, button_w, BUTTON_H));
            b.as_object_mut().expect("an object").remove("states");
            triggers.push(on_click(format!("{label} to step {}", to + 1), &b, vec![], vec![json!({ "type": "showLayer", "layerId": ids[to] })]));
            blocks.push(b);
        };
        if i > 0 {
            step("Back", MARGIN + pad, i - 1);
        }
        if n < PANELS {
            step("Next", MARGIN + pad + inner - button_w, n);
        }
        layers.push(json!({ "id": ids[i], "name": format!("Step {n}"), "visible": i == 0, "hideOtherLayers": true, "blocks": blocks }));
    }
    slide_of(name, vec![m.title("Go through the steps")], layers, triggers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::schema::{Block, Course, SlideLayer};
    use scormcraft_core::Validate;
    use scormcraft_player::{Input, Player};

    const ALL: [Interaction; 4] = [Interaction::RevealOne, Interaction::RevealMany, Interaction::ButtonBar, Interaction::Carousel];

    fn course(what: Interaction, locale: &str, width: u32, height: u32) -> Course {
        let mut c = crate::library::blank_course("T", locale);
        c.stage_size = StageSize { width, height };
        c.scenes[0].slides = vec![slide(what, "S", locale, c.stage_size)];
        c
    }

    fn named<'a>(blocks: &'a [Block], name: &str) -> &'a Block {
        blocks.iter().find(|b| b.base.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no {name}"))
    }

    fn layer<'a>(c: &'a Course, name: &str) -> &'a SlideLayer {
        c.scenes[0].slides[0].base.layers.iter().find(|l| l.name == name).unwrap()
    }

    #[test]
    fn each_is_a_valid_slide_that_fits_every_slide_size() {
        for what in ALL {
            for (w, h) in [(1280, 720), (960, 720), (1280, 800)] {
                let c = course(what, "fr", w, h);
                assert!(c.check().is_ok(), "{what:?} {:?}", c.check().err());
                for b in c.scenes[0].slides[0].all_blocks() {
                    let (p, s) = (b.base.position, b.base.size);
                    assert!(p.x >= 0.0 && p.y >= 0.0 && p.x + s.width <= f64::from(w) && p.y + s.height <= f64::from(h) && s.height >= 24.0, "{what:?} {:?}", b.base.name);
                }
            }
        }
    }

    #[test]
    fn a_button_bar_keeps_its_buttons_clear_of_its_layers() {
        for (w, h) in [(1280, 720), (960, 720), (1280, 800)] {
            let c = course(Interaction::ButtonBar, "en", w, h);
            let row = named(&c.scenes[0].slides[0].base.blocks, "Topic 1");
            let covers = layer(&c, "Topic 2").height_pct.unwrap() / 100.0 * f64::from(h);
            assert!(row.base.position.y + row.base.size.height <= f64::from(h) - covers, "{w}x{h}");
        }
    }

    /// Plays the slide, clicking buttons by name.
    struct Play(Course, Player);

    impl Play {
        fn new(what: Interaction) -> Self {
            let c = course(what, "en", 1280, 720);
            let mut p = Player::new(std::sync::Arc::new(c.clone()), 1);
            p.handle(Input::Start);
            Play(c, p)
        }

        fn click(&mut self, name: &str) {
            let id = named(&self.0.scenes[0].slides[0].base.blocks, name).id().clone();
            self.1.handle(Input::Click { block_id: id });
        }

        /// The state of each of the slide's blocks whose name ends so.
        fn states(&self, names: [&str; 3]) -> [String; 3] {
            names.map(|n| self.1.block_state(named(&self.0.scenes[0].slides[0].base.blocks, n)).to_owned())
        }

        fn shown(&self) -> Vec<String> {
            let s = &self.0.scenes[0].slides[0];
            self.1.state().layers.iter().map(|id| s.base.layers.iter().find(|l| &l.id == id).unwrap().name.clone()).collect()
        }
    }

    const HEADINGS: [&str; 3] = ["Topic 1", "Topic 2", "Topic 3"];
    const TEXTS: [&str; 3] = ["Topic 1 text", "Topic 2 text", "Topic 3 text"];

    #[test]
    fn reveal_one_closes_the_card_before() {
        let mut p = Play::new(Interaction::RevealOne);
        assert_eq!(p.states(TEXTS), ["hidden"; 3]);
        p.click("Topic 1");
        assert_eq!((p.states(HEADINGS), p.states(TEXTS)), (["selected", "normal", "normal"].map(String::from), ["normal", "hidden", "hidden"].map(String::from)));
        p.click("Topic 3");
        assert_eq!((p.states(HEADINGS), p.states(TEXTS)), (["normal", "normal", "selected"].map(String::from), ["hidden", "hidden", "normal"].map(String::from)));
        p.click("Topic 3");
        assert_eq!((p.states(HEADINGS), p.states(TEXTS)), (["normal"; 3].map(String::from), ["hidden"; 3].map(String::from)));
    }

    #[test]
    fn reveal_many_leaves_the_others_open() {
        let mut p = Play::new(Interaction::RevealMany);
        p.click("Topic 1");
        p.click("Topic 2");
        assert_eq!(p.states(TEXTS), ["normal", "normal", "hidden"]);
        p.click("Topic 1");
        assert_eq!((p.states(HEADINGS), p.states(TEXTS)), (["normal", "selected", "normal"].map(String::from), ["hidden", "normal", "hidden"].map(String::from)));
    }

    #[test]
    fn a_button_bar_shows_one_panel_and_marks_its_button() {
        let mut p = Play::new(Interaction::ButtonBar);
        assert_eq!((p.shown(), p.states(HEADINGS)), (vec!["Topic 1".to_owned()], ["selected", "normal", "normal"].map(String::from)));
        p.click("Topic 1");
        assert_eq!((p.shown(), p.states(HEADINGS)), (vec!["Topic 1".to_owned()], ["selected", "normal", "normal"].map(String::from)), "the chosen one stays chosen");
        p.click("Topic 3");
        assert_eq!((p.shown(), p.states(HEADINGS)), (vec!["Topic 3".to_owned()], ["normal", "normal", "selected"].map(String::from)));
        p.click("Topic 1");
        assert_eq!((p.shown(), p.states(HEADINGS)), (vec!["Topic 1".to_owned()], ["selected", "normal", "normal"].map(String::from)));
    }

    #[test]
    fn a_carousel_steps_both_ways_and_stops_at_its_ends() {
        let mut p = Play::new(Interaction::Carousel);
        let mut press = |panel: &str, button: &str| {
            let id = named(&layer(&p.0, panel).blocks, button).id().clone();
            p.1.handle(Input::Click { block_id: id });
            p.shown()
        };
        assert_eq!(press("Step 1", "Next"), ["Step 2"]);
        assert_eq!(press("Step 2", "Next"), ["Step 3"]);
        assert_eq!(press("Step 3", "Back"), ["Step 2"]);
        let has = |panel: &str, button: &str| layer(&p.0, panel).blocks.iter().any(|b| b.base.name.as_deref() == Some(button));
        assert!(!has("Step 1", "Back") && !has("Step 4", "Next"));
    }

    #[test]
    fn a_carousel_speaks_the_courses_language() {
        let c = course(Interaction::Carousel, "es", 1280, 720);
        let json = serde_json::to_string(layer(&c, "Step 2")).unwrap();
        assert!(json.contains("Siguiente") && json.contains("Atrás") && json.contains("2 de 4"), "{json}");
    }
}
