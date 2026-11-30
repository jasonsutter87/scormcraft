//! Package a course file for an LMS, to try an export without a server:
//! `cargo run -p scormcraft-export --example export_course -- course.json player-dir out.zip [scorm12|scorm2004]`.
//! Media the course refers to is looked for in `media/` next to the course.

use std::path::{Path, PathBuf};

use scormcraft_core::schema::Course;
use scormcraft_export::{export_scorm, Version};

fn files(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in std::fs::read_dir(dir).expect("player dir") {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if entry.file_type().unwrap().is_dir() {
            files(&entry.path(), &path, out);
        } else if !path.starts_with('.') {
            out.push((path, std::fs::read(entry.path()).unwrap()));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, course, player, out] = &args[..4] else { panic!("usage: export_course course.json player-dir out.zip [scorm12|scorm2004]") };
    let version = args.get(4).and_then(|v| Version::parse(v)).unwrap_or(Version::Scorm12);
    let course_path = PathBuf::from(course);
    let course = Course::from_json(&std::fs::read_to_string(&course_path).unwrap()).unwrap();
    let mut player_files = Vec::new();
    files(Path::new(player), "", &mut player_files);
    let root = course_path.parent().unwrap_or(Path::new(".")).to_owned();
    let zip = export_scorm(&course, |src| std::fs::read(root.join(src.as_str())).ok(), &player_files, version).unwrap();
    std::fs::write(out, zip).unwrap();
}
