//! The studio's language: which one is in use, and saying things in it.
//!
//! Write the English and wrap it: `tr("Insert")` for plain text, and
//! `trf!("Corner radius ({n}px)", n = radius)` for text with values in it.
//! English that is chosen in one place and shown in another (a table of
//! labels, say) is marked where it is written with `mark("…")` and passed
//! through `tr` where it is shown. The catalogs live in `crates/i18n`.
//!
//! A component that calls `tr` redraws when the language changes, so
//! switching takes effect at once without reloading.

use std::sync::atomic::{AtomicU8, Ordering};

use dioxus::prelude::*;
pub use scormcraft_i18n::Lang;

/// Local-storage key for the chosen language.
const KEY: &str = "scormcraft.language";

/// The language in use, for components to follow.
pub static LANG: GlobalSignal<Lang> = Signal::global(Lang::default);
/// The same, readable anywhere, including outside a running app.
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The language in use. Inside a component, reading it makes the component
/// redraw when it changes.
pub fn lang() -> Lang {
    if dioxus::core::Runtime::try_current().is_some() {
        // Subscribe the component being drawn, if any.
        let _ = LANG.read();
    }
    Lang::from_index(CURRENT.load(Ordering::Relaxed))
}

/// `en` in the studio's language.
pub fn tr(en: &'static str) -> &'static str {
    scormcraft_i18n::lookup(lang(), en)
}

/// `en` with its `{name}`s filled in, in the studio's language. Use the
/// [`trf!`](crate::trf) macro rather than calling this.
pub fn trf(en: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    scormcraft_i18n::format(lang(), en, args)
}

/// English to be translated where it is shown, not where it is written.
pub const fn mark(en: &'static str) -> &'static str {
    en
}

/// Translate text with named values: `trf!("{n} slides", n = count)`.
#[macro_export]
macro_rules! trf {
    ($en:literal $(, $k:ident = $v:expr)* $(,)?) => {
        $crate::i18n::trf($en, &[$((stringify!($k), &$v as &dyn ::std::fmt::Display)),*])
    };
}

/// Switch the studio to `l` and keep the choice.
pub fn set(l: Lang) {
    apply(l);
    crate::page::storage_set(KEY, l.tag());
}

fn apply(l: Lang) {
    CURRENT.store(l.index(), Ordering::Relaxed);
    if *LANG.peek() != l {
        *LANG.write() = l;
    }
    crate::page::set_root_attr("lang", l.tag());
}

/// Read the kept choice as the studio starts, or follow the system's language
/// the first time.
pub async fn load() {
    let kept = crate::page::storage_get(KEY).await.and_then(|t| Lang::from_tag(&t));
    let l = match kept {
        Some(l) => l,
        None => crate::page::system_language().await.map(|s| Lang::from_system(&s)).unwrap_or_default(),
    };
    apply(l);
}

/// The Language picker, for the Appearance dialog and Settings.
#[component]
pub fn LanguagePicker() -> Element {
    let current = lang();
    rsx! {
        label { class: "skin-row",
            span { {tr("Language")} }
            select {
                "aria-label": tr("Language"),
                onchange: move |e: FormEvent| {
                    if let Some(l) = Lang::from_tag(&e.value()) {
                        set(l);
                    }
                },
                for l in Lang::STUDIO {
                    option { key: "{l.tag()}", value: l.tag(), lang: l.tag(), selected: l == current, {l.name()} }
                }
            }
        }
    }
}
