//! Pictures, sound and video as files both programs can open.
//!
//! PNG, JPEG and GIF go in as they are. WebP and SVG, which PowerPoint and
//! Storyline don't all read, are made into PNG. Nothing a file names is
//! fetched: an SVG that points at another file is drawn without it.

use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;

use resvg::{tiny_skia, usvg};
use scormcraft_core::MediaSrc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Sound,
    Video,
}

#[derive(Debug, PartialEq)]
pub struct File {
    pub kind: Kind,
    pub bytes: Vec<u8>,
    /// Without the dot, in lower case.
    pub ext: &'static str,
    pub mime: &'static str,
    /// In pixels, for a picture.
    pub size: Option<(f64, f64)>,
    pub name: String,
}

/// The longest side a drawing is made at, and the largest SVG read.
const MAX_SIDE: f64 = 2400.0;
const MAX_SVG: usize = 4 * 1024 * 1024;
/// Most bytes of pictures made here that one file holds. Each way of showing
/// a picture is a picture of its own, so without this a small course could
/// ask for gigabytes.
const MAX_MADE: usize = if cfg!(test) { 1024 * 1024 } else { 128 * 1024 * 1024 };
/// Most ways one picture is shown: each opens the file again, and a small
/// file can be a very large picture.
const MAX_WAYS: f64 = 40.0;
/// The same in pixels, all its ways together: a phone's photo has about 12 million.
const MAX_PIXELS: f64 = 160e6;
/// And of every picture together, which may be one under many names.
const MAX_ALL_PIXELS: f64 = if cfg!(test) { 400e6 } else { 800e6 };
/// The longest side of a drawing with filters, whose cost goes with its area.
const MAX_FILTERED: f64 = 800.0;

/// What is done to a picture before it goes in, where neither program would
/// do it the same way.
#[derive(Debug, Clone, Copy)]
pub struct Treatment {
    /// The part shown, as fractions of the picture: left, top, width, height.
    pub part: (f64, f64, f64, f64),
    /// The size it is shown at, in stage pixels.
    pub side: (f64, f64),
    pub radius: f64,
    pub oval: bool,
    pub opacity: f64,
}

impl Treatment {
    fn is_nothing(&self) -> bool {
        let (x, y, w, h) = self.part;
        x < 0.001 && y < 0.001 && w > 0.999 && h > 0.999 && self.radius < 0.5 && !self.oval && self.opacity > 0.996
    }
}

/// The course's files, each opened once.
pub struct Files<'a> {
    load: &'a dyn Fn(&MediaSrc) -> Option<Vec<u8>>,
    seen: HashMap<String, Option<Rc<File>>>,
    /// Bytes of the pictures made so far.
    made: usize,
    /// How many ways each picture has been made to look.
    ways: HashMap<String, usize>,
    /// The pixels opened for that, and to make other files into pictures.
    pixels: f64,
    /// Some pictures went in whole, or not at all.
    pub skipped: bool,
}

impl<'a> Files<'a> {
    pub fn new(load: &'a dyn Fn(&MediaSrc) -> Option<Vec<u8>>) -> Self {
        Files { load, seen: HashMap::new(), made: 0, ways: HashMap::new(), pixels: 0.0, skipped: false }
    }

    /// Whether no more pictures are made, only those the course has.
    fn is_full(&mut self) -> bool {
        let full = self.made >= MAX_MADE || self.pixels >= MAX_ALL_PIXELS;
        self.skipped |= full;
        full
    }

    /// The file at `src`, ready to go in. `side` is how large an SVG is wanted.
    pub fn get(&mut self, src: &str, side: (f64, f64)) -> Option<Rc<File>> {
        if let Some(f) = self.seen.get(src) {
            return f.clone();
        }
        scormcraft_core::deadline::check_now();
        let bytes = MediaSrc::try_from(src).ok().and_then(|s| (self.load)(&s));
        let had = bytes.as_ref().map_or(0, Vec::len);
        let converted = bytes.as_ref().is_some_and(|b| is_converted(b, src));
        let made = bytes.filter(|_| !converted || !self.is_full()).and_then(|b| read(b, src, side)).map(Rc::new);
        if converted {
            self.pixels += made.as_ref().and_then(|f| f.size).map_or(0.0, |(w, h)| w * h);
        }
        self.made += made.as_ref().map_or(0, |f| f.bytes.len().saturating_sub(had));
        self.seen.insert(src.to_owned(), made.clone());
        made
    }

    /// `file` cropped, rounded or faded; itself when there is nothing to do.
    pub fn treated(&mut self, file: &Rc<File>, src: &str, t: &Treatment) -> Option<Rc<File>> {
        // A moving picture can't be redrawn without stopping it.
        if t.is_nothing() || file.ext == "gif" || file.kind != Kind::Picture {
            return Some(file.clone());
        }
        let key = format!("{t:?} {src}");
        if let Some(f) = self.seen.get(&key) {
            return f.clone();
        }
        let ways = self.ways.entry(src.to_owned()).or_default();
        *ways += 1;
        let most = file.size.map_or(MAX_WAYS, |(w, h)| (MAX_PIXELS / (w * h)).floor().clamp(1.0, MAX_WAYS));
        if *ways as f64 > most || self.is_full() {
            self.skipped = true;
            return Some(file.clone());
        }
        self.pixels += file.size.map_or(0.0, |(w, h)| w * h);
        scormcraft_core::deadline::check_now();
        // One too large to open goes in as it is.
        let made = treat(file, t).map(Rc::new).or_else(|| {
            self.skipped = true;
            Some(file.clone())
        });
        self.made += made.as_ref().map_or(0, |f| f.bytes.len());
        self.seen.insert(key, made.clone());
        made
    }

    /// SVG markup as a picture. The same drawing at the same size is made once.
    pub fn drawing(&mut self, svg: &str, side: (f64, f64)) -> Option<Rc<File>> {
        let key = format!("{:.0}x{:.0} {svg}", side.0, side.1);
        if let Some(f) = self.seen.get(&key) {
            return f.clone();
        }
        if self.is_full() {
            return None;
        }
        scormcraft_core::deadline::check_now();
        let made = raster(svg.as_bytes(), side).map(|(bytes, size)| Rc::new(File { kind: Kind::Picture, bytes, ext: "png", mime: "image/png", size: Some(size), name: "Drawing.png".into() }));
        self.made += made.as_ref().map_or(0, |f| f.bytes.len());
        self.seen.insert(key, made.clone());
        made
    }
}

/// Whether [`read`] makes a PNG of `b`, a file of the course.
fn is_converted(b: &[u8], src: &str) -> bool {
    b.get(8..12) == Some(b"WEBP") || src.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("svg"))
}

fn read(b: Vec<u8>, src: &str, side: (f64, f64)) -> Option<File> {
    let name = src.rsplit('/').next().unwrap_or(src).to_owned();
    let file = |kind, ext, mime, size, bytes| Some(File { kind, bytes, ext, mime, size, name: name.clone() });
    let end = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let at = |i: usize, w: &[u8]| b.get(i..i + w.len()) == Some(w);
    if let Some((ext, mime)) = [(&b"\x89PNG\r\n\x1a\n"[..], ("png", "image/png")), (b"\xff\xd8", ("jpg", "image/jpeg")), (b"GIF8", ("gif", "image/gif"))].into_iter().find(|(m, _)| at(0, m)).map(|x| x.1) {
        let size = image_size(&b)?;
        return file(Kind::Picture, ext, mime, Some(size), b);
    }
    if at(0, b"RIFF") && at(8, b"WEBP") {
        let pic = decode(&b, image::ImageFormat::WebP)?;
        let mut out = Vec::new();
        pic.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
        return file(Kind::Picture, "png", "image/png", Some((f64::from(pic.width()), f64::from(pic.height()))), out);
    }
    if end == "svg" {
        let (png, size) = raster(&b, side)?;
        return file(Kind::Picture, "png", "image/png", Some(size), png);
    }
    // An MPEG frame: eleven set bits, then layer III.
    let frame = matches!(b.get(..2), Some([0xff, x]) if x & 0xe6 == 0xe2);
    let (kind, ext, mime) = if at(0, b"ID3") || frame {
        (Kind::Sound, "mp3", "audio/mpeg")
    } else if at(0, b"RIFF") && at(8, b"WAVE") {
        (Kind::Sound, "wav", "audio/wav")
    } else if at(4, b"ftypM4A") || (at(4, b"ftyp") && end == "m4a") {
        (Kind::Sound, "m4a", "audio/mp4")
    } else if at(4, b"ftypqt") {
        (Kind::Video, "mov", "video/quicktime")
    } else if at(4, b"ftyp") {
        (Kind::Video, "mp4", "video/mp4")
    } else if at(0, b"\x1a\x45\xdf\xa3") {
        (Kind::Video, "webm", "video/webm")
    } else {
        return None;
    };
    file(kind, ext, mime, None, b)
}

fn decode(b: &[u8], format: image::ImageFormat) -> Option<image::DynamicImage> {
    let mut r = image::ImageReader::with_format(Cursor::new(b), format);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(16_384), Some(16_384), Some(160 * 1024 * 1024));
    r.limits(limits);
    r.decode().ok()
}

fn treat(file: &File, t: &Treatment) -> Option<File> {
    let jpeg = file.ext == "jpg";
    let pic = decode(&file.bytes, if jpeg { image::ImageFormat::Jpeg } else { image::ImageFormat::Png })?;
    let (pw, ph) = (f64::from(pic.width()), f64::from(pic.height()));
    let (x, y, w, h) = t.part;
    let (cw, ch) = ((w * pw).round().max(1.0), (h * ph).round().max(1.0));
    let pic = pic.crop_imm((x * pw).round() as u32, (y * ph).round() as u32, cw as u32, ch as u32);
    // Twice the size it is shown at is as sharp as a screen gets.
    let k = (t.side.0 * 2.0 / cw).max(t.side.1 * 2.0 / ch).min(1.0);
    let (nw, nh) = ((cw * k).round().max(1.0), (ch * k).round().max(1.0));
    let pic = if k < 1.0 { pic.resize_exact(nw as u32, nh as u32, image::imageops::FilterType::Triangle) } else { pic };
    let (nw, nh) = (f64::from(pic.width()), f64::from(pic.height()));
    let mut bytes = Vec::new();
    let solid = !t.oval && t.radius < 0.5 && t.opacity > 0.996;
    if solid && jpeg {
        // A photo that is only cropped stays a photo: as a PNG it would be many times the size.
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&pic.to_rgb8()).ok()?;
        return Some(File { kind: Kind::Picture, bytes, size: Some((nw, nh)), name: file.name.clone(), ..*file });
    }
    if solid {
        pic.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
        return Some(File { kind: Kind::Picture, bytes, ext: "png", mime: "image/png", size: Some((nw, nh)), name: file.name.clone() });
    }
    let mut pic = pic.to_rgba8();
    let r = (t.radius * nw / t.side.0.max(1.0)).min(nw / 2.0).min(nh / 2.0);
    for (px, py, p) in pic.enumerate_pixels_mut() {
        let (cx, cy) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
        // How far inside the edge the pixel is, so the edge is smooth.
        let inside = if t.oval {
            let (dx, dy) = ((cx - nw / 2.0) / (nw / 2.0), (cy - nh / 2.0) / (nh / 2.0));
            (1.0 - dx.hypot(dy)) * nw.min(nh) / 2.0
        } else {
            let (dx, dy) = ((r - cx.min(nw - cx)).max(0.0), (r - cy.min(nh - cy)).max(0.0));
            if dx > 0.0 && dy > 0.0 { r - dx.hypot(dy) } else { 1.0 }
        };
        p.0[3] = (f64::from(p.0[3]) * t.opacity * (inside + 0.5).clamp(0.0, 1.0)).round() as u8;
    }
    image::DynamicImage::ImageRgba8(pic).write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
    Some(File { kind: Kind::Picture, bytes, ext: "png", mime: "image/png", size: Some((nw, nh)), name: file.name.clone() })
}

/// `svg` as a PNG that covers `side` twice over, and its size.
pub fn raster(svg: &[u8], side: (f64, f64)) -> Option<(Vec<u8>, (f64, f64))> {
    if svg.len() > MAX_SVG {
        return None;
    }
    let options = usvg::Options { max_depth: 256, ..usvg::Options::default() };
    let resolvers = usvg::Resolvers {
        // Never a file of this computer, whatever the drawing names.
        image_href: usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _, _| None), resolve_string: Box::new(|_, _, _| None) },
    };
    let tree = usvg::Tree::from_data(svg, &options, &resolvers).ok()?;
    let (w, h) = (f64::from(tree.size().width()), f64::from(tree.size().height()));
    let scale = (side.0 / w).max(side.1 / h).max(0.01) * 2.0;
    let most = if svg.windows(6).any(|w| w.eq_ignore_ascii_case(b"filter")) { MAX_FILTERED } else { MAX_SIDE };
    let scale = scale.min(most / w.max(h));
    let (pw, ph) = ((w * scale).ceil().clamp(1.0, MAX_SIDE), (h * scale).ceil().clamp(1.0, MAX_SIDE));
    let mut map = tiny_skia::Pixmap::new(pw as u32, ph as u32)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale((pw / w) as f32, (ph / h) as f32), &mut map.as_mut());
    Some((map.encode_png().ok()?, (pw, ph)))
}

/// The width and height of a PNG, JPEG or GIF, from its header.
fn image_size(b: &[u8]) -> Option<(f64, f64)> {
    let be16 = |i: usize| Some(f64::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)));
    let be32 = |i: usize| Some(f64::from(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)));
    let size = if b[0] == 0x89 {
        (be32(16)?, be32(20)?)
    } else if b[0] == b'G' {
        let le = |i: usize| Some(f64::from(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)));
        (le(6)?, le(8)?)
    } else {
        let mut i = 2;
        loop {
            while *b.get(i)? != 0xff {
                i += 1;
            }
            match *b.get(i + 1)? {
                0xff => i += 1,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => break (be16(i + 7)?, be16(i + 5)?),
                0xd8 | 0x01 | 0xd0..=0xd7 => i += 2,
                _ => i += 2 + be16(i + 2)? as usize,
            }
        }
    };
    (size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_becomes_a_picture_and_reads_no_files() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 10 20"><rect width="10" height="20" fill="#f00"/><image xlink:href="/etc/hosts" width="5" height="5"/></svg>"##;
        let f = read(svg.to_vec(), "media/a.svg", (50.0, 100.0)).unwrap();
        assert_eq!((f.ext, f.size), ("png", Some((100.0, 200.0))));
        assert_eq!(image_size(&f.bytes), Some((100.0, 200.0)));
    }

    #[test]
    fn what_is_not_media_is_not_a_file() {
        assert!(read(b"hello".to_vec(), "media/a.txt", (1.0, 1.0)).is_none());
        assert!(read(b"\x89PNG\r\n\x1a\n".to_vec(), "media/a.png", (1.0, 1.0)).is_none(), "cut short");
        assert_eq!(read(b"ID3".to_vec(), "media/a.mp3", (1.0, 1.0)).unwrap().kind, Kind::Sound);
        assert_eq!(read(vec![0xff, 0xfb, 0x90, 0], "asset-1", (1.0, 1.0)).unwrap().ext, "mp3");
        assert_eq!(read(b"\0\0\0\x18ftypisom".to_vec(), "asset-1", (1.0, 1.0)).unwrap().ext, "mp4");
        assert!(read(b"MZ".to_vec(), "media/a.mp3", (1.0, 1.0)).is_none());
    }

    #[test]
    fn a_rounded_picture_is_cropped_and_clear_at_its_corners() {
        let mut png = Vec::new();
        let red = image::RgbaImage::from_pixel(100, 50, image::Rgba([255, 0, 0, 255]));
        image::DynamicImage::ImageRgba8(red).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let load = move |_: &MediaSrc| Some(png.clone());
        let mut files = Files::new(&load);
        let f = files.get("media/a.png", (1.0, 1.0)).unwrap();
        let t = Treatment { part: (0.25, 0.0, 0.5, 1.0), side: (50.0, 50.0), radius: 0.0, oval: true, opacity: 0.5 };
        let made = files.treated(&f, "media/a.png", &t).unwrap();
        assert_eq!(made.size, Some((50.0, 50.0)));
        let pic = decode(&made.bytes, image::ImageFormat::Png).unwrap().to_rgba8();
        assert_eq!((pic.get_pixel(0, 0).0[3], pic.get_pixel(25, 25).0[3]), (0, 128));
        let none = Treatment { part: (0.0, 0.0, 1.0, 1.0), oval: false, opacity: 1.0, ..t };
        assert!(Rc::ptr_eq(&files.treated(&f, "media/a.png", &none).unwrap(), &f));
    }

    #[test]
    fn a_large_picture_is_shown_in_fewer_ways() {
        let load = |_: &MediaSrc| None;
        let mut files = Files::new(&load);
        // Only its size is looked at once its ways are used up.
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(8, 8).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let big = Rc::new(File { kind: Kind::Picture, bytes: png, ext: "png", mime: "image/png", size: Some((8000.0, 5000.0)), name: "a.png".into() });
        let made = |files: &mut Files, n: u32| {
            let t = Treatment { part: (0.0, 0.0, 1.0, 1.0), side: (8.0, 8.0), radius: 0.0, oval: false, opacity: f64::from(n) / 100.0 };
            !Rc::ptr_eq(&files.treated(&big, "a.png", &t).unwrap(), &big)
        };
        assert_eq!((1..=20).filter(|n| made(&mut files, *n)).count(), 4);
        assert!(files.skipped);
        // The same one under other names counts with it: 160 million pixels are gone.
        let t = Treatment { part: (0.0, 0.0, 1.0, 1.0), side: (8.0, 8.0), radius: 0.0, oval: false, opacity: 0.5 };
        let more = (0..20).filter(|n| !Rc::ptr_eq(&files.treated(&big, &format!("{n}.png"), &t).unwrap(), &big)).count();
        assert_eq!(more, 6);
    }

    #[test]
    fn webp_becomes_png() {
        let mut webp = Vec::new();
        image::DynamicImage::new_rgba8(3, 2).write_to(&mut Cursor::new(&mut webp), image::ImageFormat::WebP).unwrap();
        let f = read(webp, "media/a.webp", (1.0, 1.0)).unwrap();
        assert_eq!((f.ext, f.size), ("png", Some((3.0, 2.0))));
    }
}
