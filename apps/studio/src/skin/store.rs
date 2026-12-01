//! Which skin is in use, and keeping it: the choice and the person's own
//! skins live in the page's local storage (a setting of this window, like
//! the sidebar's width), a copy of the applied stylesheet is kept for the
//! next start to paint before anything loads, and in the Mac app your own
//! skins are also `.scormskin` files in `~/Documents/SCORMCraft/Skins`.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use super::{builtins, classic, parse, Skin};

/// Local-storage keys.
pub const KEY_ACTIVE: &str = "scormcraft.skin";
pub const KEY_MINE: &str = "scormcraft.skins";
pub const KEY_CSS: &str = "scormcraft.skin.css";
/// Your own skins, at most.
pub const MAX_MINE: usize = 24;

/// The skin in use and the person's own skins.
#[derive(Clone, PartialEq, Debug)]
pub struct Skins {
    pub active: Skin,
    pub mine: Vec<Skin>,
}

impl Default for Skins {
    /// Everyone starts on Classic.
    fn default() -> Self {
        Skins { active: classic(), mine: Vec::new() }
    }
}

pub static SKINS: GlobalSignal<Skins> = Signal::global(Skins::default);
/// Whether the Appearance dialog is open.
pub static APPEARANCE: GlobalSignal<bool> = Signal::global(|| false);

pub fn open_appearance() {
    *APPEARANCE.write() = true;
}

/// The toolbar layout now in use.
pub fn layout() -> super::Layout {
    SKINS.read().active.layout
}

/// What is stored for the active skin.
#[derive(Serialize, Deserialize)]
struct Stored {
    id: String,
    file: String,
}

pub fn encode_active(s: &Skin) -> String {
    serde_json::to_string(&Stored { id: s.id.clone(), file: s.to_file() }).unwrap_or_default()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The skin stored as `raw`; Classic when nothing is stored or it can't be read.
pub fn decode_active(raw: Option<&str>) -> Skin {
    let Some(raw) = raw else { return classic() };
    let Ok(stored) = serde_json::from_str::<Stored>(raw) else { return classic() };
    let Ok(parsed) = parse(&stored.file) else { return classic() };
    let mut skin = parsed.skin;
    if valid_id(&stored.id) {
        skin.id = stored.id;
    }
    // A built-in keeps its own name and words.
    if let Some(b) = builtins().into_iter().find(|b| b.id == skin.id) {
        skin.name = b.name;
        skin.blurb = b.blurb;
    }
    skin
}

pub fn encode_mine(mine: &[Skin]) -> String {
    let files: Vec<String> = mine.iter().map(|s| s.to_file()).collect();
    serde_json::to_string(&files).unwrap_or_else(|_| "[]".into())
}

/// Your own skins from storage: unreadable ones are dropped, ids made unique.
pub fn decode_mine(raw: Option<&str>) -> Vec<Skin> {
    let files: Vec<String> = raw.and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
    let mut out: Vec<Skin> = Vec::new();
    for f in files.into_iter().take(MAX_MINE) {
        if let Ok(p) = parse(&f) {
            add_unique(&mut out, p.skin);
        }
    }
    out
}

/// Add `skin` to `list`, under an id nothing there or built in uses; a skin
/// with the same name replaces the earlier one.
pub fn add_unique(list: &mut Vec<Skin>, mut skin: Skin) {
    list.retain(|s| s.name != skin.name);
    let base = skin.id.clone();
    let mut n = 2;
    while list.iter().any(|s| s.id == skin.id) || builtins().iter().any(|b| b.id == skin.id) {
        skin.id = format!("{base}-{n}");
        n += 1;
    }
    list.push(skin);
}

/// The stylesheet kept for the next start, with the layout.
pub fn encode_css(s: &Skin) -> String {
    serde_json::json!({ "css": s.css(), "layout": s.layout.as_str() }).to_string()
}

/// Paints the last skin before the page's first frame (`index.html` carries
/// the same script; a test keeps them equal). It only accepts a stylesheet
/// that is a single `:root{…}` of custom properties.
#[cfg(any(feature = "desktop", test))]
pub const PRELOAD_JS: &str = "try{var d=document.documentElement,c=JSON.parse(localStorage.getItem('scormcraft.skin.css')),l=c&&c.layout==='floating'?'floating':'ribbon';d.setAttribute('data-layout',l);if(c&&typeof c.css==='string'&&c.css.length<6000&&/^:root\\{[-a-zA-Z0-9:;#.,()%\"' ]*\\}$/.test(c.css)&&c.css.indexOf('url(')<0&&l===c.layout){var s=document.createElement('style');s.id='skin-pre';s.textContent=c.css;document.head.appendChild(s)}}catch(e){document.documentElement.setAttribute('data-layout','ribbon')}";

/// Read the saved skins into [`SKINS`].
pub async fn load() {
    let active = crate::page::storage_get(KEY_ACTIVE).await;
    let mine = crate::page::storage_get(KEY_MINE).await;
    let mut mine = decode_mine(mine.as_deref());
    for s in super::files::list().await {
        add_unique(&mut mine, s);
        mine.truncate(MAX_MINE);
    }
    let active = decode_active(active.as_deref());
    *SKINS.write() = Skins { active, mine };
    apply();
}

/// Put the active skin on the page and keep it.
pub fn apply() {
    let s = SKINS.peek().clone();
    crate::page::storage_set(KEY_ACTIVE, &encode_active(&s.active));
    crate::page::storage_set(KEY_MINE, &encode_mine(&s.mine));
    crate::page::storage_set(KEY_CSS, &encode_css(&s.active));
    crate::page::set_root_attr("data-layout", s.active.layout.as_str());
}

/// Use `skin`.
pub fn set_active(skin: Skin) {
    SKINS.write().active = skin;
    apply();
}

/// Keep `skin` among your own skins and use it.
pub fn save_mine(skin: Skin) {
    {
        let mut s = SKINS.write();
        add_unique(&mut s.mine, skin);
        s.mine.truncate(MAX_MINE);
        let last = s.mine.last().cloned();
        if let Some(l) = last {
            s.active = l;
        }
    }
    apply();
}

pub fn delete_mine(id: &str) {
    {
        let mut s = SKINS.write();
        s.mine.retain(|m| m.id != id);
        if s.active.id == id {
            s.active = classic();
        }
    }
    apply();
}
