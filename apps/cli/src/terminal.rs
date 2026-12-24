//! Everything the command line says goes through here. Much of it quotes a
//! file someone else made (a slide's name, the part of a course that doesn't
//! parse), and a terminal obeys what such text says: move the cursor, set
//! the clipboard, hide a line.

use scormcraft_core::text::clean_text;

/// Print to stdout, as plain text.
pub fn say(text: &str) {
    println!("{}", plain(text));
}

/// Print to stderr, as plain text.
pub fn complain(text: &str) {
    eprintln!("{}", plain(text));
}

/// `text` with its lines and their indents, and nothing a terminal obeys.
fn plain(text: &str) -> String {
    let line = |l: &str| {
        let indent = l.len() - l.trim_start_matches(' ').len();
        format!("{}{}", &l[..indent], clean_text(&l[indent..]).replace('\n', " "))
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// A name or a message from a file, on one line, so that it can't pass for
/// a line of ours.
pub fn one_line(text: &str) -> String {
    clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An error as it is told. Further lines are indented: one that a file put
/// there doesn't look like a line of ours.
pub fn error(e: &str) -> String {
    format!("error: {}", e.replace('\n', "\n       "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_reach_the_terminal() {
        let said = plain("FAIL  a.json\n      no \u{1b}]52;c;aGk=\u{7}such\r\u{1b}[2J \u{9b}1mfield\u{202e}\n");
        assert_eq!(said, "FAIL  a.json\n      no ]52;c;aGk=such [2J 1mfield\n");
        assert_eq!(error("a\nok    b"), "error: a\n       ok    b");
        assert_eq!(one_line(" One\n  ok\u{7} "), "One ok");
    }

    /// A new `println!` would go round [`plain`].
    #[test]
    fn nothing_prints_past_this_file() {
        fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                let name = entry.file_name().unwrap().to_string_lossy().into_owned();
                if entry.is_dir() {
                    walk(&entry, found);
                } else if name.ends_with(".rs") && name != "terminal.rs" && name != "tests.rs" {
                    let code = std::fs::read_to_string(&entry).unwrap();
                    let code = code.split("#[cfg(test)]\nmod tests {").next().unwrap();
                    found.extend(code.lines().filter(|l| l.contains("println!(") || l.contains(" print!(") || l.contains("eprint!(")).map(|l| format!("{name}: {}", l.trim())));
                }
            }
        }
        let mut found = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert!(found.is_empty(), "print with terminal::say or terminal::complain: {found:#?}");
    }
}
