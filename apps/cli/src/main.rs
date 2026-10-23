//! `podium` command-line tool.

use std::process::ExitCode;

use podium_core::schema::{Course, CourseError};

const USAGE: &str = "usage: podium validate <course.json>...";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first() {
        Some((cmd, files)) if cmd == "validate" && !files.is_empty() => validate(files),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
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

fn describe(e: &CourseError) -> String {
    match e {
        CourseError::Invalid(errs) => errs.0.iter().map(|i| format!("      {i}")).collect::<Vec<_>>().join("\n"),
        other => format!("      {other}"),
    }
}
