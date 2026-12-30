//! Who has authored a commit, for the "Thank you" list in Help > About.
//! `build.rs` reads git history and bakes the list in (see there); this is the
//! plain logic it uses, kept free of I/O so it can be tested. The build script
//! includes this file by path, which is why it uses only `std`.
//!
//! - Authors only: "Co-authored-by" lines never reach this (the log has none).
//! - Bots (dependabot, github-actions, renovate, web-flow, `*[bot]`, `*-bot`) are left out.
//! - One person once: merged by email, by GitHub login (from a
//!   users.noreply.github.com address) and by name, all case-insensitively.
//! - Order: first contribution first.
//! - Emails are used to merge people and are never kept.
#![allow(dead_code)]

/// GitHub logins git history can't tell us, because the person commits with an
/// address of their own: (name in git, login). Add one when a pull request from
/// someone new is merged, so their name links to them.
const LOGINS: &[(&str, &str)] = &[("Jason Sutter", "jasonsutter87"), ("Daniele Zecca", "DZCyberZec"), ("zhifu gao", "LauraGPT")];

/// One thank-you line: a name, and the GitHub login when it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub login: Option<String>,
}

fn starts_with_word(s: &str, word: &str) -> bool {
    s.strip_prefix(word).is_some_and(|rest| rest.chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_')))
}

fn bot_like(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    s.contains("[bot]")
        || s.ends_with("-bot")
        || s == "bot"
        || ["dependabot", "github-actions", "renovate", "web-flow"].iter().any(|w| starts_with_word(&s, w))
}

/// Is this author a bot, or GitHub itself?
pub fn is_bot(name: &str, email: &str) -> bool {
    let email = email.trim();
    let local = email.split('@').next().unwrap_or("");
    bot_like(name) || bot_like(local) || email.eq_ignore_ascii_case("noreply@github.com")
}

/// The GitHub login in `12345+login@users.noreply.github.com` or `login@users...`.
pub fn noreply_login(email: &str) -> Option<String> {
    let (local, host) = email.trim().split_once('@')?;
    if !host.eq_ignore_ascii_case("users.noreply.github.com") {
        return None;
    }
    let login = local.split_once('+').map_or(local, |(_, l)| l);
    (!login.is_empty() && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| login.to_string())
}

/// Characters that change how text is shown or hide what it says: control
/// characters, bidirectional controls (U+202A-202E, U+2066-2069, U+200E/F,
/// U+061C), zero-width and joiner characters (U+200B-200D, U+2060-2064, U+FEFF,
/// U+00AD), the other "Cf" format characters people use to spoof, and the
/// tag characters (U+E0000-E007F).
fn is_hidden_or_control(c: char) -> bool {
    c.is_control() && !c.is_whitespace()
        || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// A display name made safe to show: hidden/control characters dropped, other
/// whitespace runs (tabs, newlines, no-break spaces…) turned into one space.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !is_hidden_or_control(*c)).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Contributors from `git log --reverse --format=%aN%x09%aE` output, oldest first.
pub fn contributors_from_log(text: &str) -> Vec<Person> {
    use std::collections::HashMap;
    let mut people: Vec<Person> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for line in text.lines() {
        let Some((name, email)) = line.split_once('\t') else { continue };
        let name = clean_name(name);
        let email = email.trim();
        if name.is_empty() && email.is_empty() || is_bot(&name, email) {
            continue;
        }
        let login = noreply_login(email);
        let mut keys = Vec::new();
        if !email.is_empty() {
            keys.push(format!("e:{}", email.to_lowercase()));
        }
        if let Some(l) = &login {
            keys.push(format!("l:{}", l.to_lowercase()));
        }
        if !name.is_empty() {
            keys.push(format!("n:{}", name.to_lowercase()));
        }
        let known = keys.iter().find_map(|k| by_key.get(k).copied());
        let idx = match known {
            Some(i) => {
                if people[i].login.is_none() {
                    people[i].login = login.clone();
                }
                i
            }
            None => {
                people.push(Person { name: if name.is_empty() { login.clone().unwrap_or_default() } else { name }, login: login.clone() });
                people.len() - 1
            }
        };
        for k in keys {
            by_key.insert(k, idx);
        }
    }
    for p in people.iter_mut().filter(|p| p.login.is_none()) {
        p.login = LOGINS.iter().find(|(name, _)| name.eq_ignore_ascii_case(&p.name)).map(|(_, login)| login.to_string());
    }
    people
}

/// The list as Rust source for `OUT_DIR`: `&[(name, login)]`, login empty when unknown.
pub fn to_source(people: &[Person]) -> String {
    let mut s = String::from("/// Everyone who has authored a commit, oldest first: (name, GitHub login or \"\").\npub static CONTRIBUTORS: &[(&str, &str)] = &[\n");
    for p in people {
        s.push_str(&format!("    ({:?}, {:?}),\n", p.name, p.login.as_deref().unwrap_or("")));
    }
    s.push_str("];\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(log: &str) -> Vec<String> {
        contributors_from_log(log).into_iter().map(|p| p.name).collect()
    }

    #[test]
    fn empty_input_is_empty() {
        assert!(contributors_from_log("").is_empty());
        assert!(contributors_from_log("\n\nno tab here\n").is_empty());
    }

    #[test]
    fn bots_are_left_out() {
        let log = "dependabot[bot]\t49699333+dependabot[bot]@users.noreply.github.com\n\
                   GitHub Actions\tgithub-actions@github.com\n\
                   github-actions[bot]\tx@y.z\n\
                   renovate\tr@x.io\n\
                   GitHub\tnoreply@github.com\n\
                   web-flow\tw@x.io\n\
                   release-bot\tz@z.z\n\
                   Ada\tada@example.com\n";
        assert_eq!(names(log), ["Ada"]);
    }

    #[test]
    fn people_with_bot_like_prefixes_but_real_names_stay() {
        assert_eq!(names("Renovated Rhonda\tr@x.io\nBotticelli\tb@x.io\n"), ["Renovated Rhonda", "Botticelli"]);
    }

    #[test]
    fn same_email_name_or_login_is_one_person_in_first_seen_order() {
        let log = "Jason Sutter\tjason@example.com\n\
                   Ada Lovelace\tada@example.com\n\
                   jason s\tJASON@example.com\n\
                   Ada Lovelace\tada@laptop.local\n\
                   Grace\t42+grace-h@users.noreply.github.com\n\
                   Grace Hopper\tgrace-h@users.noreply.github.com\n\
                   grace\tgrace@elsewhere.org\n";
        let p = contributors_from_log(log);
        assert_eq!(p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Jason Sutter", "Ada Lovelace", "Grace"]);
        assert_eq!(p[2].login.as_deref(), Some("grace-h"));
        assert_eq!(p[1].login, None);
    }

    #[test]
    fn login_is_picked_up_from_a_later_commit() {
        let p = contributors_from_log("Sam Doe\tsam@example.com\nSam Doe\t7+samdoe@users.noreply.github.com\n");
        assert_eq!(p, vec![Person { name: "Sam Doe".into(), login: Some("samdoe".into()) }]);
    }

    #[test]
    fn a_known_login_fills_in_and_never_replaces_one_from_git() {
        let p = contributors_from_log("Daniele Zecca\td@example.com\nJason Sutter\t1+other@users.noreply.github.com\n");
        assert_eq!(p[0].login.as_deref(), Some("DZCyberZec"));
        assert_eq!(p[1].login.as_deref(), Some("other"));
    }

    #[test]
    fn noreply_forms() {
        assert_eq!(noreply_login("123+Octo-Cat@users.noreply.github.com").as_deref(), Some("Octo-Cat"));
        assert_eq!(noreply_login("octo@users.noreply.github.com").as_deref(), Some("octo"));
        assert_eq!(noreply_login("octo@example.com"), None);
    }

    #[test]
    fn hidden_and_bidi_characters_are_stripped_from_names() {
        // right-to-left override, isolates, zero-width, BOM, soft hyphen, tag characters, controls, NUL
        let name = "Ada \u{202E}evol\u{202C}\u{2066}X\u{2069}\u{200B}Love\u{FEFF}lace\u{00AD}\u{E0041}\u{7}\u{0}\u{1b}[31m";
        assert_eq!(clean_name(name), "Ada evolXLovelace[31m");
        assert_eq!(names(&format!("{name}\ta@example.com\n")), ["Ada evolXLovelace[31m"]);
        // plain names, accents and non-Latin scripts are untouched
        assert_eq!(clean_name("  José   Müller "), "José Müller");
        assert_eq!(clean_name("山田 太郎"), "山田 太郎");
        assert_eq!(clean_name("\u{202E}\u{200B}"), "");
        // the baked-in source holds no such character either
        let src = to_source(&contributors_from_log(&format!("{name}\ta@example.com\n")));
        assert!(!src.chars().any(|c| is_hidden_or_control(c) && c != '\n'), "{src:?}");
    }

    #[test]
    fn source_never_contains_an_email() {
        let src = to_source(&contributors_from_log("Ada\tada@example.com\nGrace\t1+g@users.noreply.github.com\n"));
        assert!(!src.contains('@'), "{src}");
        assert!(src.contains("(\"Ada\", \"\")") && src.contains("(\"Grace\", \"g\")"), "{src}");
    }
}
