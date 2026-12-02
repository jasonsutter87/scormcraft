//! Import `.story` files and report what came over.
//!
//! `cargo run -p scormcraft-story --example import -- a.story [b.story ...] [--json out-dir]`
//!
//! Prints, per file, the slide and block counts, the media handed back and
//! every import note. With `--json`, also writes each course as JSON there.

use std::path::PathBuf;

use scormcraft_core::Validate;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.iter().position(|a| a == "--json").map(|i| {
        let dir = PathBuf::from(args.remove(i + 1));
        args.remove(i);
        std::fs::create_dir_all(&dir).expect("create output dir");
        dir
    });
    for path in args {
        println!("== {path}");
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                println!("   cannot read: {e}");
                continue;
            }
        };
        match scormcraft_story::import(&bytes) {
            Err(e) => println!("   FAILED: {e}"),
            Ok(i) => {
                let json = serde_json::to_value(&i.course).expect("course serializes");
                let slides: Vec<&serde_json::Value> = json["scenes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|s| s["slides"].as_array().into_iter().flatten())
                    .collect();
                println!(
                    "   {} slide(s), {} media file(s), {} note(s)",
                    slides.len(),
                    i.assets.len(),
                    i.notes.len()
                );
                for n in &i.notes {
                    println!("   - {n}");
                }
                if let Err(e) = i.course.check() {
                    println!("   INVALID: {e:?}");
                }
                if let Some(dir) = &out {
                    let name = PathBuf::from(&path)
                        .file_stem()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    std::fs::write(
                        dir.join(format!("{name}.json")),
                        serde_json::to_string_pretty(&json).unwrap(),
                    )
                    .unwrap();
                }
            }
        }
    }
}
