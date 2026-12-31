//! Courses to export, and what is in an exported file.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;

use scormcraft_core::schema::{Block, BlockKind, Course};
use serde_json::json;

pub fn example(name: &str) -> Course {
    let path = format!("{}/../../examples/courses/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, b'I', b'D', b'A',
    b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x56, 0xc7, 0x2f, 0x0d, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
];

pub fn parts(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            (f.name().unwrap().into_owned(), b)
        })
        .collect()
}

fn all(blocks: &[Block]) -> Vec<&Block> {
    blocks.iter().flat_map(|b| std::iter::once(b).chain(b.kind.children().into_iter().flat_map(|c| all(std::slice::from_ref(c))))).collect()
}

/// The words on every slide and layer, letters and digits only.
pub fn words(c: &Course) -> Vec<BTreeSet<String>> {
    let plain = |s: &str| {
        let mut out = String::new();
        let mut tag = false;
        for ch in s.chars() {
            match ch {
                '<' => tag = true,
                '>' => {
                    tag = false;
                    out.push(' ');
                }
                c if !tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&amp;", "&").replace("&nbsp;", " ").replace("&#39;", "'").replace("&quot;", "\"")
    };
    c.slides()
        .map(|s| {
            let blocks = all(&s.base.blocks).into_iter().chain(s.base.layers.iter().flat_map(|l| all(&l.blocks)));
            blocks
                .filter(|b| b.base.visible)
                .filter_map(|b| match &b.kind {
                    BlockKind::Text { content, .. } => content.0.values().next().cloned(),
                    BlockKind::Button { label, .. } => label.0.values().next().cloned(),
                    _ => None,
                })
                .flat_map(|t| plain(&t).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>())
                .collect()
        })
        .collect()
}

/// A slide with one of most things, `blocks` and `triggers` as given.
pub fn course(slide: serde_json::Value) -> Course {
    let mut c = serde_json::to_value(example("workplace-safety")).unwrap();
    let mut first = json!({ "id": "slide-00000000-0000-4000-8000-000000000001", "name": "One", "type": "content" });
    first.as_object_mut().unwrap().extend(slide.as_object().unwrap().clone());
    let second = json!({ "id": "slide-00000000-0000-4000-8000-000000000002", "name": "Two", "type": "content" });
    let mut scene = c["scenes"][0].clone();
    scene["slides"] = json!([first, second]);
    c["scenes"] = json!([scene]);
    c["slideMasters"] = json!([]);
    c["branchingPaths"] = json!([]);
    c["completion"] = serde_json::Value::Null;
    c["variables"] = json!([{ "id": "variable-00000000-0000-4000-8000-000000000001", "name": "Tries", "type": "number", "defaultValue": 3 }]);
    serde_json::from_value(c).unwrap()
}

pub fn id(prefix: &str, n: u32) -> String {
    format!("{prefix}-{n:08x}-0000-4000-8000-000000000000")
}

