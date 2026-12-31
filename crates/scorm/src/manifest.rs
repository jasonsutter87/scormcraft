//! `imsmanifest.xml` for SCORM 1.2 and SCORM 2004 (2nd to 4th edition).
//!
//! Namespaces vary in the wild (authoring tools prefix `adlcp`, `imsss`
//! and friends differently, or not at all), so every element and attribute
//! is matched by local name only.

use std::collections::HashMap;

use roxmltree::Node;

use crate::archive::Package;
use crate::error::ImportError;
use crate::xml::{attr, child, children, parse as parse_xml, text};

/// Manifest filename, at the package root.
pub const MANIFEST_PATH: &str = "imsmanifest.xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScormVersion {
    V12,
    V2004,
}

impl ScormVersion {
    pub fn label(self) -> &'static str {
        match self {
            ScormVersion::V12 => "SCORM 1.2",
            ScormVersion::V2004 => "SCORM 2004",
        }
    }
}

/// A `<resource>`: a launchable file plus the files it needs.
#[derive(Debug, Clone, Default)]
// The parsed manifest keeps every field it reads; not all have a consumer yet.
#[allow(dead_code)]
pub struct Resource {
    pub identifier: String,
    /// The `type` attribute, e.g. `webcontent` or `imsqti_item_xmlv2p1`.
    pub kind: String,
    /// `sco` or `asset` (`adlcp:scormType` / `scormtype`), lowercased.
    pub scorm_type: Option<String>,
    /// Launch file as a package path, `xml:base` applied.
    pub href: Option<String>,
    /// Declared files as package paths.
    pub files: Vec<String>,
    /// `<dependency identifierref>` targets.
    pub dependencies: Vec<String>,
}

/// An `<item>` of the default organization.
#[derive(Debug, Clone, Default)]
// The parsed manifest keeps every field it reads; not all have a consumer yet.
#[allow(dead_code)]
pub struct Item {
    pub identifier: String,
    pub title: String,
    pub resource_ref: Option<String>,
    pub visible: bool,
    /// Pass threshold for this item, 0..=100.
    pub mastery: Option<f64>,
    pub children: Vec<Item>,
}

#[derive(Debug, Clone)]
// The parsed manifest keeps every field it reads; not all have a consumer yet.
#[allow(dead_code)]
pub struct Manifest {
    pub version: ScormVersion,
    /// Raw `<schemaversion>` text, if present.
    pub schema_version: Option<String>,
    /// Title of the default organization.
    pub title: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub items: Vec<Item>,
    pub resources: HashMap<String, Resource>,
    /// Resource identifiers in manifest order.
    pub resource_order: Vec<String>,
    /// Course-level pass threshold, 0..=100.
    pub mastery: Option<f64>,
    /// Advisory messages produced while parsing (ignored sequencing, ...).
    pub notes: Vec<String>,
}

impl Manifest {
    /// For a package that has none, or one that can't be read.
    pub fn empty() -> Self {
        Manifest {
            version: ScormVersion::V12,
            schema_version: None,
            title: None,
            description: None,
            language: None,
            items: Vec::new(),
            resources: HashMap::new(),
            resource_order: Vec::new(),
            mastery: None,
            notes: Vec::new(),
        }
    }

    pub fn resource(&self, id: &str) -> Option<&Resource> {
        self.resources.get(id)
    }

    /// Items that carry content, in course order: an item with a resource
    /// counts itself first, then its children.
    #[cfg(test)]
    pub fn leaves(&self) -> Vec<&Item> {
        fn walk<'a>(items: &'a [Item], out: &mut Vec<&'a Item>) {
            for i in items {
                if i.resource_ref.is_some() {
                    out.push(i);
                }
                walk(&i.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.items, &mut out);
        out
    }
}

/// Why there is no manifest: people zip up courses to send them, then try to
/// import that zip.
fn no_manifest(pkg: &Package) -> ImportError {
    let course = |p: &&str| p.rsplit_once('.').is_some_and(|(_, ext)| ["story", "pptx", "zip"].iter().any(|e| ext.eq_ignore_ascii_case(e)));
    match pkg.paths().filter(course).count() {
        0 => ImportError::NoManifest,
        n => ImportError::Wrapper(n),
    }
}

/// Read and parse the manifest from a package.
pub fn read(pkg: &Package) -> Result<Manifest, ImportError> {
    let bytes = pkg.get(MANIFEST_PATH).ok_or_else(|| no_manifest(pkg))?;
    let src = crate::xml::decode(bytes);
    let doc = parse_xml(&src).map_err(|e| ImportError::BadManifest(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "manifest" {
        return Err(ImportError::BadManifest("root element is not <manifest>".into()));
    }
    parse(root, pkg)
}

fn parse(root: Node, pkg: &Package) -> Result<Manifest, ImportError> {
    let mut notes = Vec::new();
    let schema_version = child(root, "metadata").and_then(|m| child(m, "schemaversion")).map(text);
    let version = detect_version(root, schema_version.as_deref());
    let collection = sequencing_collection(root);

    let orgs = child(root, "organizations");
    let org = orgs.and_then(|o| default_organization(o));
    let title = org.and_then(|o| child(o, "title")).map(text).filter(|t| !t.is_empty());
    let items = match org {
        Some(o) => parse_items(o, &collection, version, &mut notes, 0, &mut 0)?,
        None => Vec::new(),
    };
    let org_mastery = org.and_then(|o| mastery_of(o, &collection, version, &mut notes));
    let mastery = org_mastery.or_else(|| first_item_mastery(&items));

    let lom = lom_metadata(root, pkg);
    let title = title.or(lom.title);
    if title.is_none() {
        notes.push("manifest has no organization title".into());
    }
    let (resources, resource_order) = parse_resources(root);
    Ok(Manifest {
        version,
        schema_version,
        title,
        description: lom.description,
        language: lom.language,
        items,
        resources,
        resource_order,
        mastery,
        notes,
    })
}

fn detect_version(root: Node, schema_version: Option<&str>) -> ScormVersion {
    if let Some(sv) = schema_version {
        let sv = sv.to_ascii_lowercase();
        if sv.contains("2004") || sv.contains("cam 1.3") || sv.contains("1.3") {
            return ScormVersion::V2004;
        }
        if sv.contains("1.2") {
            return ScormVersion::V12;
        }
    }
    let namespaces: Vec<&str> = root.descendants().flat_map(|n| n.namespaces().map(|ns| ns.uri())).collect();
    if namespaces.iter().any(|u| u.contains("adlcp_v1p3") || u.contains("imsss") || u.contains("adlseq") || u.contains("imsss_v1p0")) {
        ScormVersion::V2004
    } else {
        ScormVersion::V12
    }
}

// ---------------------------------------------------------------------------
// Organizations and items
// ---------------------------------------------------------------------------

fn default_organization<'a, 'b>(orgs: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    let wanted = attr(orgs, "default");
    wanted
        .and_then(|d| children(orgs, "organization").find(|o| attr(*o, "identifier") == Some(d)))
        .or_else(|| child(orgs, "organization"))
}

/// Items nest at most this deep in a manifest; deeper trees are refused
/// before they are walked, so recursion here (and later) stays shallow.
pub const MAX_ITEM_DEPTH: usize = 32;
/// Most items one manifest may hold, counted while parsing.
pub const MAX_ITEMS: usize = 10_000;

fn parse_items(parent: Node, collection: &Sequencing, version: ScormVersion, notes: &mut Vec<String>, depth: usize, count: &mut usize) -> Result<Vec<Item>, ImportError> {
    let mut out = Vec::new();
    for n in children(parent, "item") {
        if depth >= MAX_ITEM_DEPTH {
            return Err(ImportError::Limit("item nesting depth"));
        }
        *count += 1;
        if *count > MAX_ITEMS {
            return Err(ImportError::Limit("manifest item count"));
        }
        out.push(Item {
            identifier: attr(n, "identifier").unwrap_or_default().to_owned(),
            title: child(n, "title").map(text).unwrap_or_default(),
            resource_ref: attr(n, "identifierref").filter(|r| !r.is_empty()).map(str::to_owned),
            visible: attr(n, "isvisible").map(|v| !v.eq_ignore_ascii_case("false")).unwrap_or(true),
            mastery: mastery_of(n, collection, version, notes),
            children: parse_items(n, collection, version, notes, depth + 1, count)?,
        });
    }
    Ok(out)
}

fn first_item_mastery(items: &[Item]) -> Option<f64> {
    items.iter().find_map(|i| i.mastery.or_else(|| first_item_mastery(&i.children)))
}

// ---------------------------------------------------------------------------
// Mastery and sequencing
// ---------------------------------------------------------------------------

/// Reusable `<imsss:sequencing ID="...">` blocks, keyed by their ID.
type Sequencing<'a, 'b> = HashMap<String, Node<'a, 'b>>;

fn sequencing_collection<'a, 'b>(root: Node<'a, 'b>) -> Sequencing<'a, 'b> {
    let mut map = HashMap::new();
    for c in children(root, "sequencingCollection") {
        for s in children(c, "sequencing") {
            if let Some(id) = attr(s, "ID") {
                map.insert(id.to_owned(), s);
            }
        }
    }
    map
}

/// Pass threshold declared on an item or organization, as 0..=100.
fn mastery_of(n: Node, collection: &Sequencing, version: ScormVersion, notes: &mut Vec<String>) -> Option<f64> {
    if version == ScormVersion::V12 {
        return child(n, "masteryscore").and_then(|m| text(m).parse::<f64>().ok()).filter(|v| (0.0..=100.0).contains(v));
    }
    let seq = child(n, "sequencing")?;
    let seq = match attr(seq, "IDRef").and_then(|r| collection.get(r)) {
        Some(referenced) => *referenced,
        None => seq,
    };
    mastery_from_sequencing(seq, notes)
}

fn mastery_from_sequencing(seq: Node, notes: &mut Vec<String>) -> Option<f64> {
    let primary = child(seq, "objectives").and_then(|o| child(o, "primaryObjective"))?;
    let measure: f64 = child(primary, "minNormalizedMeasure").map(text)?.parse().ok()?;
    if !(-1.0..=1.0).contains(&measure) {
        return None;
    }
    match child(primary, "satisfiedByMeasure").map(|s| text(s).eq_ignore_ascii_case("true")) {
        Some(false) => {
            notes.push("minNormalizedMeasure is declared but satisfiedByMeasure is false; the pass threshold was ignored".into());
            None
        }
        None => {
            notes.push("satisfiedByMeasure is absent; the minNormalizedMeasure pass threshold was applied anyway".into());
            Some((measure * 100.0).max(0.0))
        }
        Some(true) => Some((measure * 100.0).max(0.0)),
    }
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

fn parse_resources(root: Node) -> (HashMap<String, Resource>, Vec<String>) {
    let Some(res_root) = child(root, "resources") else { return Default::default() };
    let root_base = base_of(root, "");
    let group_base = base_of(res_root, &root_base);
    let all: Vec<(String, Resource)> = children(res_root, "resource")
        .filter_map(|r| {
            let identifier = attr(r, "identifier")?.to_owned();
            let base = base_of(r, &group_base);
            let path = |href: &str| Package::resolve_ref(&format!("{base}x"), href);
            let res = Resource {
                kind: attr(r, "type").unwrap_or_default().to_owned(),
                scorm_type: attr(r, "scormType").map(str::to_ascii_lowercase),
                href: attr(r, "href").and_then(path),
                files: children(r, "file").filter_map(|f| attr(f, "href")).filter_map(path).collect(),
                dependencies: children(r, "dependency").filter_map(|d| attr(d, "identifierref")).map(str::to_owned).collect(),
                identifier: identifier.clone(),
            };
            Some((identifier, res))
        })
        .collect();
    let order = all.iter().map(|(id, _)| id.clone()).collect();
    (all.into_iter().collect(), order)
}

/// `xml:base` joined onto `parent`, as a directory prefix ending in `/`
/// (or empty).
fn base_of(n: Node, parent: &str) -> String {
    let own = n.attribute(("http://www.w3.org/XML/1998/namespace", "base")).unwrap_or("");
    if own.is_empty() {
        return parent.to_owned();
    }
    let joined = Package::resolve_ref(&format!("{parent}x"), own).unwrap_or_default();
    if joined.is_empty() || joined.ends_with('/') {
        joined
    } else {
        format!("{joined}/")
    }
}

// ---------------------------------------------------------------------------
// Metadata (LOM)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Lom {
    title: Option<String>,
    description: Option<String>,
    language: Option<String>,
}

/// LOM metadata from the manifest's `<metadata>`, inline or in the file
/// named by `<adlcp:location>`.
fn lom_metadata(root: Node, pkg: &Package) -> Lom {
    let Some(meta) = child(root, "metadata") else { return Lom::default() };
    let inline = read_lom(meta);
    if inline.title.is_some() || inline.description.is_some() || inline.language.is_some() {
        return inline;
    }
    let Some(location) = child(meta, "location").map(text) else { return Lom::default() };
    let Some(path) = Package::resolve_ref(MANIFEST_PATH, &location) else { return Lom::default() };
    let Some(bytes) = pkg.get(&path) else { return Lom::default() };
    let src = crate::xml::decode(bytes);
    match parse_xml(&src) {
        Ok(doc) => read_lom(doc.root_element()),
        Err(_) => Lom::default(),
    }
}

fn read_lom(scope: Node) -> Lom {
    let general = scope.descendants().find(|n| n.is_element() && n.tag_name().name() == "general");
    let Some(general) = general else { return Lom::default() };
    let lang_string = |name: &str| child(general, name).and_then(|n| child(n, "string").or(Some(n))).map(text).filter(|t| !t.is_empty());
    Lom {
        title: lang_string("title"),
        description: lang_string("description"),
        language: child(general, "language").map(text).filter(|t| !t.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::testing::zip_of;

    fn manifest(xml: &str) -> Manifest {
        let z = zip_of(&[(MANIFEST_PATH, xml.as_bytes())]);
        read(&Package::read(&z).unwrap()).unwrap()
    }

    const V12: &str = r#"<?xml version="1.0"?>
<manifest identifier="m" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"
  xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata><schema>ADL SCORM</schema><schemaversion>1.2</schemaversion></metadata>
  <organizations default="org1">
    <organization identifier="org1"><title>Safety Basics</title>
      <item identifier="i1" identifierref="r1"><title>Intro</title></item>
      <item identifier="i2"><title>Module 2</title>
        <item identifier="i3" identifierref="r2"><title>Lesson</title><adlcp:masteryscore>80</adlcp:masteryscore></item>
      </item>
    </organization>
  </organizations>
  <resources base="x">
    <resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="intro.html"><file href="intro.html"/><file href="img/a%20b.png"/></resource>
    <resource identifier="r2" type="webcontent" adlcp:scormtype="sco" href="lesson/index.html"/>
  </resources>
</manifest>"#;

    #[test]
    fn scorm_12() {
        let m = manifest(V12);
        assert_eq!(m.version, ScormVersion::V12);
        assert_eq!(m.title.as_deref(), Some("Safety Basics"));
        assert_eq!(m.items.len(), 2);
        assert_eq!(m.mastery, Some(80.0));
        assert_eq!(m.leaves().len(), 2);
        assert_eq!(m.resource_order, ["r1", "r2"]);
        let r1 = m.resource("r1").unwrap();
        assert_eq!(r1.href.as_deref(), Some("intro.html"));
        assert_eq!(r1.files, ["intro.html", "img/a b.png"]);
        assert_eq!(r1.scorm_type.as_deref(), Some("sco"));
    }

    const V2004: &str = r#"<manifest identifier="m" xmlns="http://www.imsglobal.org/xsd/imscp_v1p1"
  xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_v1p3" xmlns:imsss="http://www.imsglobal.org/xsd/imsss"
  xmlns:lom="http://ltsc.ieee.org/xsd/LOM">
  <metadata><schema>ADL SCORM</schema><schemaversion>2004 4th Edition</schemaversion>
    <lom:lom><lom:general><lom:title><lom:string language="en">LOM Title</lom:string></lom:title>
    <lom:description><lom:string>About it</lom:string></lom:description><lom:language>fr</lom:language></lom:general></lom:lom>
  </metadata>
  <organizations default="o">
    <organization identifier="o"><title>Org Title</title>
      <item identifier="a" identifierref="ra"><title>A</title></item>
      <item identifier="b" identifierref="rb"><title>B</title>
        <imsss:sequencing IDRef="seq1"/>
      </item>
      <imsss:sequencing><imsss:controlMode choice="false" flow="true"/>
        <imsss:objectives><imsss:primaryObjective satisfiedByMeasure="true" objectiveID="p">
          <imsss:minNormalizedMeasure>0.75</imsss:minNormalizedMeasure></imsss:primaryObjective></imsss:objectives>
      </imsss:sequencing>
    </organization>
  </organizations>
  <resources>
    <resource identifier="ra" type="webcontent" adlcp:scormType="sco" href="a.html" xml:base="content/"/>
    <resource identifier="rb" type="webcontent" adlcp:scormType="asset" href="b.html"/>
  </resources>
  <imsss:sequencingCollection><imsss:sequencing ID="seq1"><imsss:objectives><imsss:primaryObjective>
    <imsss:minNormalizedMeasure>0.5</imsss:minNormalizedMeasure></imsss:primaryObjective></imsss:objectives></imsss:sequencing></imsss:sequencingCollection>
</manifest>"#;

    #[test]
    fn scorm_2004_with_sequencing() {
        let m = manifest(V2004);
        assert_eq!(m.version, ScormVersion::V2004);
        assert_eq!(m.title.as_deref(), Some("Org Title"));
        assert_eq!(m.description.as_deref(), Some("About it"));
        assert_eq!(m.language.as_deref(), Some("fr"));
        assert_eq!(m.mastery, Some(75.0));
        assert_eq!(m.items[1].mastery, Some(50.0));
        assert_eq!(m.resource("ra").unwrap().href.as_deref(), Some("content/a.html"));
        assert!(m.notes.iter().any(|n| n.contains("satisfiedByMeasure is absent")));
    }

    #[test]
    fn missing_or_broken_manifest() {
        let z = zip_of(&[("index.html", b"<p>x</p>")]);
        assert!(matches!(read(&Package::read(&z).unwrap()), Err(ImportError::NoManifest)));
        let why = |files: &[(&str, &[u8])]| read(&Package::read(&zip_of(files)).unwrap()).unwrap_err().to_string();
        assert_eq!(why(&[("a/one.story", b"PK"), ("Two.PPTX", b"PK"), ("__MACOSX/a/._one.story", b"x")]), "this zip is a wrapper around 2 files: unzip it, then import them one at a time");
        assert_eq!(why(&[("course.zip", b"PK"), ("readme.txt", b"hi")]), "this zip is a wrapper around another file: unzip it, then import the file inside");
        let z = zip_of(&[(MANIFEST_PATH, b"<manifest><oops></manifest>")]);
        assert!(matches!(read(&Package::read(&z).unwrap()), Err(ImportError::BadManifest(_))));
        let z = zip_of(&[(MANIFEST_PATH, b"<html/>")]);
        assert!(matches!(read(&Package::read(&z).unwrap()), Err(ImportError::BadManifest(_))));
    }

    #[test]
    fn version_from_namespaces_when_schemaversion_absent() {
        let m = manifest(r#"<manifest xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_v1p3"><organizations><organization><title>T</title></organization></organizations></manifest>"#);
        assert_eq!(m.version, ScormVersion::V2004);
        let m = manifest(r#"<manifest><organizations><organization><title>T</title></organization></organizations></manifest>"#);
        assert_eq!(m.version, ScormVersion::V12);
    }
}
