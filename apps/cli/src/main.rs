//! `scormcraft` command-line tool.

use scormcraft_cli::terminal::{complain, error, one_line, say};
use scormcraft_cli::{mcp, narrate, pack, review_doc, theme, video};

use scormcraft_core::Id;
use std::process::ExitCode;

use scormcraft_core::schema::{Course, CourseError};

const USAGE: &str = "usage:
  scormcraft validate <course.json>...
  scormcraft narrate <course.json> <narration.json> -o <course.zip>
  scormcraft voices <folder>   (download the speech model narrate uses, 360 MB)
  scormcraft listener <folder> [--quick]   (download what a server makes subtitles from a recording with:
      224 MB, or 73 MB with --quick, which is faster and less exact)
  scormcraft theme <course.json> <pack/theme.json> [--colorway <id>] -o <out.json>
  scormcraft theme check <pack.scormcrafttheme | pack-folder>...
  scormcraft theme pack <pack-folder> [-o <out.scormcrafttheme>]
  scormcraft review <course folder | course.json> -o <review.pdf | review.docx> [--parts <list>] [--language <locale>]
      (a handout for reviewers; parts: pictures,text,notes,narration,alt-text,triggers,layers,questions; default all)
  scormcraft video <course folder | course.json> -o <course.mp4> [--size 720|1080] [--captions file|burnt|none]
                   [--language <locale>] [--seconds <n>] [--answers shown|right|wrong] [--pick <id>=<id>]...
      (plays the course start to finish into a video; --seconds is how long a slide without narration stays;
       --answers answers the questions; --pick takes one choice of a question, or one way on from a slide)
  scormcraft video <course folder | course.json> --choices      (lists what --pick can choose)
  scormcraft mcp      (a Model Context Protocol server on stdin/stdout, for AI assistants)";

fn done(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            complain(&error(&e));
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    scormcraft_core::compat::adopt_legacy_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first() {
        Some((cmd, files)) if cmd == "validate" && !files.is_empty() => validate(files),
        Some((cmd, rest)) if cmd == "review" => review(rest),
        Some((cmd, rest)) if cmd == "video" => record(rest),
        Some((cmd, rest)) if cmd == "mcp" && rest.is_empty() => mcp::run(),
        Some((cmd, rest)) if cmd == "narrate" => match rest {
            [course, script, flag, out] if flag == "-o" => match narrate::run(course, script, out) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    complain(&error(&e));
                    ExitCode::FAILURE
                }
            },
            _ => usage(),
        },
        Some((cmd, rest)) if cmd == "voices" => match rest {
            [dir] if !dir.starts_with('-') => done(narrate::download_voices(dir)),
            _ => usage(),
        },
        Some((cmd, rest)) if cmd == "listener" => match rest {
            [dir] if !dir.starts_with('-') => done(narrate::download_listener(dir, false)),
            [dir, flag] if !dir.starts_with('-') && flag == "--quick" => done(narrate::download_listener(dir, true)),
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
                    complain(&error(&e));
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
                    complain(&error(&e));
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
            complain(&error(&e));
            return ExitCode::from(2);
        }
    };
    match review_doc::run(course, out, &parts, language.map(String::as_str)) {
        Ok(said) => {
            say(&said);
            ExitCode::SUCCESS
        }
        Err(e) => {
            complain(&error(&e));
            ExitCode::FAILURE
        }
    }
}

/// `video <course> -o <file.mp4> [--size n] [--captions how] [--language xx] [--seconds n]
/// [--answers how] [--pick id=id]...`, or `video <course> --choices`.
fn record(args: &[String]) -> ExitCode {
    let (mut course, mut out) = (None, None);
    let mut options = video::Options::default();
    let mut list = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let ok = match arg.as_str() {
            "-o" => {
                out = it.next();
                out.is_some()
            }
            "--size" => it.next().and_then(|s| video::Size::parse(s)).map(|s| options.size = s).is_some(),
            "--captions" => it.next().and_then(|s| video::Captions::parse(s)).map(|c| options.captions = c).is_some(),
            "--language" => it.next().map(|l| options.language = Some(l.clone())).is_some(),
            "--seconds" => it.next().and_then(|s| s.parse().ok()).map(|s| options.seconds = Some(s)).is_some(),
            "--answers" => it.next().and_then(|s| video::answers::Answers::parse(s)).map(|a| options.choices.answers = a).is_some(),
            "--pick" => it
                .next()
                .and_then(|s| s.split_once('='))
                .and_then(|(a, b)| Some((Id::try_from(a).ok()?, Id::try_from(b).ok()?)))
                .map(|(a, b)| options.choices.picks.insert(a, b))
                .is_some(),
            "--choices" => {
                list = true;
                true
            }
            a if !a.starts_with('-') && course.is_none() => {
                course = Some(a);
                true
            }
            _ => false,
        };
        if !ok {
            return usage();
        }
    }
    let made = match (course, out) {
        (Some(course), None) if list => video::list_choices(course),
        (Some(course), Some(out)) if !list => video::run(course, out, &options),
        _ => return usage(),
    };
    match made {
        Ok(said) => {
            say(&said);
            ExitCode::SUCCESS
        }
        Err(e) => {
            complain(&error(&e));
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    complain(USAGE);
    ExitCode::from(2)
}

fn validate(files: &[String]) -> ExitCode {
    let mut failed = false;
    for path in files {
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|json| Course::from_json(&json).map_err(|e| describe(&e)));
        match result {
            Ok(course) => say(&format!("ok    {path} ({} slides)", course.slides().count())),
            Err(msg) => {
                failed = true;
                say(&format!("FAIL  {path}\n{msg}"));
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn describe(e: &CourseError) -> String {
    match e {
        CourseError::Invalid(errs) => errs.0.iter().map(|i| format!("      {}", one_line(&i.to_string()))).collect::<Vec<_>>().join("\n"),
        other => format!("      {}", one_line(&other.to_string())),
    }
}
