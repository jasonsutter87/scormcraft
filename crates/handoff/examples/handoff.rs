//! `cargo run -p scormcraft-handoff --example handoff -- course.json|file.story out.story|out.pptx`
//!
//! Writes a course, or a Storyline file read by our importer, as a project for
//! Storyline or PowerPoint, and says what couldn't be carried over.

use std::collections::HashMap;

use scormcraft_handoff::Tool;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = args.as_slice() else { panic!("two files: what to read and what to write") };
    let bytes = std::fs::read(from).expect("the file to read");
    let (course, files) = if from.ends_with(".story") {
        let i = scormcraft_story::import(&bytes).expect("a Storyline file");
        let files: HashMap<String, Vec<u8>> = i.assets.into_iter().map(|a| (a.placeholder, a.bytes)).collect();
        (i.course, files)
    } else {
        (serde_json::from_slice(&bytes).expect("a course"), HashMap::new())
    };
    let tool = if to.ends_with(".pptx") { Tool::PowerPoint } else { Tool::Storyline };
    let made = scormcraft_handoff::export(&course, tool, |src| files.get(src.as_str()).cloned()).expect("the file");
    std::fs::write(to, &made.bytes).expect("the file to write");
    println!("{} bytes", made.bytes.len());
    for n in made.notes {
        println!("- {n}");
    }
}
