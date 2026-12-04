//! What happens to content that has no native equivalent.
//!
//! - An interactive HTML page is kept whole as a sandboxed embed. Its
//!   relative references (scripts, styles, images, media, CSS `url()`) are
//!   rewritten to the importer's asset placeholders, which [`crate::resolve`]
//!   turns into absolute `https://` URLs once the files are uploaded, since
//!   the embed policy only loads https resources. Small stylesheets are
//!   inlined so the URLs inside them can be rewritten too.
//! - Plain media launch files become image, video or audio slides.
//! - Anything else (Flash, PDFs, custom formats) cannot be shown; the file is
//!   still carried over as an asset, with a slide that says so.
//! - A package published from Articulate Storyline draws its slides with
//!   Storyline's own player scripts, which SCORMCraft does not run, so it
//!   is not embedded: its pictures, video and audio are kept, and a slide
//!   says to import the `.story` file instead.

use scormcraft_core::limits::MAX_BLOCK_BLOB;
use regex::{Captures, Regex};
use serde_json::Value;

use crate::archive::Package;
use crate::assets::PLACEHOLDER_PREFIX;
use crate::build::{Ctx, Kind};
use crate::model::{self, MediaKind};
use crate::xml;

/// Room reserved per placeholder for the longer URL that replaces it.
const URL_GROWTH: usize = 160;

/// Stands in for the LMS: SCORM 1.2 and 2004 API objects whose calls all
/// succeed and go nowhere, so pages that insist on finding an API still run.
const API_SHIM: &str = "<script>(function(){var s={};var a={LMSInitialize:function(){return'true'},LMSFinish:function(){return'true'},\
LMSGetValue:function(k){return s[k]||''},LMSSetValue:function(k,v){s[k]=v;return'true'},LMSCommit:function(){return'true'},\
LMSGetLastError:function(){return'0'},LMSGetErrorString:function(){return''},LMSGetDiagnostic:function(){return''}};\
window.API=a;window.API_1484_11={Initialize:a.LMSInitialize,Terminate:a.LMSFinish,GetValue:a.LMSGetValue,SetValue:a.LMSSetValue,\
Commit:a.LMSCommit,GetLastError:a.LMSGetLastError,GetErrorString:a.LMSGetErrorString,GetDiagnostic:a.LMSGetDiagnostic}})();</script>";

/// Keep the HTML page at `path` as an embedded slide.
pub(crate) fn page(cx: &mut Ctx, title: &str, path: &str) -> Vec<Value> {
    let Some(bytes) = cx.pkg.get(path) else {
        return Vec::new();
    };
    let source = xml::decode(bytes);
    let html = rewrite(cx, path, &source);
    let html = inject_shim(&html);
    let placeholders = html.matches(PLACEHOLDER_PREFIX).count();
    if html.len() + placeholders * URL_GROWTH > MAX_BLOCK_BLOB {
        cx.notes.push(format!("\"{}\" is too large to embed ({} bytes) and was kept only as a file.", model::clip(title, 60), html.len()));
        return unsupported_file(cx, title, path);
    }
    cx.notes.push(format!(
        "\"{}\" was kept as an embedded page. Its own behaviour is preserved where it runs offline, but SCORM tracking and anything it loads at run time are not.",
        model::clip(title, 60)
    ));
    let block = model::embed_block(&html, 0.0, model::STAGE_H);
    vec![model::content_slide(title, &[block], None)]
}

/// Most media files kept from a Storyline-published package.
const MAX_STORYLINE_MEDIA: usize = 300;

/// Whether the package was published from Articulate Storyline: its player
/// keeps the slides in `story_content/` and `html5/data/js/`.
pub(crate) fn is_storyline_output(pkg: &Package) -> bool {
    pkg.paths().any(|p| {
        let p = p.to_ascii_lowercase();
        p.starts_with("story_content/") || p.starts_with("html5/data/js/") || p == "html5/lib/scripts/bootstrapper.min.js"
    })
}

/// A Storyline-published package: keep its media and say what to do.
pub(crate) fn storyline_output(cx: &mut Ctx, title: &str) -> Vec<Value> {
    let media: Vec<String> = cx
        .pkg
        .paths()
        .filter(|p| p.to_ascii_lowercase().starts_with("story_content/"))
        .filter(|p| matches!(crate::build::classify_path(p), Kind::Image | Kind::Video | Kind::Audio))
        .map(str::to_owned)
        .collect();
    let kept = media.iter().take(MAX_STORYLINE_MEDIA).filter(|p| cx.assets.intern(cx.pkg, p).is_some()).count();
    let skipped = media.len().saturating_sub(MAX_STORYLINE_MEDIA);
    let mut note = format!(
        "\"{}\" was published from Articulate Storyline. Its slides are drawn by Storyline's player, so they can't be converted from the published package; import the .story file instead.",
        model::clip(title, 60)
    );
    if kept > 0 {
        note.push_str(&format!(" Its {kept} picture, video and audio file(s) were kept with the course's media."));
    }
    if skipped > 0 {
        note.push_str(&format!(" {skipped} more were left out."));
    }
    // A package whose items all launch the same player says this once.
    if !cx.notes.iter().any(|n| n.contains("was published from Articulate Storyline")) {
        cx.notes.push(note);
    }
    let msg = format!(
        "<p>This course was published from Articulate Storyline. Its slides only exist inside Storyline's player, so they couldn't be converted from the published package.</p><p>If you have the original .story file, import that instead: its slides, layers and triggers come across.{}</p>",
        if kept > 0 { " The pictures, video and audio from this package were kept with the course's media." } else { "" }
    );
    let blocks = [model::title_block(&cx.locale, title), model::body_block(&cx.locale, &msg, model::BODY_Y, 200.0)];
    vec![model::content_slide(title, &blocks, None)]
}

/// A launch file that is just an image, video or audio recording.
pub(crate) fn media(cx: &mut Ctx, title: &str, path: &str, kind: Kind) -> Vec<Value> {
    let Some(src) = cx.assets.intern(cx.pkg, path) else {
        return Vec::new();
    };
    let heading = model::title_block(&cx.locale, title);
    let body_h = model::BODY_END - model::BODY_Y;
    let block = match kind {
        Kind::Image => model::image_block(&cx.locale, &src, title, model::BODY_Y, 800.0, body_h),
        Kind::Video => model::media_block(MediaKind::Video, &src, model::BODY_Y, 800.0, 450.0),
        Kind::Audio => model::media_block(MediaKind::Audio, &src, model::BODY_Y, 560.0, 64.0),
        _ => None,
    };
    match block {
        Some(b) => vec![model::content_slide(title, &[heading, b], None)],
        None => Vec::new(),
    }
}

/// Keep the file, and say on a slide that it could not be shown.
pub(crate) fn unsupported_file(cx: &mut Ctx, title: &str, path: &str) -> Vec<Value> {
    let kept = cx.assets.intern(cx.pkg, path).is_some();
    let name = path.rsplit('/').next().unwrap_or(path);
    cx.notes.push(format!("\"{}\" ({}) has no native equivalent{}.", model::clip(title, 60), model::clip(name, 80), if kept { "; the file was kept as an asset" } else { "" }));
    let msg = format!(
        "<p>This activity ({}) uses content that cannot be shown here.{}</p>",
        model::escape(&model::clip(name, 80)),
        if kept { " The original file was kept with the course's media." } else { "" }
    );
    let blocks = [model::title_block(&cx.locale, title), model::body_block(&cx.locale, &msg, model::BODY_Y, 120.0)];
    vec![model::content_slide(title, &blocks, None)]
}

fn inject_shim(html: &str) -> String {
    let head = Regex::new(r"(?i)<head\b[^>]*>").expect("static regex");
    match head.find(html) {
        Some(m) => format!("{}{}{}", &html[..m.end()], API_SHIM, &html[m.end()..]),
        None => format!("{API_SHIM}{html}"),
    }
}

/// Rewrite every reference to a package file in `source` (a page at `path`).
fn rewrite(cx: &mut Ctx, path: &str, source: &str) -> String {
    let tag = Regex::new(r"(?s)<([a-zA-Z][a-zA-Z0-9]*)\b[^<>]*>").expect("static regex");
    let attr = Regex::new(r#"(?i)(\b(?:src|poster|data-src|href)\s*=\s*)(?:"([^"]*)"|'([^']*)')"#).expect("static regex");
    let rel_href = Regex::new(r#"(?i)\b(rel|href)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).expect("static regex");

    let pass1 = tag.replace_all(source, |c: &Captures| {
        let whole = c[0].to_owned();
        let name = c[1].to_ascii_lowercase();
        if name == "link" {
            if let Some(style) = inline_stylesheet(cx, path, &whole, &rel_href) {
                return style;
            }
        }
        let navigates = matches!(name.as_str(), "a" | "area");
        attr.replace_all(&whole, |a: &Captures| {
            let is_href = a[1].trim_start().to_ascii_lowercase().starts_with("href");
            let value = a.get(2).or_else(|| a.get(3)).map_or("", |m| m.as_str());
            if navigates && is_href {
                return a[0].to_owned();
            }
            match placeholder_for(cx, path, value) {
                Some(ph) => format!("{}\"{}\"", &a[1], ph),
                None => a[0].to_owned(),
            }
        })
        .into_owned()
    });
    rewrite_css_urls(cx, path, &pass1)
}

/// `<link rel="stylesheet" href="x.css">` as a `<style>` element, when the
/// file is in the package and safe to inline.
fn inline_stylesheet(cx: &mut Ctx, path: &str, tag: &str, rel_href: &Regex) -> Option<String> {
    let (mut rel, mut href) = (String::new(), String::new());
    for c in rel_href.captures_iter(tag) {
        let v = c.get(2).or_else(|| c.get(3)).map_or("", |m| m.as_str()).to_owned();
        if c[1].eq_ignore_ascii_case("rel") {
            rel = v;
        } else {
            href = v;
        }
    }
    if !rel.to_ascii_lowercase().contains("stylesheet") {
        return None;
    }
    let css_path = Package::resolve_ref(path, &href)?;
    let key = cx.pkg.resolve_key(&css_path)?.to_owned();
    let css = xml::decode(cx.pkg.get(&key)?);
    if css.contains("</") || css.len() > MAX_BLOCK_BLOB / 2 {
        return None;
    }
    Some(format!("<style>{}</style>", rewrite_css_urls(cx, &key, &css)))
}

/// Replace `url(...)` references in CSS found in a file at `base`.
fn rewrite_css_urls(cx: &mut Ctx, base: &str, css: &str) -> String {
    let url = Regex::new(r#"(?i)url\(\s*(["']?)([^"')]+)(["']?)\s*\)"#).expect("static regex");
    url.replace_all(css, |c: &Captures| match placeholder_for(cx, base, &c[2]) {
        Some(ph) => format!("url(\"{ph}\")"),
        None => c[0].to_owned(),
    })
    .into_owned()
}

fn placeholder_for(cx: &mut Ctx, base: &str, reference: &str) -> Option<String> {
    let target = Package::resolve_ref(base, reference)?;
    cx.assets.intern(cx.pkg, &target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;
    use crate::manifest::Manifest;

    fn ctx(files: &[(&str, &str)]) -> Ctx<'static> {
        let mut owned: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
        owned.push(("imsmanifest.xml", b"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>"));
        let pkg: &'static Package = Box::leak(Box::new(Package::read(&zip_of(&owned)).unwrap()));
        let manifest: &'static Manifest = Box::leak(Box::new(crate::manifest::read(pkg).unwrap()));
        Ctx::for_tests(pkg, manifest)
    }

    #[test]
    fn page_references_become_placeholders() {
        let page = r#"<html><head><link rel="stylesheet" href="css/s.css"><script src="js/app.js"></script></head>
          <body style="background:url(img/bg.png)"><img src='img/a.png'><a href="next.html">n</a><img src="https://cdn.test/x.png"><img src="missing.png"></body></html>"#;
        let mut cx = ctx(&[
            ("sco/index.html", page),
            ("sco/css/s.css", "body{background:url('../img/font.png')}"),
            ("sco/js/app.js", "1"),
            ("sco/img/bg.png", "b"),
            ("sco/img/a.png", "a"),
            ("sco/img/font.png", "f"),
            ("sco/next.html", "n"),
        ]);
        let slides = page_slides(&mut cx);
        let json = serde_json::to_string(&slides).unwrap();
        assert!(json.contains("<style>body{background:url(\\\"scorm-import/"), "{json}");
        assert!(!json.contains("css/s.css") && !json.contains("js/app.js") && !json.contains("img/a.png"), "{json}");
        assert!(json.contains("next.html") && json.contains("cdn.test") && json.contains("missing.png"));
        assert!(json.contains("window.API_1484_11"));
        // stylesheet font, script, bg, a.png (next.html is a link, not a resource)
        assert_eq!(cx.assets.len(), 4);
        assert!(cx.notes.iter().any(|n| n.contains("embedded page")));
    }

    fn page_slides(cx: &mut Ctx<'static>) -> Vec<Value> {
        page(cx, "Activity", "sco/index.html")
    }

    #[test]
    fn oversize_pages_fall_back_to_a_file_slide() {
        let big = format!("<body>{}</body>", "x".repeat(MAX_BLOCK_BLOB));
        let mut cx = ctx(&[("big.html", &big)]);
        let slides = page(&mut cx, "Big", "big.html");
        assert_eq!(slides.len(), 1);
        assert!(!serde_json::to_string(&slides).unwrap().contains("\"embed\""));
        assert_eq!(cx.assets.len(), 1);
    }

    #[test]
    fn media_and_unsupported_files() {
        let mut cx = ctx(&[("v.mp4", "v"), ("a.swf", "f")]);
        assert_eq!(media(&mut cx, "Clip", "v.mp4", Kind::Video).len(), 1);
        assert!(media(&mut cx, "Gone", "nope.mp4", Kind::Video).is_empty());
        assert_eq!(unsupported_file(&mut cx, "Flash", "a.swf").len(), 1);
        assert_eq!(cx.assets.len(), 2);
    }
}
