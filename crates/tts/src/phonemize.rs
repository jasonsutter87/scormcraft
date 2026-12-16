//! Text to IPA phonemes, using the `espeak-ng` program: for languages other
//! than English, and for English where its dictionaries aren't installed.
//!
//! espeak-ng drops punctuation, but Kokoro reads pauses and intonation from
//! it. So each run of words is phonemized on its own and the marks from
//! [`text::pieces`](crate::text::pieces) are put back between the runs.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::error::TtsError;
use crate::text::{pieces, Piece};

/// Where to look for `espeak-ng` when it isn't on `PATH` (a server started
/// by a service manager often has a short one).
const FALLBACK_DIRS: &[&str] = if cfg!(windows) { &["C:\\Program Files\\eSpeak NG"] } else { &["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] };

/// Phonemes for one sentence, marks included.
///
/// `language` is an espeak-ng voice such as `en-us`.
pub(crate) fn phonemize_sentence(sentence: &str, language: &str) -> Result<String, TtsError> {
    let mut out = String::new();
    for piece in pieces(sentence) {
        match piece {
            Piece::Words(words) => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&adapt(&ipa(&words, language)?, language));
            }
            Piece::Mark(mark) => out.push(mark),
        }
    }
    Ok(out)
}

/// One word the English dictionaries don't have, if espeak-ng can say it.
pub(crate) fn phonemize_word(word: &str, language: &str) -> Option<String> {
    ipa(word, language).ok().map(|s| adapt(&s, language)).filter(|s| !s.is_empty())
}

/// Run espeak-ng on `text`, passed on its standard input.
fn ipa(text: &str, language: &str) -> Result<String, TtsError> {
    let program = espeak_path();
    let mut command = Command::new(&program);
    command.args(["-q", "--ipa", "-v", language]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up over the app.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| TtsError::Phonemizer(format!("couldn't run {}: {e}; install espeak-ng", program.display())))?;
    let mut stdin = child.stdin.take().ok_or_else(|| TtsError::Phonemizer("no stdin".into()))?;
    // Written from another thread so a long text can't fill both pipes.
    let input = text.to_owned();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().map_err(|e| TtsError::Phonemizer(e.to_string()))?;
    let _ = writer.join();
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        return Err(TtsError::Phonemizer(format!("exit {}: {}", output.status, why.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
}

/// `SCORMCRAFT_ESPEAK` if set, else `espeak-ng` from `PATH`, else the usual
/// install directories.
fn espeak_path() -> PathBuf {
    installed_espeak().unwrap_or_else(|| format!("espeak-ng{}", std::env::consts::EXE_SUFFIX).into())
}

/// Whether espeak-ng is on this computer.
pub(crate) fn has_espeak() -> bool {
    installed_espeak().is_some()
}

fn installed_espeak() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SCORMCRAFT_ESPEAK").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    let name = format!("espeak-ng{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).filter(|d| d.is_absolute()).chain(FALLBACK_DIRS.iter().map(PathBuf::from)).map(|d| d.join(&name)).find(|p| p.is_file())
}

/// Clean espeak-ng's IPA up for Kokoro: drop language-switch tags, and for
/// English write diphthongs as the single letters Kokoro was trained on.
fn adapt(ipa: &str, language: &str) -> String {
    let mut s = strip_language_tags(ipa).replace(['_', '\u{200d}'], "");
    if language.starts_with("en") {
        const DIPHTHONGS: &[(&str, &str)] =
            &[("e\u{026a}", "A"), ("a\u{026a}", "I"), ("a\u{028a}", "W"), ("\u{0254}\u{026a}", "Y"), ("d\u{0292}", "\u{02a4}"), ("t\u{0283}", "\u{02a7}")];
        for (from, to) in DIPHTHONGS {
            s = s.replace(from, to);
        }
        let (from, to) = if language == "en-gb" { ("\u{0259}\u{028a}", "Q") } else { ("o\u{028a}", "O") };
        s = s.replace(from, to);
    }
    s
}

/// espeak-ng marks a switch of language as `(fr)`.
fn strip_language_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let tag_end = rest[open..].find(')').map(|i| open + i);
        match tag_end {
            Some(close) if rest[open + 1..close].chars().all(|c| c.is_ascii_alphabetic() || c == '-') => {
                out.push_str(&rest[..open]);
                rest = &rest[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_diphthongs_become_kokoro_letters() {
        assert_eq!(adapt("h\u{0259}l\u{02c8}o\u{028a}", "en-us"), "h\u{0259}l\u{02c8}O");
        assert_eq!(adapt("h\u{0259}l\u{02c8}\u{0259}\u{028a}", "en-gb"), "h\u{0259}l\u{02c8}Q");
        assert_eq!(adapt("\u{02c8}e\u{026a} \u{02c8}a\u{026a} \u{02c8}a\u{028a} b\u{02c8}\u{0254}\u{026a}", "en-us"), "\u{02c8}A \u{02c8}I \u{02c8}W b\u{02c8}Y");
        assert_eq!(adapt("d\u{0292}\u{02c8}\u{028c}mp t\u{0283}\u{02c8}\u{025b}\u{0259}", "en-us"), "\u{02a4}\u{02c8}\u{028c}mp \u{02a7}\u{02c8}\u{025b}\u{0259}");
    }

    #[test]
    fn other_languages_are_left_alone() {
        assert_eq!(adapt("e\u{026a}", "fr-fr"), "e\u{026a}");
    }

    #[test]
    fn language_tags_are_stripped() {
        assert_eq!(strip_language_tags("(en)h\u{0259}l\u{02c8}o\u{028a} (fr)bɔ̃ʒuʁ"), "h\u{0259}l\u{02c8}o\u{028a} bɔ̃ʒuʁ");
        assert_eq!(strip_language_tags("a (b c) d"), "a (b c) d");
        assert_eq!(strip_language_tags("open ( never closed"), "open ( never closed");
    }
}
