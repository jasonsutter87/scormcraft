//! The bundled Lucide icon set that a shape's `icon_id` names.
//!
//! Each icon is stored as the inner SVG markup for a 24×24 `viewBox`; the
//! renderer wraps it in an `<svg>` with the stroke it wants. The data is
//! generated from [lucide-static](https://lucide.dev) and distributed under
//! its ISC licence (see `LICENSE-lucide` beside this crate); some icons are
//! derived from Feather (MIT). Icon names are lowercase slugs, which is also
//! the shape `icon_id` the course schema allows.

use std::sync::LazyLock;

/// name -> inner SVG markup, kept sorted by name for binary search.
static ICONS: LazyLock<Vec<(&'static str, &'static str)>> =
    LazyLock::new(|| include_str!("../icons.tsv").lines().filter_map(|l| l.split_once('\t')).collect());

/// The inner SVG markup for `name` — the elements that go inside a 24×24
/// `<svg>` — or `None` when no icon has that name.
pub fn inner_svg(name: &str) -> Option<&'static str> {
    let icons = &*ICONS;
    icons.binary_search_by_key(&name, |(n, _)| *n).ok().map(|i| icons[i].1)
}

/// Whether `name` is a known icon.
pub fn exists(name: &str) -> bool {
    inner_svg(name).is_some()
}

/// Every icon name, in sorted order.
pub fn names() -> impl Iterator<Item = &'static str> {
    ICONS.iter().map(|(n, _)| *n)
}

/// How many icons the set holds.
pub fn count() -> usize {
    ICONS.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_is_sorted_unique_and_substantial() {
        assert!(count() > 2000, "expected the full set, got {}", count());
        let names: Vec<&str> = names().collect();
        assert!(names.windows(2).all(|w| w[0] < w[1]), "names must be sorted and unique for binary search");
    }

    #[test]
    fn known_icons_resolve_and_unknown_ones_do_not() {
        assert!(inner_svg("heart").unwrap().contains("<path"));
        assert!(exists("arrow-right") && exists("check"));
        assert!(inner_svg("definitely-not-an-icon").is_none());
        // Every stored markup is non-empty and single-line.
        assert!(names().all(|n| { let s = inner_svg(n).unwrap(); !s.is_empty() && !s.contains('\n') }));
    }
}
