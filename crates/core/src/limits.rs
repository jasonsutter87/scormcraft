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
/// Objects drawn across the whole course, every slide counted with its
/// master, layers and component instances expanded. The editor shows every
/// slide, so this bounds what opening a course costs. The largest sample
/// slide holds about 100 objects and a long course has a few hundred slides,
/// so real courses use a small fraction of it.
pub const MAX_COURSE_BLOCKS: usize = 100_000;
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
