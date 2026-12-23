use super::*;
use serde_json::json;

fn id(n: u32) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

const BODY: &str = r#"<p>Wear <strong>safety</strong> glasses.<br>See <a href="https://x.test/a?b=1&amp;c=2">the rules</a> &amp; more&nbsp;here.</p>"#;

fn course() -> Course {
    let block = |n: u32, kind: serde_json::Value| {
        let mut b = json!({ "id": id(n), "position": { "x": 0, "y": 0 }, "size": { "width": 100, "height": 40 } });
        b.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        b
    };
    serde_json::from_value(json!({
        "id": id(1),
        "metadata": { "title": { "en": "Safety 101" }, "language": "en", "supportedLocales": ["en"] },
        "scenes": [{ "id": id(2), "name": "Intro", "slides": [{
            "id": id(3), "name": "Welcome", "type": "content",
            "blocks": [
                block(4, json!({ "type": "text", "content": { "en": BODY } })),
                block(5, json!({ "type": "button", "label": { "en": "Next" } })),
                block(6, json!({ "type": "text", "content": { "es": "solo en español" } })),
            ]
        }] }]
    }))
    .unwrap()
}

fn es() -> LocaleKey {
    LocaleKey::try_from("es").unwrap()
}

/// What a translator's tool would send back: every `<source>` text turned
/// into a translation by `f`, keeping the markup as it is.
fn translate_xliff(file: &str, f: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = file;
    while let Some(a) = rest.find("<source>") {
        let b = rest[a..].find("</source>").unwrap() + a;
        out.push_str(&rest[..b + 9]);
        let inner = &rest[a + 8..b];
        out.push_str(&format!("<target>{}</target>", f(inner)));
        rest = &rest[b + 9..];
    }
    out.push_str(rest);
    out
}

#[test]
fn units_have_stable_ids_that_survive_moves_and_edits() {
    let c = course();
    let u = units(&c, None);
    assert_eq!(u.len(), 3, "title, text, button; the Spanish-only text has no source");
    let ids: Vec<&str> = u.iter().map(|u| u.id.as_str()).collect();
    assert!(ids.contains(&format!("{}.content", id(4)).as_str()), "{ids:?}");
    assert!(ids.contains(&format!("{}.label", id(5)).as_str()));
    assert!(ids.contains(&format!("{}.metadata.title", id(1)).as_str()));
    assert!(u.iter().find(|u| u.id.ends_with(".content")).unwrap().html);
    assert!(!u.iter().find(|u| u.id.ends_with(".label")).unwrap().html);

    // Add a slide before, edit the text, and the ids are the same.
    let mut json = serde_json::to_value(&c).unwrap();
    let slides = json["scenes"][0]["slides"].as_array_mut().unwrap();
    slides.insert(0, json!({ "id": id(9), "name": "New", "type": "content" }));
    json["scenes"][0]["slides"][1]["blocks"][0]["content"]["en"] = json!("<p>edited</p>");
    let moved: Course = serde_json::from_value(json).unwrap();
    let after: Vec<String> = units(&moved, None).into_iter().map(|u| u.id).collect();
    for u in &u {
        assert!(after.contains(&u.id), "{}", u.id);
    }
}

#[test]
fn xliff_round_trip_keeps_inline_markup_12_and_20() {
    for format in [Format::Xliff12, Format::Xliff20] {
        let c = course();
        let file = export(&c, Some(&es()), format);
        assert!(file.contains(if format == Format::Xliff12 { "<g id=\"" } else { "<pc id=\"" }), "{file}");
        assert!(!file.contains("<strong>"), "tags are codes, not markup in the file");
        // A translator changes the words, keeps the codes.
        let back = translate_xliff(&file, |s| s.replace("Wear", "Use").replace("glasses", "gafas").replace("Next", "Siguiente").replace("Safety 101", "Seguridad 101"));
        let done = import(&c, back.as_bytes(), None).unwrap();
        assert_eq!(done.report.imported, 3);
        assert_eq!(done.report.missing_count, 0);
        assert_eq!(done.report.changed_count, 0);
        let json = serde_json::to_value(&done.course).unwrap();
        let text = json["scenes"][0]["slides"][0]["blocks"][0]["content"]["es"].as_str().unwrap();
        // The same markup around the new words, links and entities intact.
        assert!(text.contains("Use <strong>safety</strong> gafas."), "{text}");
        assert!(text.contains("<br>"), "{text}");
        assert!(text.contains("href=\"https://x.test/a?b=1&amp;c=2\""), "{text}");
        assert!(text.contains("&amp; more"), "{text}");
        assert_eq!(json["scenes"][0]["slides"][0]["blocks"][1]["label"]["es"], "Siguiente");
        assert_eq!(json["metadata"]["title"]["es"], "Seguridad 101");
        assert_eq!(done.course.metadata.supported_locales.iter().map(|l| l.as_str()).collect::<Vec<_>>(), ["en", "es"]);
        // The source language is untouched.
        assert_eq!(json["scenes"][0]["slides"][0]["blocks"][0]["content"]["en"], BODY);
    }
}

#[test]
fn csv_round_trip_and_flags() {
    let c = course();
    let file = export(&c, Some(&es()), Format::Csv);
    assert!(file.starts_with('\u{feff}'));
    // Fill in two of three targets; one is left empty.
    let mut lines: Vec<String> = Vec::new();
    let t = csv::read(&file, 100).unwrap();
    assert_eq!(t.rows.len(), 3);
    for r in &t.rows {
        let target = if r.source == "Next" {
            "Siguiente".to_owned()
        } else if r.source.contains("safety") {
            r.source.replace("Wear", "Use")
        } else {
            String::new()
        };
        lines.push(format!("{},\"{}\",\"{}\",x", r.id, r.source.replace('"', "\"\""), target.replace('"', "\"\"")));
    }
    let text = format!("id,source (en),target (es),context\r\n{}\r\n", lines.join("\r\n"));
    let done = import(&c, text.as_bytes(), None).unwrap();
    assert_eq!(done.report.imported, 2);
    assert_eq!(done.report.missing_count, 1);
    assert_eq!(done.report.missing[0].id, format!("{}.metadata.title", id(1)));
    assert_eq!(done.report.locale, "es");
}

#[test]
fn flags_changed_source_and_unknown_ids() {
    let c = course();
    let file = export(&c, Some(&es()), Format::Xliff12);
    // The course changes after the export.
    let mut json = serde_json::to_value(&c).unwrap();
    json["scenes"][0]["slides"][0]["blocks"][1]["label"]["en"] = json!("Continue");
    let newer: Course = serde_json::from_value(json).unwrap();
    let back = translate_xliff(&file, |s| format!("x {s}"));
    let done = import(&newer, back.as_bytes(), None).unwrap();
    assert_eq!(done.report.changed_count, 1);
    assert_eq!(done.report.changed[0].id, format!("{}.label", id(5)));
    assert_eq!(done.report.imported, 3, "a stale translation is still brought in, and flagged");

    // An id the course doesn't have is reported, not applied.
    let stray = back.replace(&format!("{}.label", id(5)), "gone.label");
    let done = import(&c, stray.as_bytes(), None).unwrap();
    assert_eq!(done.report.unknown, vec!["gone.label".to_owned()]);
    assert_eq!(done.report.missing_count, 1);
}

#[test]
fn unfilled_copies_count_as_missing() {
    let c = course();
    let file = export(&c, Some(&es()), Format::Xliff20);
    // A tool that copies the source into the target and leaves it "initial".
    let back = translate_xliff(&file, |s| s.to_owned());
    let done = import(&c, back.as_bytes(), None).unwrap();
    assert_eq!(done.report.imported, 0);
    assert_eq!(done.report.missing_count, 3);
    assert_eq!(done.course, c);
}

#[test]
fn markup_the_source_never_had_is_refused() {
    let c = course();
    let file = export(&c, Some(&es()), Format::Xliff12);
    let back = translate_xliff(&file, |s| format!("{s}<x id=\"99\"/>"));
    let done = import(&c, back.as_bytes(), None).unwrap();
    assert_eq!(done.report.rejected_count, 1, "{:?}", done.report);
    assert!(done.report.rejected[0].0.ends_with(".content"));
    assert_eq!(done.report.imported, 2);
}

#[test]
fn csv_brings_no_markup_of_its_own() {
    let c = course();
    // A link the text doesn't have: left out, and the report says why.
    let t = format!("id,source,target\r\n{}.content,x,\"<p>hola <a href=\"\"https://evil.test\"\">aqui</a></p>\"\r\n", id(4));
    let done = import(&c, t.as_bytes(), Some(&es())).unwrap();
    assert_eq!((done.report.imported, done.report.rejected_count), (0, 1));
    assert!(done.report.rejected[0].1.contains("evil.test"), "{:?}", done.report);
    assert_eq!(done.course, c);
    // Its own link and formatting are kept.
    let t = format!("id,source,target\r\n{}.content,x,\"<p><strong>Lea</strong> <a href=\"\"https://x.test/a?b=1&amp;c=2\"\">las reglas</a></p>\"\r\n", id(4));
    let done = import(&c, t.as_bytes(), Some(&es())).unwrap();
    assert_eq!((done.report.imported, done.report.rejected_count), (1, 0), "{:?}", done.report);
    let json = serde_json::to_value(&done.course).unwrap();
    let text = json["scenes"][0]["slides"][0]["blocks"][0]["content"]["es"].as_str().unwrap();
    assert!(text.contains("<strong>Lea</strong>") && text.contains("href=\"https://x.test/a?b=1&amp;c=2\""), "{text}");
}

#[test]
fn a_translation_styled_in_the_studio_survives_a_table() {
    let mut json = serde_json::to_value(course()).unwrap();
    json["scenes"][0]["slides"][0]["blocks"][0]["content"]["es"] = json!("<p>Lea <em>todo</em></p>");
    let c: Course = serde_json::from_value(json).unwrap();
    let file = export(&c, Some(&es()), Format::Csv).replace("todo", "esto");
    let done = import(&c, file.as_bytes(), None).unwrap();
    assert_eq!(done.report.rejected_count, 0, "{:?}", done.report);
    let json = serde_json::to_value(&done.course).unwrap();
    assert_eq!(json["scenes"][0]["slides"][0]["blocks"][0]["content"]["es"], "<p>Lea <em>esto</em></p>");
}

#[test]
fn a_small_file_cannot_grow_into_a_huge_text() {
    let c = course();
    let file = export(&c, Some(&es()), Format::Xliff12);
    let link = file.split("ctype=\"link\"").next().and_then(|s| s.rsplit("<g id=\"").next()).and_then(|s| s.split('"').next()).unwrap().to_owned();
    let back = translate_xliff(&file, |_| format!("a{}", format!("<g id=\"{link}\"/>").repeat(200_000)));
    let done = import(&c, back.as_bytes(), None).unwrap();
    assert!(done.report.rejected.iter().any(|(_, why)| why.contains("much longer")), "{:?}", done.report);
}

#[test]
fn csv_scripts_are_refused() {
    let c = course();
    let t = format!("id,source,target\r\n{}.content,x,\"<p>hola</p><script>alert(1)</script><img src=x onerror=alert(1)>\"\r\n", id(4));
    let done = import(&c, t.as_bytes(), Some(&es())).unwrap();
    assert_eq!((done.report.imported, done.report.rejected_count), (0, 1));
    assert_eq!(done.course, c);
}

#[test]
fn plain_text_loses_control_and_override_characters_but_keeps_direction_marks() {
    let c = course();
    let t = format!("id,source,target\r\n{}.label,Next,\"a\u{202e}b\u{0}c\u{200f}d\"\r\n", id(5));
    let done = import(&c, t.as_bytes(), Some(&LocaleKey::try_from("ar").unwrap())).unwrap();
    let json = serde_json::to_value(&done.course).unwrap();
    assert_eq!(json["scenes"][0]["slides"][0]["blocks"][1]["label"]["ar"], "abc\u{200f}d");
}

#[test]
fn hostile_files_are_refused() {
    let c = course();
    let xxe = "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><xliff version=\"1.2\"><file source-language=\"en\" target-language=\"es\"><body><trans-unit id=\"a\"><source>&a;</source></trans-unit></body></file></xliff>";
    assert!(matches!(import(&c, xxe.as_bytes(), None), Err(TranslateError::Refused(_))));
    let bomb = "<?xml version=\"1.0\"?><!DOCTYPE l [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;&a;&a;\">]><xliff version=\"1.2\"/>";
    assert!(import(&c, bomb.as_bytes(), None).is_err());
    let deep = format!("<xliff version=\"1.2\">{}{}</xliff>", "<g>".repeat(5000), "</g>".repeat(5000));
    assert!(import(&c, deep.as_bytes(), Some(&es())).is_err());
    let big = vec![b'a'; MAX_FILE_BYTES + 1];
    assert!(matches!(import(&c, &big, Some(&es())), Err(TranslateError::TooLarge(_))));
    assert!(import(&c, b"<not-xliff/>", Some(&es())).is_err());
    assert!(import(&c, &[0xff, 0xfe, 0x00], Some(&es())).is_err());
}

#[test]
fn language_checks() {
    let c = course();
    let t = format!("id,source,target\r\n{}.label,Next,Siguiente\r\n", id(5));
    assert_eq!(import(&c, t.as_bytes(), None).err(), Some(TranslateError::NoLanguage));
    assert_eq!(import(&c, t.as_bytes(), Some(&LocaleKey::try_from("en").unwrap())).err(), Some(TranslateError::SameLanguage));
    let fr = "<xliff version=\"1.2\"><file source-language=\"fr\" target-language=\"es\"><body/></file></xliff>";
    assert!(matches!(import(&c, fr.as_bytes(), None), Err(TranslateError::WrongSource { .. })));
}

#[test]
fn a_second_import_replaces_the_first_and_one_language_courses_are_unchanged() {
    let c = course();
    // Exporting and not importing leaves the course as it was.
    let before = serde_json::to_string(&c).unwrap();
    let _ = export(&c, None, Format::Xliff12);
    assert_eq!(before, serde_json::to_string(&c).unwrap());
    let t = format!("id,source,target\r\n{}.label,Next,Uno\r\n", id(5));
    let one = import(&c, t.as_bytes(), Some(&es())).unwrap().course;
    let t2 = format!("id,source,target\r\n{}.label,Next,Dos\r\n", id(5));
    let two = import(&one, t2.as_bytes(), Some(&es())).unwrap().course;
    assert_eq!(serde_json::to_value(&two).unwrap()["scenes"][0]["slides"][0]["blocks"][1]["label"]["es"], "Dos");
    // Exporting for es now carries the earlier translation.
    let f = export(&one, Some(&es()), Format::Csv);
    assert!(f.contains("Uno"));
}

#[test]
fn import_is_linear_enough() {
    // 5,000 texts in a file read in well under a few seconds.
    let mut t = String::from("id,source,target\r\n");
    for i in 0..5000 {
        t.push_str(&format!("nope{i},a,b\r\n"));
    }
    let start = std::time::Instant::now();
    let done = import(&course(), t.as_bytes(), Some(&es())).unwrap();
    assert_eq!(done.report.unknown_count, 5000);
    assert_eq!(done.report.unknown.len(), MAX_LISTED);
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn a_package_per_language() {
    let c = course();
    let t = format!("id,source,target\r\n{}.label,Next,Siguiente\r\n", id(5));
    let two = import(&c, t.as_bytes(), Some(&es())).unwrap().course;
    let spanish = two.for_language(&es()).unwrap();
    let json = serde_json::to_value(&spanish).unwrap();
    let blocks = &json["scenes"][0]["slides"][0]["blocks"];
    assert_eq!(blocks[1]["label"], serde_json::json!({ "es": "Siguiente" }));
    // Not translated yet: the course's own words stand in.
    assert_eq!(blocks[0]["content"], serde_json::json!({ "es": BODY }));
    assert_eq!(spanish.metadata.language, es());
    assert_eq!(spanish.metadata.supported_locales, vec![es()]);
    // The original is as it was, still in two languages.
    assert_eq!(serde_json::to_value(&two).unwrap()["scenes"][0]["slides"][0]["blocks"][1]["label"]["en"], "Next");
    // A course in one language packaged in its own language is the same course.
    let en = LocaleKey::try_from("en").unwrap();
    assert_eq!(serde_json::to_value(c.for_language(&en).unwrap()).unwrap(), serde_json::to_value(&c).unwrap());
}

#[test]
fn one_text_is_translated_at_a_time() {
    let c = course();
    let find = |c: &Course, id: &str| units(c, Some(&es())).into_iter().find(|u| u.id == id).unwrap();
    let label = format!("{}.label", id(5));

    // Plain text, there and back out again.
    let two = set_text(&c, &es(), &label, " Siguiente ").unwrap();
    assert_eq!(find(&two, &label).target.as_deref(), Some("Siguiente"));
    assert!(two.metadata.supported_locales.contains(&es()));
    assert_eq!(find(&set_text(&two, &es(), &label, "  ").unwrap(), &label).target, None);

    // Rich text with tags inside it keeps the ones it has, and gets no others.
    let body = units(&c, None).into_iter().find(|u| u.source == BODY).unwrap();
    assert!(draft(&body).tags);
    let same = set_text(&c, &es(), &body.id, BODY).unwrap();
    assert_eq!(draft(&find(&same, &body.id)).text, find(&same, &body.id).target.unwrap());
    assert!(set_text(&c, &es(), &body.id, "<p>Hola <a href=\"https://evil.example\">aquí</a></p>").is_err());

    // Not the course's own language, nor a text it doesn't have, nor one too long.
    assert_eq!(set_text(&c, &c.metadata.language, &label, "x").unwrap_err(), TranslateError::SameLanguage);
    assert!(set_text(&c, &es(), "nothing", "x").is_err());
    assert!(set_text(&c, &es(), &label, &"x".repeat(200_000)).is_err());
}

#[test]
fn a_single_run_is_edited_without_its_tags() {
    let unit = |source: &str, target: Option<&str>| Unit {
        id: "u".into(),
        source: source.into(),
        target: target.map(Into::into),
        html: true,
        context: String::new(),
        parent: String::new(),
        max: 1000,
    };
    let of = |s: &str, t: Option<&str>| {
        let d = draft(&unit(s, t));
        (d.text, d.tags)
    };
    assert_eq!(of("<p><b>Hello</b></p>", None), (String::new(), false));
    assert!(of("<p><b>Hello</b></p>", Some("<p><b>Hola &amp; adi&oacute;s</b></p>")).1, "an entity it can't read is shown as written");
    assert_eq!(of("<p><b>Hello</b></p>", Some("<p><b>Hola &amp; ya</b></p>")), ("Hola & ya".into(), false));
    assert_eq!(of("<p>Hello</p>", Some("<h1>Hola</h1>")), ("<h1>Hola</h1>".into(), true));
    assert!(of("<p>Hello <b>you</b></p>", None).1);
    assert!(of("<p>One</p><p>Two</p>", None).1);
    // What is typed is words: a tag in it is shown, not used.
    assert_eq!(inline::in_tags("<p>", "a < b <script>", "</p>"), "<p>a &lt; b &lt;script&gt;</p>");
}
