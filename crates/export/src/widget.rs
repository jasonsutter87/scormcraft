//! A course to show inside another web app: the course's folder with the page
//! that plays it, the files the app opens it with, and a page that does so.
//! See sdk/embed.

use scormcraft_core::schema::Course;
use scormcraft_embed::{APP, FRAME};

/// The browser's own margin around the slide: the dialog's title, and the
/// player's bar.
const AROUND: u32 = 130;

/// `package` is the course's own files, from the course's folder.
pub fn around(course: &Course, package: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let language = course.metadata.language.as_str();
    let title = course.metadata.title.resolve(language, language).unwrap_or_default().trim();
    let title = if title.is_empty() { "Course" } else { title };
    let folder = folder(title);
    let mut out: Vec<(String, Vec<u8>)> = vec![("example.html".into(), example(course, title, &folder).into_bytes()), ("README.txt".into(), readme(&folder).into_bytes())];
    out.extend(APP.iter().map(|(name, text)| (format!("embed/{name}"), text.as_bytes().to_vec())));
    for (name, _, text) in FRAME {
        // The app's script reads one of these too.
        out.push((format!("embed/frame/{name}"), text.as_bytes().to_vec()));
        out.push((format!("courses/{name}"), text.as_bytes().to_vec()));
    }
    out.extend(package.into_iter().map(|(path, bytes)| (format!("courses/{folder}/{path}"), bytes)));
    out
}

/// The course's folder, from its title: letters, digits and dashes.
fn folder(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() == 60 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "course".into() } else { out.to_owned() }
}

/// Text as a JavaScript string that is safe inside a `<script>` too.
fn js(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default().replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn example(course: &Course, title: &str, folder: &str) -> String {
    let (name, language) = (html(title), html(course.metadata.language.as_str()));
    // A wide course has the dialog's own size. An upright one gets its shape.
    let stage = &course.stage_size;
    let size = if stage.height > stage.width { format!("\n    size: {{ width: {}, height: {} }},", stage.width, stage.height + AROUND) } else { String::new() };
    format!(
        r#"<!doctype html>
<html lang="{language}">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{name}</title>
<style>body {{ font: 18px/1.5 system-ui, sans-serif; margin: 3rem auto; max-width: 34rem; padding: 0 1rem }} button {{ font: inherit; padding: .7em 1.2em }}</style>
<h1>{name}</h1>
<p><button type="button" id="open">Open</button></p>
<p id="result" role="status"></p>
<script type="module">
  import {{ openCourse }} from './embed/index.js';

  // Your app keeps this for each learner, in place of the browser's storage.
  const PLACE = {place};
  document.getElementById('open').onclick = () => openCourse({{
    frame: './courses/scormcraft-frame.html',
    // Only for a course you trust, as here: in your app, give the courses an address
    // of their own and leave this out.
    sameOrigin: true,
    course: {course},
    title: {title},{size}
    load: () => JSON.parse(localStorage.getItem(PLACE)),
    save: (saved) => localStorage.setItem(PLACE, JSON.stringify(saved)),
    onClose: (result) => {{ document.getElementById('result').textContent = result ? JSON.stringify(result) : ''; }},
  }});
</script>
</html>
"#,
        place = js(&format!("course:{folder}")),
        course = js(&format!("{folder}/")),
        title = js(title),
    )
}

fn readme(folder: &str) -> String {
    format!(
        "This course, ready to show inside your own web app.\n\n\
         example.html       a page that opens it. Put this whole folder on any web\n\
         \x20                  server to try it; it doesn't open from a file.\n\
         embed/             copy this into your app, and call openCourse as\n\
         \x20                  example.html does. embed/README.md has every option.\n\
         courses/           goes on your web server, best at an address of its own\n\
         \x20                  such as courses.example.com.\n\
         courses/{folder}/\n\
         \x20                  the course. For another course, put its folder beside it.\n\n\
         Your app gets the learner's place to keep, and the result: completed, passed\n\
         and score. No LMS is needed.\n\n\
         To change the course, import this file into SCORMCraft.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(title: &str) -> Course {
        let lesson = serde_json::json!({ "title": title, "hook": { "title": "Hook" }, "cards": [{ "title": "One" }] });
        scormcraft_templates::cards::course(lesson).unwrap()
    }

    #[test]
    fn everything_an_app_needs_is_there_and_it_imports_again() {
        let course = cards("Strong & </script>\u{2028}pass");
        let player = vec![("index.html".to_owned(), b"<html><head></head><body></body></html>".to_vec())];
        let zip = crate::export_scorm(&course, |_| None, &player, crate::Version::Embed).unwrap();
        let files = around(&course, vec![("imsmanifest.xml".into(), Vec::new())]);
        let get = |p: &str| files.iter().find(|(n, _)| n == p).map(|(_, b)| String::from_utf8(b.clone()).unwrap()).unwrap_or_else(|| panic!("{p}"));
        for p in ["README.txt", "embed/index.js", "embed/frame/record.js", "courses/scormcraft-frame.html", "courses/strong-script-pass/imsmanifest.xml"] {
            get(p);
        }
        let page = get("example.html");
        assert_eq!(page.matches("</script>").count(), 1, "{page}");
        assert!(page.contains("size: { width: 400, height: 850 }") && page.contains("Strong &amp; &lt;/script&gt;"));
        let back = scormcraft_scorm::import(&zip).unwrap().course;
        assert_eq!(back.slides().count(), course.slides().count());
        assert_eq!(back.metadata.title, course.metadata.title);
    }

    #[test]
    fn a_folder_is_always_a_plain_name() {
        assert_eq!(folder("../../Étude: Fire  Safety!"), "tude-fire-safety");
        assert_eq!(folder("日本語"), "course");
    }
}
