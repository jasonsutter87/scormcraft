//! The Player page's card for a skin: the course plays inside artwork of its
//! own. A skin comes from a picture or from a `.scormcraftplayerskin` file; its
//! hot zones are placed in [`super::skin_editor`]. The course keeps the skin and
//! its files, so it doesn't matter what becomes of the file it came from.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dioxus::prelude::*;
use scormcraft_api::AssetInfo;
use scormcraft_core::media::{image_size, svg_size};
use scormcraft_core::schema::{Course, FontEntry, FontSource, HotZone, Skin, SkinAction, SkinRect, ZoneImages, ZoneShape};
use scormcraft_core::{Id, MediaSrc};
use scormcraft_edit::Op;
use scormcraft_theme_packs::{archive::mime_of, font_registry, skin::{builtin, SkinPack, SkinPackage}};

use super::skin_editor::SkinEditor;
use super::Doc;
use crate::api;
use crate::i18n::tr;
use crate::trf;

/// The pictures a skin can start from: those whose size can be read.
pub(super) const ART_TYPES: &str = "image/svg+xml,image/png,image/jpeg,image/gif";
/// The longest side artwork gets when its own is too small to place things on,
/// or larger than a skin can be.
const USUAL_SIDE: f64 = 1600.0;
const SMALL_SIDE: f64 = 800.0;
const LARGE_SIDE: f64 = 8192.0;

/// The size to draw a picture at, in the px a skin's measures are in.
fn art_size(bytes: &[u8]) -> Option<(f64, f64)> {
    let (w, h) = image_size(bytes).or_else(|| svg_size(std::str::from_utf8(bytes).ok()?))?;
    let long = w.max(h);
    let k = if (SMALL_SIDE..=LARGE_SIDE).contains(&long) { 1.0 } else { USUAL_SIDE / long };
    let size = ((w * k).round(), (h * k).round());
    // Longer than 16 to 1 leaves no room for a slide.
    (size.0.min(size.1) >= size.0.max(size.1) / 16.0 && size.0.min(size.1) >= 100.0).then_some(size)
}

/// A skin to go on from: `art` with a screen, and Back, Menu and Next along
/// the bottom.
fn new_skin(name: &str, art: MediaSrc, (width, height): (f64, f64)) -> Skin {
    let part = |x: f64, y: f64, w: f64, h: f64| SkinRect { x: (x * width).round(), y: (y * height).round(), width: (w * width).round().max(1.0), height: (h * height).round().max(1.0) };
    let zone = |action, x| HotZone { action, rect: part(x, 0.84, 0.12, 0.1), shape: ZoneShape::Rect, label: None, images: ZoneImages::default(), keys: vec![] };
    let name: String = name.rsplit_once('.').map_or(name, |(n, _)| n).trim().chars().take(100).collect();
    Skin {
        name: if name.is_empty() { tr("Skin").to_owned() } else { name },
        art,
        width,
        height,
        screen: part(0.1, 0.08, 0.8, 0.7),
        background: None,
        screen_color: None,
        filter: None,
        zones: vec![zone(SkinAction::Back, 0.24), zone(SkinAction::Menu, 0.44), zone(SkinAction::Next, 0.64)],
        displays: vec![],
        font: None,
        click: None,
    }
}

/// `skin` with each file replaced by what `to` has for it.
fn with_files(skin: &Skin, to: &BTreeMap<String, String>) -> Skin {
    let mut s = skin.clone();
    let swap = |f: &mut MediaSrc| {
        if let Some(new) = to.get(f.as_str()).and_then(|p| MediaSrc::try_from(p.as_str()).ok()) {
            *f = new;
        }
    };
    swap(&mut s.art);
    for z in &mut s.zones {
        [&mut z.images.normal, &mut z.images.hover, &mut z.images.pressed, &mut z.images.disabled].into_iter().flatten().for_each(&swap);
    }
    s.click.iter_mut().for_each(swap);
    s
}

/// The course's own fonts that a skin's displays use.
fn fonts_of(course: &Course, skin: &Skin) -> Vec<FontEntry> {
    let Some(font) = &skin.font else { return vec![] };
    let named: Vec<String> = font.split(',').map(|f| f.trim().trim_matches(['\'', '"']).to_lowercase()).collect();
    course.fonts.values().filter(|f| f.source == FontSource::Uploaded && f.url.is_some() && named.contains(&f.family.to_lowercase())).cloned().collect()
}

/// The edit that gives the course `skin` and the `fonts` it doesn't have yet.
fn take_op(course: &Course, skin: Skin, fonts: &[FontEntry]) -> Op {
    let mut theme = course.theme.clone();
    theme.player.get_or_insert_with(Default::default).skin = Some(Box::new(skin));
    let new: Vec<FontEntry> = fonts.iter().filter(|f| course.fonts.values().all(|c| !c.family.eq_ignore_ascii_case(&f.family))).cloned().collect();
    if new.is_empty() {
        return Op::SetTheme { theme };
    }
    let mut all = course.fonts.clone();
    all.extend(font_registry(&new));
    Op::Batch { ops: vec![Op::SetTheme { theme }, Op::SetFonts { fonts: all }] }
}

fn mime(path: &str) -> Option<&'static str> {
    mime_of(path).or_else(|| {
        Some(match path.rsplit('.').next()?.to_ascii_lowercase().as_str() {
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "ogg" => "audio/ogg",
            _ => return None,
        })
    })
}

/// Read a skin's file and upload what is in it. Returns the skin and its fonts,
/// pointing at the uploaded files.
async fn open_file(tenant: &Id, bytes: &[u8]) -> Result<(Skin, Vec<FontEntry>), String> {
    bring_in(tenant, SkinPackage::from_zip(bytes).map_err(|e| e.to_string())?).await
}

async fn bring_in(tenant: &Id, package: SkinPackage) -> Result<(Skin, Vec<FontEntry>), String> {
    let mut paths: BTreeMap<String, String> = BTreeMap::new();
    for (path, bytes) in package.files {
        let kind = mime(&path).ok_or_else(|| format!("{path}: not a kind of file SCORMCraft keeps"))?;
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let asset = api::upload_asset(tenant, &name, kind, bytes).await.map_err(|e| format!("{path}: {}", e.describe()))?;
        paths.insert(path, asset.path.to_string());
    }
    let mut fonts = package.pack.fonts;
    for f in &mut fonts {
        f.url = f.url.take().map(|u| paths.get(&u).cloned().unwrap_or(u));
    }
    Ok((with_files(&package.pack.skin, &paths), fonts))
}

/// A drawing as an address, to show before it is uploaded.
fn data_url(svg: &[u8]) -> String {
    let hex: String = svg.iter().map(|b| if b.is_ascii_alphanumeric() { (*b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("data:image/svg+xml,{hex}")
}

/// A skin's id for its file, from its name.
fn file_id(name: &str) -> String {
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let id: String = words.join("-").chars().take(50).collect();
    if id.is_empty() { "skin".into() } else { id.trim_matches('-').to_owned() }
}

/// The skin as a file, given its files' bytes by the path the course has.
fn packaged(skin: &Skin, fonts: &[FontEntry], files: BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let is_font: BTreeSet<&str> = fonts.iter().filter_map(|f| f.url.as_deref()).collect();
    let mut taken = BTreeSet::new();
    let mut moved = BTreeMap::new();
    for path in files.keys() {
        let folder = if is_font.contains(path.as_str()) { "fonts" } else { "media" };
        let name = path.rsplit('/').next().unwrap_or(path);
        let new = (1..).map(|n| if n == 1 { format!("{folder}/{name}") } else { format!("{folder}/{n}-{name}") }).find(|p| !taken.contains(p)).unwrap_or_default();
        taken.insert(new.clone());
        moved.insert(path.clone(), new);
    }
    let fonts = fonts.iter().cloned().map(|mut f| {
        f.asset_id = None;
        f.url = f.url.map(|u| moved.get(&u).cloned().unwrap_or(u));
        f
    });
    let pack = SkinPack { scormcraft_player_skin: 1, id: file_id(&skin.name), version: "1.0.0".into(), description: String::new(), skin: with_files(skin, &moved), fonts: fonts.collect() };
    let mut all: BTreeMap<String, Vec<u8>> = files.into_iter().filter_map(|(p, b)| Some((moved.get(&p)?.clone(), b))).collect();
    all.insert("skin.json".into(), pack.to_json().into_bytes());
    // Read back as anyone's would be, so a file that can't be opened isn't made.
    SkinPackage::from_files(all).map(|p| p.to_zip()).map_err(|e| e.to_string())
}

async fn save_file(tenant: &Id, course: &Course, skin: &Skin) -> Result<Vec<u8>, String> {
    let fonts = fonts_of(course, skin);
    let paths: BTreeSet<&str> = skin.files().map(|f| f.as_str()).chain(fonts.iter().filter_map(|f| f.url.as_deref())).collect();
    let mut files = BTreeMap::new();
    for path in paths {
        files.insert(path.to_owned(), api::media_bytes(tenant, path).await.map_err(|e| format!("{path}: {}", e.describe()))?);
    }
    packaged(skin, &fonts, files)
}

/// The size of an uploaded picture, or why it can't be a skin's artwork.
pub(super) async fn read_art(tenant: &Id, asset: &AssetInfo) -> Result<(f64, f64), String> {
    let bytes = api::media_bytes(tenant, asset.path.as_ref()).await.map_err(|e| e.describe())?;
    art_size(&bytes).ok_or_else(|| tr("SCORMCraft can't tell how large this picture is. Use an SVG, PNG, JPEG or GIF.").to_owned())
}

/// `editing` is whether the skin's editor is open.
#[component]
pub fn SkinCard(editing: Signal<bool>) -> Element {
    let doc = use_context::<Doc>();
    let mut problem = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut editing = editing;
    let tenant = doc.tenant.read().clone();
    let skin = doc.course.read().theme.player.as_ref().and_then(|p| p.skin.clone());

    let ready = use_hook(|| Rc::new(builtin()));

    let mut take = move |skin: Skin, fonts: Vec<FontEntry>| {
        let op = take_op(&doc.course.peek(), skin, &fonts);
        doc.seal();
        if doc.edit(op, None) {
            doc.seal();
        } else {
            problem.set(doc.last_error.peek().clone());
        }
    };
    let from_picture = {
        let tenant = tenant.clone();
        move |asset: AssetInfo| {
            let tenant = tenant.clone();
            spawn(async move {
                problem.set(None);
                match (read_art(&tenant, &asset).await, MediaSrc::try_from(asset.path.to_string())) {
                    (Ok(size), Ok(art)) => {
                        take(new_skin(asset.name.as_ref(), art, size), vec![]);
                        editing.set(true);
                    }
                    (Err(e), _) => problem.set(Some(e)),
                    (_, Err(e)) => problem.set(Some(e.to_string())),
                }
            });
        }
    };
    let from_file = {
        let tenant = tenant.clone();
        move |e: FormEvent| {
            let tenant = tenant.clone();
            async move {
                let Some(file) = e.files().into_iter().next() else { return };
                problem.set(None);
                busy.set(true);
                let read = match file.read_bytes().await {
                    Ok(b) => open_file(&tenant, &b).await,
                    Err(e) => Err(e.to_string()),
                };
                busy.set(false);
                match read {
                    Ok((skin, fonts)) => take(skin, fonts),
                    Err(e) => problem.set(Some(trf!("Couldn't open the skin: {error}", error = e))),
                }
            }
        }
    };

    rsx! {
        div { class: "backstage-card",
            h2 { {tr("Skin")} }
            p { class: "studio-muted", {tr("Play the course inside your own artwork: a radio, a cockpit, a notebook. Parts of the picture become its buttons. On a small screen the layout below is used.")} }
            if let Some(p) = problem() {
                p { class: "studio-error", role: "alert", "{p}" }
            }
            if let Some(skin) = skin {
                div { class: "skin-current",
                    img { src: "{api::media_base(&tenant)}/{skin.art}", alt: "" }
                    strong { "{skin.name}" }
                }
                div { class: "player-skin-actions",
                    button { r#type: "button", class: "studio-button small", onclick: move |_| editing.set(true), {tr("Edit the skin…")} }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        disabled: busy(),
                        onclick: {
                            let (tenant, skin) = (tenant.clone(), skin.clone());
                            move |_| {
                                let (tenant, skin) = (tenant.clone(), skin.clone());
                                let course = doc.course.peek().clone();
                                spawn(async move {
                                    problem.set(None);
                                    busy.set(true);
                                    match save_file(&tenant, &course, &skin).await {
                                        Ok(bytes) => { crate::page::save_file(&format!("{}.scormcraftplayerskin", file_id(&skin.name)), "application/zip", bytes).await; }
                                        Err(e) => problem.set(Some(trf!("Couldn't save the skin: {error}", error = e))),
                                    }
                                    busy.set(false);
                                });
                            }
                        },
                        {tr("Save as a file…")}
                    }
                    button {
                        r#type: "button",
                        class: "studio-button small ghost",
                        onclick: move |_| {
                            let mut theme = doc.course.peek().theme.clone();
                            if let Some(p) = &mut theme.player { p.skin = None; }
                            doc.seal();
                            doc.edit(Op::SetTheme { theme }, None);
                            doc.seal();
                        },
                        {tr("Remove the skin")}
                    }
                }
            }
            div { class: "skin-gallery", role: "group", "aria-label": tr("Skins that come with SCORMCraft"),
                for package in ready.iter().cloned() {
                    {
                        let (skin, about) = (package.pack.skin.clone(), package.pack.description.clone());
                        let art = package.files.get(skin.art.as_str()).map(|b| data_url(b)).unwrap_or_default();
                        let tenant = tenant.clone();
                        rsx! {
                            button {
                                key: "{package.pack.id}",
                                r#type: "button",
                                title: "{about}",
                                disabled: busy(),
                                onclick: move |_| {
                                    let (tenant, package) = (tenant.clone(), package.clone());
                                    spawn(async move {
                                        problem.set(None);
                                        busy.set(true);
                                        let got = bring_in(&tenant, package).await;
                                        busy.set(false);
                                        match got {
                                            Ok((skin, fonts)) => take(skin, fonts),
                                            Err(e) => problem.set(Some(trf!("Couldn't open the skin: {error}", error = e))),
                                        }
                                    });
                                },
                                img { src: "{art}", alt: "" }
                                span { "{skin.name}" }
                            }
                        }
                    }
                }
            }
            div { class: "player-skin-actions",
                span { class: "studio-muted", {tr("Start from a picture:")} }
                super::inspector::UploadButton { tenant: tenant.clone(), accept: ART_TYPES, on_uploaded: from_picture }
                label { class: "studio-button small ghost studio-file",
                    if busy() { {tr("Working…")} } else { {tr("Open a skin file…")} }
                    input { r#type: "file", accept: ".scormcraftplayerskin", disabled: busy(), onchange: from_file }
                }
            }
        }
        if editing() {
            SkinEditor { on_close: move |_| { doc.seal(); editing.set(false); } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scormcraft_core::Validate;

    const ART: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300"/>"#;

    #[test]
    fn a_picture_becomes_a_skin_that_works() {
        assert_eq!(art_size(ART), Some((1600.0, 1200.0)), "too small to place things on, so drawn larger");
        assert_eq!(art_size(br#"<svg viewBox="0 0 1000 700"/>"#), Some((1000.0, 700.0)));
        assert_eq!(art_size(br#"<svg viewBox="0 0 20000 10000"/>"#), Some((1600.0, 800.0)));
        for bad in [&b"hello"[..], br#"<svg viewBox="0 0 9000 10"/>"#, &[0xff, 0xfe]] {
            assert_eq!(art_size(bad), None);
        }
        for size in [(1600.0, 1200.0), (100.0, 1600.0), (8192.0, 512.0)] {
            let s = new_skin(" Radio.svg", MediaSrc::try_from("media/a.svg").unwrap(), size);
            assert!(s.check().is_ok(), "{:?}", s.check());
            assert_eq!(s.name, "Radio");
        }
    }

    #[test]
    fn a_skin_goes_into_a_file_and_comes_back() {
        let src = |p: &str| MediaSrc::try_from(p).unwrap();
        let mut skin = new_skin("My Radio!", src("a1/art.svg"), (1600.0, 1000.0));
        // Two files with one name.
        skin.zones[0].images.pressed = Some(src("a2/art.svg"));
        skin.click = Some(src("a3/click.wav"));
        skin.font = Some("'Pixel', monospace".into());
        let mut course = crate::library::blank_course("T", "en");
        let font: FontEntry = serde_json::from_value(serde_json::json!({ "id": Id::new(), "family": "Pixel", "source": "uploaded", "url": "a4/Pixel.woff2" })).unwrap();
        let other: FontEntry = serde_json::from_value(serde_json::json!({ "id": Id::new(), "family": "Other", "source": "uploaded", "url": "a5/o.woff2" })).unwrap();
        course.fonts = font_registry(&[font, other]);
        let fonts = fonts_of(&course, &skin);
        assert_eq!(fonts.len(), 1);
        let files = [("a1/art.svg", ART), ("a2/art.svg", ART), ("a3/click.wav", b"RIFF....WAVEfmt "), ("a4/Pixel.woff2", b"wOF2....")].map(|(p, b)| (p.to_owned(), b.to_vec()));
        let zip = packaged(&skin, &fonts, files.into()).unwrap();
        let back = SkinPackage::from_zip(&zip).unwrap();
        assert_eq!((back.pack.id.as_str(), back.files.len()), ("my-radio", 4));
        assert_ne!(Some(&back.pack.skin.art), back.pack.skin.zones[0].images.pressed.as_ref());
        assert!(back.files.keys().all(|p| mime(p).is_some()));

        // The course gets the font once.
        let mut bare = crate::library::blank_course("T", "en");
        for _ in 0..2 {
            let op = take_op(&bare, back.pack.skin.clone(), &back.pack.fonts);
            scormcraft_edit::apply(&mut bare, op).unwrap();
        }
        assert_eq!(bare.fonts.len(), 1);
        assert_eq!(bare.theme.player.as_ref().unwrap().skin.as_deref(), Some(&back.pack.skin));
        assert!(bare.check().is_ok(), "{:?}", bare.check());
        assert_eq!(file_id("¡!"), "skin");
    }
}
