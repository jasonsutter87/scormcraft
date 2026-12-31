//! Is a file what its type says? A name or a `Content-Type` is only a claim:
//! the bytes must start the way that kind of file does, so nothing else (a
//! key, a page, a script) can be slipped into a course as `a.png`.

/// How many leading bytes [`looks_like`] needs to decide.
pub const HEAD_BYTES: usize = 4096;

/// Is `mime` a type [`looks_like`] knows how to check?
pub fn recognises(mime: &str) -> bool {
    let mime = mime.to_ascii_lowercase();
    ["image/", "audio/", "video/", "font/"].iter().any(|p| mime.starts_with(p)) || mime == "application/pdf" || mime == "text/vtt"
}

/// Do `b` (the file's first [`HEAD_BYTES`] or more) start the way a file of
/// `mime`'s kind does?
pub fn looks_like(mime: &str, b: &[u8]) -> bool {
    let mime = mime.to_ascii_lowercase();
    let at = |o: usize, sig: &[u8]| b.len() >= o + sig.len() && &b[o..o + sig.len()] == sig;
    let iso = at(4, b"ftyp");
    let riff = |kind: &[u8]| at(0, b"RIFF") && at(8, kind);
    let ebml = at(0, b"\x1a\x45\xdf\xa3");
    let text = || String::from_utf8_lossy(&b[..b.len().min(HEAD_BYTES)]).trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase();
    match mime.as_str() {
        "application/pdf" => return at(0, b"%PDF-"),
        "text/vtt" => return text().starts_with("webvtt"),
        "image/svg+xml" => {
            return svg_root(&text());
        }
        _ => {}
    }
    match mime.split('/').next().unwrap_or_default() {
        "image" => {
            at(0, b"\x89PNG\r\n\x1a\n") || at(0, b"\xff\xd8\xff") || at(0, b"GIF87a") || at(0, b"GIF89a") || riff(b"WEBP")
                || at(0, b"BM") || iso || at(0, b"\0\0\x01\0") || at(0, b"II*\0") || at(0, b"MM\0*")
        }
        "audio" => at(0, b"ID3") || (b.len() > 1 && b[0] == 0xff && b[1] & 0xe0 == 0xe0) || riff(b"WAVE") || at(0, b"OggS") || at(0, b"fLaC") || iso || ebml,
        "video" => iso || ebml || at(0, b"OggS") || riff(b"AVI "),
        "font" => at(0, b"wOFF") || at(0, b"wOF2") || at(0, b"\0\x01\0\0") || at(0, b"OTTO") || at(0, b"true") || at(0, b"ttcf"),
        _ => false,
    }
}

/// The width and height of a PNG, JPEG or GIF, read from its header.
pub fn image_size(b: &[u8]) -> Option<(f64, f64)> {
    let be32 = |i: usize| Some(f64::from(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)));
    let be16 = |i: usize| Some(f64::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)));
    let size = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        (be32(16)?, be32(20)?)
    } else if b.starts_with(b"GIF8") {
        let le = |i: usize| Some(f64::from(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?)));
        (le(6)?, le(8)?)
    } else if b.starts_with(&[0xff, 0xd8]) {
        // Segments up to the first start-of-frame, which holds the size.
        let mut i = 2;
        loop {
            while *b.get(i)? != 0xff {
                i += 1;
            }
            let marker = *b.get(i + 1)?;
            if marker == 0xff {
                i += 1;
                continue;
            }
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                break (be16(i + 7)?, be16(i + 5)?);
            }
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
                i += 2;
            } else {
                i += 2 + be16(i + 2)? as usize;
            }
        }
    } else {
        return None;
    };
    (size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

/// How large a drawing asks to be shown: its `width` and `height`, or else its
/// `viewBox`.
pub fn svg_size(text: &str) -> Option<(f64, f64)> {
    let text = text.trim_start_matches('\u{feff}');
    if !crate::xml_guard::drawing_within(text) {
        return None;
    }
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 1_000_000, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, options).ok()?;
    let root = doc.root_element();
    // A share of the page (`100%`), or a unit other than px, says nothing here.
    let px = |name| root.attribute(name)?.trim().trim_end_matches("px").parse::<f64>().ok();
    let from_box = || {
        let sides: Vec<f64> = root.attribute("viewBox")?.split([' ', ',', '\n', '\t']).filter(|p| !p.is_empty()).map_while(|p| p.parse().ok()).collect();
        Some((*sides.get(2)?, *sides.get(3)?))
    };
    px("width").zip(px("height")).or_else(from_box).filter(|(w, h)| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
}

/// Most bytes of an SVG file that is read through.
pub const MAX_SVG: usize = 16 * 1024 * 1024;

/// Would this file, if it is a drawing, take too long to draw? One small
/// file can show its own parts millions of times. Needs the whole file.
pub fn too_heavy(mime: &str, b: &[u8]) -> bool {
    mime.trim().eq_ignore_ascii_case("image/svg+xml")
        && (b.len() > MAX_SVG
            // Not text a browser reads as these bytes: UTF-16, say.
            || std::str::from_utf8(b).map_or(true, |t| crate::schema::drawing_weight(t.trim_start_matches('\u{feff}')) > crate::limits::MAX_SLIDE_WEIGHT))
}

/// Is the first element of this (lower-cased) document an `<svg`? Only an XML
/// declaration, comments, a doctype and white space may come before it, so a
/// page that merely mentions `<svg` somewhere is not an image.
fn svg_root(mut t: &str) -> bool {
    loop {
        t = t.trim_start();
        let skip = if t.starts_with("<?") {
            t.find("?>").map(|i| i + 2)
        } else if t.starts_with("<!--") {
            t.find("-->").map(|i| i + 3)
        } else if t.starts_with("<!doctype") {
            // A doctype may carry an internal subset in brackets.
            match (t.find('['), t.find('>')) {
                (Some(o), Some(c)) if o < c => t.find("]>").map(|i| i + 2),
                (_, Some(c)) => Some(c + 1),
                _ => None,
            }
        } else {
            None
        };
        match skip {
            Some(n) => t = &t[n..],
            None => break,
        }
    }
    t.strip_prefix("<svg")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_that_repeats_itself_is_too_heavy_to_keep() {
        let mut s = String::from("<svg xmlns='http://www.w3.org/2000/svg'><g id='a0'><rect/></g>");
        for l in 1..=6 {
            s += &format!("<g id='a{l}'>{}</g>", format!("<use href='#a{}'/>", l - 1).repeat(10));
        }
        s += "</svg>";
        assert!(too_heavy("image/svg+xml", s.as_bytes()));
        assert!(too_heavy(" IMAGE/SVG+XML", format!("\u{feff}{s}").as_bytes()));
        assert!(too_heavy("image/svg+xml", b"\xff\xfe<\0s\0"), "not read as a browser would");
        assert!(!too_heavy("image/png", s.as_bytes()));
        assert!(!too_heavy("image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg'><rect fill='#fff'/></svg>"));
    }

    #[test]
    fn media_is_recognised_by_its_bytes() {
        assert!(looks_like("image/png", b"\x89PNG\r\n\x1a\nxxxx"));
        assert!(looks_like("image/jpeg", b"\xff\xd8\xff\xe0"));
        assert!(looks_like("image/svg+xml", b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        assert!(looks_like("audio/wav", b"RIFF\0\0\0\0WAVEfmt "));
        assert!(looks_like("video/mp4", b"\0\0\0\x20ftypisom"));
        assert!(looks_like("font/woff2", b"wOF2...."));
        assert!(looks_like("application/pdf", b"%PDF-1.7\n"));
        assert!(looks_like("text/vtt", b"\xef\xbb\xbfWEBVTT\n\n00:00.000 --> 00:01.000\nHi"));
        assert!(!looks_like("image/png", b"-----BEGIN"));
        assert!(!looks_like("audio/mpeg", b"hello"));
        assert!(!looks_like("image/svg+xml", b"just some notes"));
        assert!(!looks_like("application/pdf", b"<html>"));
        assert!(!looks_like("text/vtt", b"1\n00:00:00,000 --> 00:00:01,000\nan srt file"));
    }

    #[test]
    fn an_svg_after_a_long_preamble_is_still_an_svg() {
        let mut f = format!("<?xml version=\"1.0\"?>\n<!-- {} -->\n", "x".repeat(2000)).into_bytes();
        f.extend_from_slice(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
        assert!(looks_like("image/svg+xml", &f));
    }

    #[test]
    fn a_page_that_only_mentions_svg_is_not_an_svg() {
        assert!(!looks_like(
            "image/svg+xml",
            b"<html><!-- <svg --><body>hi</body></html>"
        ));
        assert!(!looks_like("image/svg+xml", b"<!-- <svg --><html></html>"));
        assert!(!looks_like("image/svg+xml", b"<div><svg/></div>"));
        assert!(looks_like("image/svg+xml", b"\xef\xbb\xbf<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\">\n<SVG width=\"1\"></SVG>"));
        assert!(looks_like(
            "image/svg+xml",
            b"  <?xml version=\"1.0\"?><!-- made by hand --><svg/>"
        ));
    }

    #[test]
    fn only_media_types_are_checked() {
        assert!(recognises("image/png") && recognises("Font/woff2") && recognises("application/pdf") && recognises("text/vtt"));
        assert!(!recognises("text/html") && !recognises("application/zip"));
    }

    #[test]
    fn picture_sizes_are_read_from_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(2048u32.to_be_bytes());
        png.extend(1366u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((2048.0, 1366.0)));
        assert_eq!(image_size(b"GIF89a\x40\x01\xf0\x00rest"), Some((320.0, 240.0)));
        // A JPEG: a 4-byte comment segment, then a baseline frame of 300 by 168.
        let jpeg = [0xff, 0xd8, 0xff, 0xfe, 0x00, 0x04, b'h', b'i', 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0xa8, 0x01, 0x2c, 0x03];
        assert_eq!(image_size(&jpeg), Some((300.0, 168.0)));
        assert_eq!(image_size(b"\x89PNG-pic"), None, "a header that is cut short");
        assert_eq!(image_size(b"<svg/>"), None);
        assert_eq!(image_size(&[0xff, 0xd8, 0xff]), None, "no frame to read");
    }

    #[test]
    fn a_drawing_says_how_large_it_is() {
        assert_eq!(svg_size(r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="640px" height="480"/>"#), Some((640.0, 480.0)));
        assert_eq!(svg_size(r#"<svg width="100%" height="100%" viewBox="0 0 1600, 900"/>"#), Some((1600.0, 900.0)));
        for none in ["<svg/>", r#"<svg viewBox="0 0 0 9"/>"#, r#"<svg viewBox="0 0 inf 9"/>"#, "<svg", ""] {
            assert_eq!(svg_size(none), None, "{none}");
        }
    }
}
