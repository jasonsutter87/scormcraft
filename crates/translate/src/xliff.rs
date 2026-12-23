//! XLIFF 1.2 and 2.0: writing a course's texts out, and reading a
//! translation back.

use std::fmt::Write as _;

use roxmltree::{Document, Node, ParsingOptions};
use scormcraft_core::xml_guard::{xml_depth_within, MAX_XML_DEPTH};

use crate::inline::{code_name, escape_html, parse_html, Seg};
use crate::units::Unit;
use crate::TranslateError;

/// Most XML nodes a translation file may hold: about twenty for each unit
/// the limit allows.
const MAX_NODES: u32 = 2_000_000;

pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The kind of a tag in XLIFF 1.2's own words, where it has one.
fn ctype(name: &str) -> String {
    match name {
        "b" | "strong" => "bold".into(),
        "i" | "em" => "italic".into(),
        "u" => "underlined".into(),
        "a" => "link".into(),
        "br" => "lb".into(),
        "img" => "image".into(),
        other => format!("x-{}", other.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>()),
    }
}

/// A tag shortened for a translator to read, kept to a sensible length.
fn disp(raw: &str) -> String {
    raw.chars().take(120).collect()
}

fn inline(unit_text: &str, html: bool, v2: bool) -> String {
    if !html {
        return esc(unit_text);
    }
    let mut out = String::new();
    for seg in parse_html(unit_text) {
        match &seg {
            Seg::Text(t) => out.push_str(&esc(t)),
            Seg::Open { id, raw, .. } => {
                if v2 {
                    let _ = write!(out, "<pc id=\"{id}\" dispStart=\"{}\" dispEnd=\"\">", esc(&disp(raw)));
                } else {
                    let _ = write!(out, "<g id=\"{id}\" ctype=\"{}\">", esc(&ctype(code_name(&seg))));
                }
            }
            Seg::Close { .. } => out.push_str(if v2 { "</pc>" } else { "</g>" }),
            Seg::Lone { id, raw, .. } => {
                if v2 {
                    let _ = write!(out, "<ph id=\"{id}\" disp=\"{}\"/>", esc(&disp(raw)));
                } else {
                    let _ = write!(out, "<x id=\"{id}\" ctype=\"{}\" equiv-text=\"{}\"/>", esc(&ctype(code_name(&seg))), esc(&disp(raw)));
                }
            }
        }
    }
    out
}

pub(crate) fn write(units: &[Unit], course_id: &str, source: &str, target: Option<&str>, v2: bool) -> String {
    let mut o = String::new();
    o.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    if v2 {
        let _ = write!(o, "<xliff xmlns=\"urn:oasis:names:tc:xliff:document:2.0\" version=\"2.0\" srcLang=\"{}\"", esc(source));
        if let Some(t) = target {
            let _ = write!(o, " trgLang=\"{}\"", esc(t));
        }
        let _ = write!(o, ">\n  <file id=\"f1\" original=\"{}\">\n", esc(course_id));
        for u in units {
            let _ = write!(o, "    <unit id=\"{}\">\n      <notes><note>{}</note></notes>\n", esc(&u.id), esc(&u.context));
            let state = if u.target.is_some() { "translated" } else { "initial" };
            let _ = write!(o, "      <segment state=\"{state}\">\n        <source>{}</source>\n", inline(&u.source, u.html, true));
            if let Some(t) = &u.target {
                let _ = writeln!(o, "        <target>{}</target>", inline(t, u.html, true));
            }
            o.push_str("      </segment>\n    </unit>\n");
        }
        o.push_str("  </file>\n</xliff>\n");
    } else {
        o.push_str("<xliff xmlns=\"urn:oasis:names:tc:xliff:document:1.2\" version=\"1.2\">\n");
        let _ = write!(o, "  <file original=\"{}\" source-language=\"{}\"", esc(course_id), esc(source));
        if let Some(t) = target {
            let _ = write!(o, " target-language=\"{}\"", esc(t));
        }
        o.push_str(" datatype=\"x-scormcraft\">\n    <body>\n");
        for u in units {
            let _ = write!(o, "      <trans-unit id=\"{}\" xml:space=\"preserve\">\n        <source>{}</source>\n", esc(&u.id), inline(&u.source, u.html, false));
            if let Some(t) = &u.target {
                let _ = writeln!(o, "        <target state=\"translated\">{}</target>", inline(t, u.html, false));
            }
            let _ = writeln!(o, "        <note>{}</note>\n      </trans-unit>", esc(&u.context));
        }
        o.push_str("    </body>\n  </file>\n</xliff>\n");
    }
    o
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// A piece of a text as the file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(String),
    Open(u32),
    Close(u32),
    Lone(u32),
}

/// One unit as the file has it.
pub(crate) struct FileUnit {
    pub id: String,
    pub source: Option<Vec<Piece>>,
    pub target: Option<Vec<Piece>>,
    /// The file says the target is only a placeholder (a copy of the
    /// source, waiting for a translator).
    pub placeholder: bool,
}

pub(crate) struct File {
    pub units: Vec<FileUnit>,
    pub source_lang: Option<String>,
    pub target_lang: Option<String>,
    pub original: Option<String>,
}

pub(crate) fn read(text: &str) -> Result<File, TranslateError> {
    // A translation file needs no DTD, so none is read: they are where
    // external and expanding entities come from.
    let lower = text.get(..text.len().min(1 << 20)).unwrap_or(text).to_ascii_lowercase();
    if lower.contains("<!doctype") || lower.contains("<!entity") {
        return Err(TranslateError::Refused("the file declares a DTD or entities, which are not read".into()));
    }
    if !xml_depth_within(text, MAX_XML_DEPTH) {
        return Err(TranslateError::Refused("the file nests too deeply or declares entities".into()));
    }
    let opts = ParsingOptions { allow_dtd: false, nodes_limit: MAX_NODES, entity_resolver: None };
    let doc = Document::parse_with_options(text, opts).map_err(|e| TranslateError::Malformed(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "xliff" {
        return Err(TranslateError::Malformed("this is not an XLIFF file (no <xliff> element)".into()));
    }
    let mut f = File { units: Vec::new(), source_lang: None, target_lang: None, original: None };
    f.source_lang = root.attribute("srcLang").map(str::to_owned);
    f.target_lang = root.attribute("trgLang").map(str::to_owned);
    for n in root.descendants().filter(Node::is_element) {
        match n.tag_name().name() {
            "file" => {
                f.source_lang = f.source_lang.take().or_else(|| n.attribute("source-language").map(str::to_owned));
                f.target_lang = f.target_lang.take().or_else(|| n.attribute("target-language").map(str::to_owned));
                f.original = f.original.take().or_else(|| n.attribute("original").map(str::to_owned));
            }
            "trans-unit" | "unit" => {
                let Some(id) = n.attribute("id") else { continue };
                let v2 = n.tag_name().name() == "unit";
                let mut u = FileUnit { id: id.to_owned(), source: None, target: None, placeholder: false };
                // 2.0 may split a unit into several segments (and ignorable
                // text between them); they read as one text.
                let holders: Vec<Node> = if v2 { n.children().filter(|c| c.has_tag_name("segment") || c.has_tag_name("ignorable")).collect() } else { vec![n] };
                for h in holders {
                    for c in h.children().filter(Node::is_element) {
                        match c.tag_name().name() {
                            "source" => append(&mut u.source, &c),
                            "target" => {
                                append(&mut u.target, &c);
                                let state = if v2 { h.attribute("state") } else { c.attribute("state") };
                                if matches!(state, Some("new" | "needs-translation" | "needs-adaptation" | "initial")) {
                                    u.placeholder = true;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                f.units.push(u);
            }
            _ => {}
        }
    }
    Ok(f)
}

fn append(slot: &mut Option<Vec<Piece>>, node: &Node) {
    let pieces = slot.get_or_insert_with(Vec::new);
    pieces_of(node, pieces);
}

/// The text and codes inside `node`, flattened. Elements the reader doesn't
/// know (segment marks and the like) are looked through.
fn pieces_of(node: &Node, out: &mut Vec<Piece>) {
    // Iterative, so a file can't nest deeper than the stack allows: each
    // element's closing piece waits on `todo`.
    enum Step<'a, 'b> {
        Visit(Node<'a, 'b>),
        Emit(Piece),
    }
    let mut todo: Vec<Step> = node.children().rev().map(Step::Visit).collect();
    let id = |n: &Node, names: &[&str]| names.iter().find_map(|a| n.attribute(*a)).and_then(|v| v.trim().parse::<u32>().ok());
    while let Some(step) = todo.pop() {
        match step {
            Step::Emit(p) => out.push(p),
            Step::Visit(n) => {
                if n.is_text() {
                    if let Some(t) = n.text() {
                        out.push(Piece::Text(t.to_owned()));
                    }
                } else if n.is_element() {
                    match n.tag_name().name() {
                        "g" | "pc" => {
                            // A code with no usable id is dropped; its content stays.
                            let open = id(&n, &["id"]);
                            if let Some(i) = open {
                                out.push(Piece::Open(i));
                                todo.push(Step::Emit(Piece::Close(i)));
                            }
                            todo.extend(n.children().rev().map(Step::Visit));
                        }
                        "x" | "ph" | "it" => {
                            if let Some(i) = id(&n, &["id"]) {
                                out.push(Piece::Lone(i));
                            }
                        }
                        "bpt" | "sc" => {
                            if let Some(i) = id(&n, &["id"]) {
                                out.push(Piece::Open(i));
                            }
                        }
                        "ept" | "ec" => {
                            if let Some(i) = id(&n, &["rid", "startRef", "id"]) {
                                out.push(Piece::Close(i));
                            }
                        }
                        // Not text of the course.
                        "note" | "notes" | "originalData" | "data" | "sub" => {}
                        _ => todo.extend(n.children().rev().map(Step::Visit)),
                    }
                }
            }
        }
    }
}

/// The text and codes as one string for comparing: spaces squashed and each
/// code as its number.
pub(crate) fn canon(pieces: &[Piece]) -> String {
    let mut s = String::new();
    for p in pieces {
        match p {
            Piece::Text(t) => s.push_str(t),
            Piece::Open(id) | Piece::Lone(id) => s.push_str(&format!("\u{1}{id}\u{2}")),
            Piece::Close(id) => s.push_str(&format!("\u{1}/{id}\u{2}")),
        }
    }
    crate::inline::squash(&s)
}

/// The plain words of `pieces`, with the codes left out.
pub(crate) fn plain(pieces: &[Piece]) -> String {
    pieces.iter().filter_map(|p| if let Piece::Text(t) = p { Some(t.as_str()) } else { None }).collect()
}

/// The HTML a translation makes, using the tags of the text it was made
/// from. A code the source doesn't have, or one used as the wrong kind, is
/// an error: the file can't bring in tags of its own. It stops past `most`
/// bytes: a few characters in the file can stand for a long tag.
pub(crate) fn rebuild(pieces: &[Piece], source_html: &str, most: usize) -> Result<String, String> {
    let segs = parse_html(source_html);
    let table = crate::inline::code_table(&segs);
    let mut out = String::new();
    for p in pieces {
        if out.len() > most {
            return Err("much longer than this text may be".into());
        }
        match p {
            Piece::Text(t) => out.push_str(&escape_html(t)),
            Piece::Open(id) => match table.get(id) {
                Some((open, Some(_))) => out.push_str(open),
                _ => return Err(format!("the translation uses markup #{id} that the text does not have")),
            },
            Piece::Close(id) => match table.get(id) {
                Some((_, Some(close))) => out.push_str(close),
                _ => return Err(format!("the translation uses markup #{id} that the text does not have")),
            },
            Piece::Lone(id) => match table.get(id) {
                Some((raw, None)) => out.push_str(raw),
                _ => return Err(format!("the translation uses markup #{id} that the text does not have")),
            },
        }
    }
    Ok(out)
}
