//! The data side of object states. A state is a name plus a sparse set of
//! property overrides and optional enter/exit animations; "normal" is the
//! block as styled, never stored. Renaming or removing a state also fixes
//! the "change state" triggers that point at it, because the course
//! doesn't validate with a trigger naming a state its block lacks.

use scormcraft_core::schema::STATE_EXTRAS;
use scormcraft_core::schema::{
    Block, BlockKind, ObjectState, Slide, Trigger, TriggerAction, TriggerEvent, BUILTIN_STATES,
};
use serde_json::{json, Value};

use crate::i18n::{mark, tr};
use crate::trf;

/// A block can have at most this many states (`BlockBase` validation).
pub const MAX_STATES: usize = 50;
/// Longest state name the editor accepts, so it stays usable as a CSS class.
pub const MAX_STATE_NAME: usize = 50;
/// The state every block starts in, which is the block itself.
pub const NORMAL: &str = "normal";

/// States offered as one-click starters: the name and its label. "down" is
/// not one the player knows; it is a custom state like any other, changed
/// to by a trigger.
pub const PRESETS: [(&str, &str); 5] =
    [
        ("hover", mark("Hover")),
        ("down", mark("Down")),
        ("selected", mark("Selected")),
        ("visited", mark("Visited")),
        ("disabled", mark("Disabled")),
    ];

/// Built-in states the player treats specially (hidden blocks, drop results).
pub fn is_builtin(name: &str) -> bool {
    BUILTIN_STATES.contains(&name)
}

/// Entrance and exit animations for a state, as the schema stores them.
pub const ANIMATIONS: [(&str, &str); 20] = [
    ("fadeIn", mark("Fade in")),
    ("fadeOut", mark("Fade out")),
    ("slideLeft", mark("Slide left")),
    ("slideRight", mark("Slide right")),
    ("slideUp", mark("Slide up")),
    ("slideDown", mark("Slide down")),
    ("zoomIn", mark("Zoom in")),
    ("zoomOut", mark("Zoom out")),
    ("bounceIn", mark("Bounce in")),
    ("bounceOut", mark("Bounce out")),
    ("pulse", mark("Pulse")),
    ("shake", mark("Shake")),
    ("spin", mark("Spin")),
    ("flip", mark("Flip")),
    ("typewriter", mark("Typewriter")),
    ("wipe", mark("Wipe")),
    ("blur", mark("Blur")),
    ("grow", mark("Grow")),
    ("shrink", mark("Shrink")),
    ("float", mark("Float")),
];

/// How an override is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Color,
    /// A 0 to 1 value shown as a percentage.
    Fraction,
    Number,
    Text,
    /// A picture the state is drawn with (from an import): shown, and can be
    /// switched off, but not chosen here.
    Picture,
    /// Objects the state draws over this one (from an import), likewise.
    Extras,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverrideField {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
}

const fn field(key: &'static str, label: &'static str, kind: FieldKind) -> OverrideField {
    OverrideField { key, label, kind }
}

/// What a state can change on `block`. The keys are the block's own
/// property names, so a renderer can apply them directly.
pub fn fields_for(block: &Block) -> Vec<OverrideField> {
    use FieldKind::*;
    let mut out = vec![field("fill", mark("Fill"), Color), field("opacity", mark("Opacity"), Fraction)];
    match &block.kind {
        BlockKind::Text { .. } => {
            out.push(field("textColor", mark("Text colour"), Color));
            out.push(field("text", mark("Text (HTML)"), Text));
        }
        BlockKind::Button { .. } => {
            out.push(field("textColor", mark("Text colour"), Color));
            out.push(field("label", mark("Label"), Text));
        }
        _ => {}
    }
    out.extend([
        field("borderColor", mark("Border colour"), Color),
        field("borderWidth", mark("Border width"), Number),
        field("x", mark("X"), Number),
        field("y", mark("Y"), Number),
        field("width", mark("Width"), Number),
        field("height", mark("Height"), Number),
        field("altText", mark("Screen reader text"), Text),
    ]);
    out
}

/// What `state` can change on `block`: [`fields_for`], and the picture the
/// state is drawn with and the objects it adds when it has them.
pub fn fields_for_state(block: &Block, state: &ObjectState) -> Vec<OverrideField> {
    let mut out = fields_for(block);
    let has = |key: &str| state.overrides.as_ref().is_some_and(|o| o.contains_key(key));
    for key in ["src", "background"] {
        if has(key) {
            out.insert(0, field(key, mark("Picture"), FieldKind::Picture));
        }
    }
    if has(STATE_EXTRAS) {
        out.insert(0, field(STATE_EXTRAS, mark("Added objects"), FieldKind::Extras));
    }
    out
}

/// The value an override starts at when switched on: what the block has now.
pub fn seed_value(block: &Block, key: &str, locale: &str) -> Value {
    let b = &block.base;
    match key {
        "fill" => json!(b.fill.clone().or_else(|| block.kind.default_fill()).map_or("#cccccc".to_owned(), |c| c.to_string())),
        "opacity" => json!(b.opacity),
        "x" => json!(b.position.x),
        "y" => json!(b.position.y),
        "width" => json!(b.size.width),
        "height" => json!(b.size.height),
        "borderColor" => json!(b.border.as_ref().map_or("#000000".to_owned(), |x| x.color.to_string())),
        "borderWidth" => json!(b.border.as_ref().map_or(1.0, |x| x.width)),
        "textColor" => match &block.kind {
            BlockKind::Text { style, .. } => json!(style.color.to_string()),
            BlockKind::Button { style, .. } => json!(style.as_ref().map_or("#ffffff".to_owned(), |s| s.color.to_string())),
            _ => json!("#000000"),
        },
        "label" => match &block.kind {
            BlockKind::Button { label, .. } => json!(label.get(locale).unwrap_or_default()),
            _ => json!(""),
        },
        "text" => match &block.kind {
            BlockKind::Text { content, .. } => json!(content.get(locale).unwrap_or_default()),
            _ => json!(""),
        },
        "altText" => json!(block.base.a11y.as_ref().and_then(|a| a.alt_text.as_ref()).and_then(|t| t.get(locale)).unwrap_or_default()),
        _ => Value::Null,
    }
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// What an author typed, made safe as a state name: lower case, spaces
/// become hyphens, anything but letters, digits, hyphens and underscores
/// is dropped.
pub fn normalise_name(raw: &str) -> String {
    let s: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    s.trim_matches('-').to_owned()
}

/// Why `name` can't be a new state of `block`, if it can't.
pub fn check_new_name(block: &Block, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr("Give the state a name.").into());
    }
    if name.chars().count() > MAX_STATE_NAME {
        return Err(trf!("Use at most {max} characters.", max = MAX_STATE_NAME));
    }
    if name == NORMAL {
        return Err(tr("“normal” is the object as it is styled above.").into());
    }
    if block.base.states.iter().any(|s| s.name == name) {
        return Err(trf!("This object already has a “{name}” state.", name = name));
    }
    if block.base.states.len() >= MAX_STATES {
        return Err(trf!("An object can have at most {max} states.", max = MAX_STATES));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Editing
// ---------------------------------------------------------------------------

pub fn add_state(block: &mut Block, name: &str) {
    block.base.states.push(ObjectState { name: name.to_owned(), overrides: None, enter_animation: None, exit_animation: None });
}

/// Remove a state; a block that started in it starts in normal instead.
pub fn remove_state(block: &mut Block, name: &str) {
    block.base.states.retain(|s| s.name != name);
    if block.base.initial_state == name {
        block.base.initial_state = NORMAL.to_owned();
    }
}

/// Rename a custom state, keeping its overrides.
pub fn rename_state(block: &mut Block, old: &str, new: &str) {
    if let Some(s) = block.base.states.iter_mut().find(|s| s.name == old) {
        s.name = new.to_owned();
    }
    if block.base.initial_state == old {
        block.base.initial_state = new.to_owned();
    }
}

/// Switch override `key` on `state` to `value`, or off with `None`.
pub fn set_override(block: &mut Block, state: &str, key: &str, value: Option<Value>) {
    let Some(s) = block.base.states.iter_mut().find(|s| s.name == state) else { return };
    match value {
        Some(v) => {
            s.overrides.get_or_insert_with(Default::default).insert(key.to_owned(), v);
        }
        None => {
            if let Some(o) = &mut s.overrides {
                o.remove(key);
                if o.is_empty() {
                    s.overrides = None;
                }
            }
        }
    }
}

pub fn set_animation(block: &mut Block, state: &str, entering: bool, name: Option<String>) {
    if let Some(s) = block.base.states.iter_mut().find(|s| s.name == state) {
        *(if entering { &mut s.enter_animation } else { &mut s.exit_animation }) = name;
    }
}

/// How many triggers on `slide` change `block` to `state`.
pub fn trigger_uses(slide: &Slide, block: &scormcraft_core::Id, state: &str) -> usize {
    slide.base.triggers.iter().filter(|t| t.actions.iter().any(|a| targets(a, block, state))).count()
}

fn targets(a: &TriggerAction, block: &scormcraft_core::Id, state: &str) -> bool {
    matches!(a, TriggerAction::SetState { target_id, state: s } if target_id == block && s == state)
}

/// Whether `t` runs when `block` changes to `state`, or only while it is in it.
fn tests(t: &Trigger, block: &scormcraft_core::Id, state: &str) -> bool {
    matches!(&t.event, TriggerEvent::StateChange { target_id, state: Some(s) } if target_id == block && s == state)
        || t.state_conditions.iter().any(|c| &c.target_id == block && c.state == state)
}

/// The slide with its "change state" actions for `block`'s `old` state
/// pointed at `new`, or dropped when `new` is `None`; a trigger left with
/// no action goes too. Events and conditions on the state follow a rename;
/// on a removal they stay, and the Triggers pane says the state is missing
/// (dropping the condition would make the trigger always run). `None` when
/// nothing referred to it.
pub fn retarget_triggers(slide: &Slide, block: &scormcraft_core::Id, old: &str, new: Option<&str>) -> Option<Slide> {
    if trigger_uses(slide, block, old) == 0 && !slide.base.triggers.iter().any(|t| tests(t, block, old)) {
        return None;
    }
    let mut s = slide.clone();
    s.base.triggers.retain_mut(|t| {
        match new {
            Some(n) => {
                if let TriggerEvent::StateChange { target_id, state: Some(state) } = &mut t.event {
                    if target_id == block && state == old {
                        *state = n.to_owned();
                    }
                }
                for c in t.state_conditions.iter_mut().filter(|c| &c.target_id == block && c.state == old) {
                    c.state = n.to_owned();
                }
                for a in &mut t.actions {
                    if let TriggerAction::SetState { target_id, state } = a {
                        if target_id == block && state == old {
                            *state = n.to_owned();
                        }
                    }
                }
            }
            None => t.actions.retain(|a| !targets(a, block, old)),
        }
        !t.actions.is_empty()
    });
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::triggers::fixture::{course, id};
    use scormcraft_core::schema::{Trigger, TriggerEvent};
    use scormcraft_core::Validate;

    fn button() -> Block {
        course().find_slide(&id(3)).unwrap().base.blocks[0].clone()
    }

    #[test]
    fn a_state_can_override_the_screen_reader_text() {
        let b = button();
        assert!(fields_for(&b).iter().any(|f| f.key == "altText" && f.kind == FieldKind::Text));
        // With no base alt text, the override seeds empty.
        assert_eq!(seed_value(&b, "altText", "en"), serde_json::json!(""));
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(normalise_name("  My Glow! "), "my-glow");
        assert_eq!(normalise_name("--x--"), "x");
        assert_eq!(normalise_name("Pressed_2"), "pressed_2");
        assert_eq!(normalise_name("???"), "");
    }

    #[test]
    fn new_names_are_checked() {
        let mut b = button();
        assert!(check_new_name(&b, "hover").is_ok());
        assert!(check_new_name(&b, "").is_err());
        assert!(check_new_name(&b, "normal").unwrap_err().contains("normal"));
        assert!(check_new_name(&b, &"a".repeat(51)).is_err());
        add_state(&mut b, "hover");
        assert!(check_new_name(&b, "hover").unwrap_err().contains("already"));
    }

    #[test]
    fn presets_are_valid_names() {
        let b = button();
        for (name, _) in PRESETS {
            assert_eq!(normalise_name(name), name);
            assert!(check_new_name(&b, name).is_ok());
        }
    }

    #[test]
    fn animations_are_names_the_schema_knows() {
        for (key, _) in ANIMATIONS {
            let parsed: Result<scormcraft_core::schema::AnimationType, _> = serde_json::from_value(json!(key));
            assert!(parsed.is_ok(), "{key}");
        }
    }

    #[test]
    fn overrides_switch_on_and_off() {
        let mut b = button();
        add_state(&mut b, "hover");
        set_override(&mut b, "hover", "fill", Some(json!("#ff0000")));
        set_override(&mut b, "hover", "opacity", Some(json!(0.5)));
        assert_eq!(b.base.states[0].overrides.as_ref().unwrap().len(), 2);
        set_override(&mut b, "hover", "fill", None);
        set_override(&mut b, "hover", "opacity", None);
        assert!(b.base.states[0].overrides.is_none());
        // Unknown states are ignored.
        set_override(&mut b, "nope", "fill", Some(json!("#fff")));
        assert!(b.base.states[0].overrides.is_none());
    }

    #[test]
    fn removing_the_starting_state_falls_back_to_normal() {
        let mut b = button();
        add_state(&mut b, "glow");
        b.base.initial_state = "glow".into();
        rename_state(&mut b, "glow", "shine");
        assert_eq!((b.base.states[0].name.as_str(), b.base.initial_state.as_str()), ("shine", "shine"));
        remove_state(&mut b, "shine");
        assert!(b.base.states.is_empty());
        assert_eq!(b.base.initial_state, "normal");
    }

    #[test]
    fn fields_depend_on_the_block() {
        let c = course();
        let slide = c.find_slide(&id(3)).unwrap();
        let keys = |b: &Block| fields_for(b).iter().map(|f| f.key).collect::<Vec<_>>();
        assert!(keys(&slide.base.blocks[0]).contains(&"label"));
        assert!(keys(&slide.base.blocks[1]).contains(&"text"));
        assert!(!keys(&slide.base.blocks[1]).contains(&"label"));
        assert_eq!(seed_value(&slide.base.blocks[0], "label", "en"), json!("Go"));
        assert_eq!(seed_value(&slide.base.blocks[0], "width", "en"), json!(100.0));
    }

    #[test]
    fn a_state_drawn_with_a_picture_lists_it_first() {
        let c = course();
        let block = &c.find_slide(&id(3)).unwrap().base.blocks[1];
        let plain = ObjectState { name: "hover".into(), overrides: None, enter_animation: None, exit_animation: None };
        assert!(!fields_for_state(block, &plain).iter().any(|f| f.key == "background"));
        let pic = json!({ "kind": "image", "src": "media/a/p.jpg" });
        let drawn = ObjectState { overrides: Some([("background".to_owned(), pic)].into()), ..plain };
        let fields = fields_for_state(block, &drawn);
        assert_eq!((fields[0].key, fields[0].kind), ("background", FieldKind::Picture));
    }

    fn set_state_trigger(n: u32, block: u32, state: &str, extra: bool) -> Trigger {
        let mut actions = vec![TriggerAction::SetState { target_id: id(block), state: state.into() }];
        if extra {
            actions.push(TriggerAction::NextSlide);
        }
        Trigger { id: id(n), name: None, event: TriggerEvent::SlideStart, conditions: vec![], state_conditions: vec![], actions, once: false, enabled: true }
    }

    #[test]
    fn triggers_follow_a_renamed_state_and_lose_a_removed_one() {
        let c = course();
        let mut slide = c.find_slide(&id(3)).unwrap().clone();
        slide.base.triggers = vec![set_state_trigger(100, 4, "glow", false), set_state_trigger(101, 4, "glow", true), set_state_trigger(102, 8, "glow", false)];
        assert_eq!(trigger_uses(&slide, &id(4), "glow"), 2);

        let renamed = retarget_triggers(&slide, &id(4), "glow", Some("shine")).unwrap();
        let state_of = |s: &Slide, i: usize| match &s.base.triggers[i].actions[0] {
            TriggerAction::SetState { state, .. } => state.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(state_of(&renamed, 0), "shine");
        assert_eq!(state_of(&renamed, 2), "glow", "another block's state is untouched");

        let removed = retarget_triggers(&slide, &id(4), "glow", None).unwrap();
        let ids: Vec<_> = removed.base.triggers.iter().map(|t| t.id.clone()).collect();
        assert_eq!(ids, vec![id(101), id(102)]);
        assert_eq!(removed.base.triggers[0].actions, vec![TriggerAction::NextSlide]);
        assert!(retarget_triggers(&slide, &id(4), "other", None).is_none());
    }

    #[test]
    fn a_course_with_states_and_state_triggers_validates() {
        let mut c = course();
        let slide = &mut c.scenes[0].slides[0];
        add_state(&mut slide.base.blocks[0], "glow");
        set_override(&mut slide.base.blocks[0], "glow", "fill", Some(json!("#ff0000")));
        slide.base.triggers = vec![set_state_trigger(100, 4, "glow", false)];
        c.check().expect("valid");
    }

    #[test]
    fn conditions_and_events_follow_a_renamed_state_and_survive_a_removed_one() {
        use scormcraft_core::schema::StateCondition;
        let c = course();
        let mut slide = c.find_slide(&id(3)).unwrap().clone();
        let mut t = set_state_trigger(100, 8, "glow", false);
        t.event = TriggerEvent::StateChange { target_id: id(4), state: Some("glow".into()) };
        t.state_conditions = vec![StateCondition { target_id: id(4), state: "glow".into(), negate: false }];
        slide.base.triggers = vec![t.clone()];
        assert_eq!(trigger_uses(&slide, &id(4), "glow"), 0, "nothing a removal would take away");
        let renamed = &retarget_triggers(&slide, &id(4), "glow", Some("shine")).unwrap().base.triggers[0];
        assert_eq!(renamed.event, TriggerEvent::StateChange { target_id: id(4), state: Some("shine".into()) });
        assert_eq!(renamed.state_conditions[0].state, "shine");
        assert_eq!(renamed.actions, t.actions, "another object's state of the same name is left alone");
        // Dropping the condition would make it always run; it stays, flagged as missing.
        assert_eq!(retarget_triggers(&slide, &id(4), "glow", None).unwrap().base.triggers, vec![t]);
    }
}
