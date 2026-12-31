//! Bounds shared by every schema type. One source of truth so the server,
//! studio and player all reject the same oversized input.

/// Short user-facing strings: names, labels, slugs.
pub const MAX_NAME: usize = 255;
/// Medium text: descriptions, notes, changelogs.
pub const MAX_TEXT: usize = 5_000;
/// Long content: course-level rich text.
pub const MAX_CONTENT: usize = 50_000;
/// Per-course code/data blobs: custom CSS, course-level embed.
pub const MAX_BLOB: usize = 200_000;
/// SVG path `d` strings. Per-block render input, so much tighter than MAX_BLOB.
pub const MAX_PATH_D: usize = 20_000;
/// URLs and file paths.
pub const MAX_URL: usize = 2_048;
/// Longest piece of JavaScript in a course: the course's, a slide's or a trigger's.
pub const MAX_SCRIPT: usize = 50_000;
/// Colour strings. Room for the longest theme reference, `var(--pd-` plus a
/// 32-character name plus `)`.
pub const MAX_COLOR: usize = 42;
/// Items in a bounded list (slides, blocks, ...).
pub const MAX_ITEMS: usize = 500;
/// Blocks on one slide, counting its layers and everything inside groups.
pub const MAX_SLIDE_BLOCKS: usize = 5_000;
/// Blocks a slide draws once its master and every component instance are
/// expanded. A master or a component is held to [`MAX_SLIDE_BLOCKS`] itself.
pub const MAX_EXPANDED_BLOCKS: usize = 10_000;
/// What a slide may weigh, its master and every component instance expanded,
/// as `Expansion` counts it: a point for each
/// byte its objects hold, 15
/// for each word or tag, and more for embeds, videos, marked glossary words
/// and drawings that repeat their parts. A component is held to it as well.
/// Real slides weigh under 200,000; one at the limit takes about a third of a
/// second to draw.
pub const MAX_SLIDE_WEIGHT: u64 = 4_000_000;
/// A slide heavier than this is shown as a placeholder in the slide list and
/// the story view, like one over [`MAX_THUMBNAIL_OBJECTS`].
pub const MAX_THUMBNAIL_WEIGHT: u64 = 400_000;
/// Objects on a slide that may blur what is behind them.
pub const MAX_SLIDE_BLURS: u64 = 40;
/// Objects drawn across the whole course, every slide counted with its
/// master, layers and component instances expanded. The heaviest slide in the
/// sample courses and Storyline imports draws 107 objects, so 500 slides of
/// 120 each (the most a scene may hold) fit; real courses use a small
/// fraction. The editor only draws the slides in view and the open slide, so
/// this bounds validation, export and the player, not how long the editor
/// takes to open.
pub const MAX_COURSE_BLOCKS: usize = 60_000;
/// A slide over this many expanded objects is shown as a placeholder in the
/// slide list and the story view; the open slide still draws in full. Real
/// slides draw under about 110, so this is several times the heaviest.
pub const MAX_THUMBNAIL_OBJECTS: usize = 500;
/// Levels of components inside components. A slide's own instances are the
/// first level.
pub const MAX_COMPONENT_DEPTH: usize = 4;
/// Entries in a bounded map.
pub const MAX_RECORD_KEYS: usize = 1_000;
/// Locales in a localized string.
pub const MAX_LOCALES: usize = 50;
/// Tags on any taggable entity.
pub const MAX_TAGS: usize = 50;
/// Nesting depth for group and container blocks. Flow layouts nest rows in
/// columns in cards, so a real slide needs more than a decorative group does.
pub const MAX_GROUP_DEPTH: usize = 8;
/// Layers in a background stack.
pub const MAX_BG_LAYERS: usize = 10;
/// Per-block, per-locale text. A paragraph; split larger text into blocks.
pub const MAX_BLOCK_CONTENT: usize = 5_000;
/// Per-block embed / SVG / markup payload.
pub const MAX_BLOCK_BLOB: usize = 50_000;
