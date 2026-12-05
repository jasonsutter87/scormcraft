//! The player's own words (Next, Submit, Correct…) in the course's language.
//!
//! Write the English and wrap it: `tr("Next")`, or `trf!("Slide {n} of {total}",
//! n = n, total = total)` for text with values in it; `mark("…")` marks
//! English that is written in one place and passed through `tr` where it is
//! shown. The catalogs are `crates/i18n/catalogs/player`. A course in a
//! language with no catalog gets English.
//!
//! The language is set when a [`crate::Player`] starts, from its course. A
//! page shows one course at a time, so one setting serves every player on it.

use std::sync::atomic::{AtomicU8, Ordering};

use scormcraft_i18n::{Domain, Lang};

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The player's language for a course language such as `en-US` or `es`.
pub fn lang_for(course_language: &str) -> Lang {
    Lang::nearest(course_language).unwrap_or_default()
}

/// Speak `lang` from now on.
pub fn set(lang: Lang) {
    CURRENT.store(lang.index(), Ordering::Relaxed);
}

pub fn lang() -> Lang {
    Lang::from_index(CURRENT.load(Ordering::Relaxed))
}

/// `en` in the course's language.
pub fn tr(en: &'static str) -> &'static str {
    scormcraft_i18n::lookup_in(Domain::Player, lang(), en)
}

/// `en` with its `{name}`s filled in. Use `trf!` rather than calling this.
pub fn fill(en: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    scormcraft_i18n::format_in(Domain::Player, lang(), en, args)
}

/// English to be translated where it is shown, not where it is written.
pub const fn mark(en: &'static str) -> &'static str {
    en
}

/// Translate text with named values (in every module after `i18n`, which
/// `lib.rs` declares first): `trf!("{n} of {total}", n = a, total = b)`.
macro_rules! trf {
    ($en:literal $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::i18n::fill($en, &[$((stringify!($k), &$v as &dyn ::std::fmt::Display)),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_speaks_the_course_language() {
        assert_eq!(lang_for("es-MX"), Lang::Es);
        assert_eq!(lang_for("sv-SE"), Lang::En, "no Swedish catalog yet");
        set(lang_for("es"));
        assert_eq!(tr("Next"), "Siguiente");
        assert_eq!(trf!("Slide {at} of {total}", at = 2, total = 9), "Diapositiva 2 de 9");
        set(lang_for("ja"));
        assert_ne!(tr("Submit"), "Submit");
        set(Lang::En);
        assert_eq!(tr("Next"), "Next");
    }
}
