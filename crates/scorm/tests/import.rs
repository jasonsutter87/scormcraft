//! End to end through the public API only: a package in, a course out, the
//! uploaded assets swapped in with `resolve`.

use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use scormcraft_scorm::{import, resolve, ImportError, ImportKind, ScormVersion};

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const MANIFEST_2004: &str = r#"<?xml version="1.0"?>
<manifest xmlns="http://www.imsglobal.org/xsd/imscp_v1p1" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_v1p3" xmlns:imsss="http://www.imsglobal.org/xsd/imsss">
 <metadata><schema>ADL SCORM</schema><schemaversion>2004 4th Edition</schemaversion></metadata>
 <organizations default="org"><organization identifier="org"><title>Onboarding</title>
  <item identifier="i1" identifierref="r1"><title>Welcome</title></item>
  <item identifier="i2" identifierref="r2"><title>Interactive demo</title></item>
  <item identifier="i3" identifierref="r3"><title>Check</title></item>
 </organization></organizations>
 <resources>
  <resource identifier="r1" type="webcontent" adlcp:scormType="sco" href="content/welcome.html"><file href="content/welcome.html"/></resource>
  <resource identifier="r2" type="webcontent" adlcp:scormType="sco" href="content/demo/index.html"><file href="content/demo/index.html"/></resource>
  <resource identifier="r3" type="imsqti_item_xmlv2p1" href="quiz/q1.xml"><file href="quiz/q1.xml"/></resource>
 </resources>
</manifest>"#;

const QUESTION: &str = r#"<assessmentItem identifier="q1" title="Safety">
 <responseDeclaration identifier="R" cardinality="single"><correctResponse><value>yes</value></correctResponse></responseDeclaration>
 <itemBody><choiceInteraction responseIdentifier="R"><prompt>Wear a helmet?</prompt>
  <simpleChoice identifier="yes">Yes</simpleChoice><simpleChoice identifier="no">No</simpleChoice></choiceInteraction></itemBody></assessmentItem>"#;

fn package() -> Vec<u8> {
    zip(&[
        ("imsmanifest.xml", MANIFEST_2004.as_bytes()),
        ("content/welcome.html", b"<html><body><h1>Welcome</h1><p>Glad you are here.</p><img src=\"../img/logo.png\" alt=\"Logo\"></body></html>"),
        ("content/demo/index.html", b"<html><head><script src=\"app.js\"></script></head><body><div id=\"app\"></div></body></html>"),
        ("content/demo/app.js", b"document.getElementById('app').textContent='hi'"),
        ("img/logo.png", b"\x89PNG"),
        ("quiz/q1.xml", QUESTION.as_bytes()),
    ])
}

#[test]
fn converts_a_mixed_package_and_resolves_assets() {
    let mut imported = import(&package()).unwrap();
    assert_eq!(imported.kind, ImportKind::Converted);
    assert_eq!(imported.scorm_version, Some(ScormVersion::V2004));
    assert_eq!(imported.course.scenes.len(), 1);
    assert_eq!(imported.course.slides().count(), 3);

    let names: Vec<&str> = imported.assets.iter().map(|a| a.name.as_str()).collect();
    assert!(names.contains(&"logo.png") && names.contains(&"app.js"), "{names:?}");

    let mut media = BTreeMap::new();
    let mut urls = BTreeMap::new();
    for (i, a) in imported.assets.iter().enumerate() {
        media.insert(a.placeholder.clone(), format!("uploads/{i}/{}", a.name));
        urls.insert(a.placeholder.clone(), format!("https://cdn.example/{i}/{}", a.name));
    }
    resolve(&mut imported.course, &media, &urls).unwrap();

    let json = serde_json::to_string(&imported.course).unwrap();
    assert!(!json.contains("scorm-import/"), "every placeholder is replaced");
    assert!(json.contains("uploads/") && json.contains("https://cdn.example/"));
}

#[test]
fn rejects_what_is_not_a_package() {
    assert!(matches!(import(b"plain text"), Err(ImportError::NotAZip(_))));
    assert!(matches!(import(&zip(&[("readme.txt", b"hi")])), Err(ImportError::NoManifest)));
    assert!(matches!(import(&zip(&[("../evil.txt", b"x")])), Err(ImportError::UnsafePath(_))));
}
