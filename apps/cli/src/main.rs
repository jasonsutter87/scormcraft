//! `scormcraft` command-line tool.

use scormcraft_cli::{mcp, narrate, pack, review_doc, theme};

use std::process::ExitCode;

use scormcraft_core::schema::{Course, CourseError};

const USAGE: &str = "usage:
  scormcraft validate <course.json>...
  scormcraft narrate <course.json> <narration.json> -o <course.zip>
  scormcraft voices <folder>   (download the speech model narrate uses, 360 MB)
  scormcraft theme <course.json> <pack/theme.json> [--colorway <id>] -o <out.json>
  scormcraft theme check <pack.scormcrafttheme | pack-folder>...
  scormcraft theme pack <pack-folder> [-o <out.scormcrafttheme>]
  scormcraft review <course folder | course.json> -o <review.pdf | review.docx> [--parts <list>] [--language <locale>]
      (a handout for reviewers; parts: pictures,text,notes,narration,alt-text,triggers,layers,questions; default all)
  scormcraft mcp      (a Model Context Protocol server on stdin/stdout, for AI assistants)";

fn main() -> ExitCode {
    scormcraft_core::compat::adopt_legacy_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first() {
        Some((cmd, files)) if cmd == "validate" && !files.is_empty() => validate(files),
        Some((cmd, rest)) if cmd == "review" => review(rest),
        Some((cmd, rest)) if cmd == "mcp" && rest.is_empty() => mcp::run(),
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
        Some((cmd, rest)) if cmd == "voices" => match rest {
            [dir] if !dir.starts_with('-') => match narrate::download_voices(dir) {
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

/// `review <course> -o <file> [--parts a,b] [--language xx]`.
fn review(args: &[String]) -> ExitCode {
    let (mut course, mut out, mut parts, mut language) = (None, None, None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-o" => out = it.next(),
            "--parts" => parts = it.next(),
            "--language" => language = it.next(),
            a if !a.starts_with('-') && course.is_none() => course = Some(a),
            _ => return usage(),
        }
    }
    let (Some(course), Some(out)) = (course, out) else { return usage() };
    let parts = match parts.map_or(Ok(scormcraft_export::Parts::default()), |p| scormcraft_export::Parts::parse(p)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match review_doc::run(course, out, &parts, language.map(String::as_str)) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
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

fn describe(e: &CourseError) -> String {
    match e {
        CourseError::Invalid(errs) => errs.0.iter().map(|i| format!("      {i}")).collect::<Vec<_>>().join("\n"),
        other => format!("      {other}"),
    }
}
