//! `scormcraft` command-line tool.

mod narrate;
mod pack;
mod theme;

use std::process::ExitCode;

use scormcraft_core::schema::{Course, CourseError};
use scormcraft_lectern_import::{import, ImportError};

const USAGE: &str = "usage:
  scormcraft validate <course.json>...
  scormcraft import <lectern.json> [-o <out.json>]
  scormcraft narrate <course.json> <narration.json> -o <course.zip>
  scormcraft theme <course.json> <pack/theme.json> [--colorway <id>] -o <out.json>
  scormcraft theme check <pack.scormcrafttheme | pack-folder>...
  scormcraft theme pack <pack-folder> [-o <out.scormcrafttheme>]";

fn main() -> ExitCode {
    scormcraft_core::compat::adopt_legacy_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first() {
        Some((cmd, files)) if cmd == "validate" && !files.is_empty() => validate(files),
        Some((cmd, rest)) if cmd == "import" => match rest {
            [input] => import_file(input, None),
            [input, flag, out] if flag == "-o" => import_file(input, Some(out)),
            _ => usage(),
        },
        Some((cmd, rest)) if cmd == "narrate" => match rest {
            [course, script, flag, out] if flag == "-o" => match narrate::run(course, script, out) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            },
            _ => usage(),
        },
        Some((cmd, rest)) if cmd == "theme" && rest.first().is_some_and(|s| s == "check") => match &rest[1..] {
            [] => usage(),
            paths => pack::check(paths),
        },
        Some((cmd, rest)) if cmd == "theme" && rest.first().is_some_and(|s| s == "pack") => {
            let result = match &rest[1..] {
                [dir] => pack::pack(dir, None),
                [dir, flag, out] if flag == "-o" => pack::pack(dir, Some(out)),
                _ => return usage(),
            };
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some((cmd, rest)) if cmd == "theme" => {
            let (course, pack, colorway, out) = match rest {
                [c, p, f, o] if f == "-o" => (c, p, None, o),
                [c, p, w, id, f, o] if w == "--colorway" && f == "-o" => (c, p, Some(id.as_str()), o),
                _ => return usage(),
            };
            match theme::run(course, pack, colorway, out) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn validate(files: &[String]) -> ExitCode {
    let mut failed = false;
    for path in files {
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|json| Course::from_json(&json).map_err(|e| describe(&e)));
        match result {
            Ok(course) => println!("ok    {path} ({} slides)", course.slides().count()),
            Err(msg) => {
                failed = true;
                println!("FAIL  {path}\n{msg}");
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Convert a Lectern course, print what changed, and write the result to
/// `out` (or stdout).
fn import_file(input: &str, out: Option<&str>) -> ExitCode {
    let json = match std::fs::read_to_string(input) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::FAILURE;
        }
    };
    match import(&json) {
        Ok(result) => {
            for n in &result.notes {
                eprintln!("note  {n}");
            }
            let doc = serde_json::to_string_pretty(&result.course).expect("course serializes");
            match out {
                Some(path) => {
                    if let Err(e) = std::fs::write(path, doc) {
                        eprintln!("{path}: {e}");
                        return ExitCode::FAILURE;
                    }
                    eprintln!("ok    {input} -> {path} ({} slides)", result.course.slides().count());
                }
                None => println!("{doc}"),
            }
            ExitCode::SUCCESS
        }
        Err(ImportError::Invalid { error, notes }) => {
            for n in &notes {
                eprintln!("note  {n}");
            }
            eprintln!("FAIL  {input}: converted, but still invalid\n{}", describe(&error));
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("FAIL  {input}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn describe(e: &CourseError) -> String {
    match e {
        CourseError::Invalid(errs) => errs.0.iter().map(|i| format!("      {i}")).collect::<Vec<_>>().join("\n"),
        other => format!("      {other}"),
    }
}
