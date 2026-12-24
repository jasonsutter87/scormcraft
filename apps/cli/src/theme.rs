//! `scormcraft theme`: apply a theme pack to a course file, as the studio's
//! **Apply to this course** does (`scormcraft_designs::layout::apply_pack`).
//!
//! The pack is its `theme.json`. Font files stay where the pack has them
//! (`fonts/…`), so a pack that brings fonts needs them uploaded with the
//! course; importing the pack into SCORMCraft does that.

use crate::terminal::{one_line, say};
use scormcraft_core::schema::Course;
use scormcraft_core::Validate;
use scormcraft_theme_packs::ThemePack;

pub fn run(course: &str, pack: &str, colorway: Option<&str>, out: &str) -> Result<(), String> {
    let mut c = Course::from_json(&std::fs::read_to_string(course).map_err(|e| format!("{course}: {e}"))?).map_err(|e| format!("{course}: {e}"))?;
    let p = ThemePack::from_json(&std::fs::read_to_string(pack).map_err(|e| format!("{pack}: {e}"))?).map_err(|e| format!("{pack}: {e}"))?;
    p.check().map_err(|e| format!("{pack}: {}", e.0.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("; ")))?;
    if let Some(w) = colorway {
        p.colorway(w).ok_or_else(|| format!("{pack} has no colourway {w:?}"))?;
    }
    let applied = scormcraft_designs::layout::apply_pack(&c, &p, colorway);
    let changed = applied.slides.len();
    for scene in &mut c.scenes {
        for s in &mut scene.slides {
            if let Some(n) = applied.slides.iter().find(|n| n.id() == s.id()) {
                *s = n.clone();
            }
        }
    }
    c.theme = applied.theme;
    c.fonts = applied.fonts;
    c.check().map_err(|e| format!("the result doesn't validate: {}", e.0.iter().take(3).map(|i| i.to_string()).collect::<Vec<_>>().join("; ")))?;
    let json = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    std::fs::write(out, json + "\n").map_err(|e| format!("{out}: {e}"))?;
    let laid = if p.has_layouts() { "laid out and restyled" } else { "restyled (the pack has no layouts)" };
    say(&format!("{out}: {} applied; {changed} slide(s) {laid}; {} kept their layout", one_line(&p.name), applied.kept));
    Ok(())
}
