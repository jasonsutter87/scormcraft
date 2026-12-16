//! A last resort for a word no dictionary has (a surname, a product): read
//! it by its spelling. Rough, but it is said, not skipped.

/// Spellings and their sounds, longest first: American, then British. A `^`
/// in front ties one to the start of the word, a `$` behind to its end.
const RULES: &[(&str, &str, &str)] = &[
    ("tion$", "ʃən", "ʃən"), ("sion$", "ʒən", "ʒən"), ("ture$", "ʧəɹ", "ʧə"), ("ight", "It", "It"), ("ough", "O", "O"), ("augh", "ɔ", "ɔː"), ("eigh", "A", "A"), ("^kn", "n", "n"),
    ("^wr", "ɹ", "ɹ"), ("^ps", "s", "s"), ("^x", "z", "z"), ("^y", "j", "j"), ("^mc", "mək", "mək"), ("tch", "ʧ", "ʧ"), ("sch", "sk", "sk"), ("dge", "ʤ", "ʤ"), ("igh", "I", "I"),
    ("que$", "k", "k"), ("ous$", "əs", "əs"), ("le$", "ᵊl", "ᵊl"), ("er$", "əɹ", "ə"), ("or$", "əɹ", "ə"), ("ar$", "ɑɹ", "ɑː"), ("y$", "i", "i"), ("ey$", "i", "i"), ("ie$", "i", "i"),
    ("es$", "z", "z"), ("e$", "", ""), ("ch", "ʧ", "ʧ"), ("sh", "ʃ", "ʃ"), ("th", "θ", "θ"), ("ph", "f", "f"), ("wh", "w", "w"), ("gh", "ɡ", "ɡ"), ("ck", "k", "k"), ("ng", "ŋ", "ŋ"),
    ("qu", "kw", "kw"), ("ee", "i", "iː"), ("ea", "i", "iː"), ("oo", "u", "uː"), ("ou", "W", "W"), ("ow", "O", "Q"), ("oi", "Y", "Y"), ("oy", "Y", "Y"), ("ai", "A", "A"), ("ay", "A", "A"),
    ("au", "ɔ", "ɔː"), ("aw", "ɔ", "ɔː"), ("oa", "O", "Q"), ("ew", "u", "uː"), ("ei", "I", "I"), ("eu", "ju", "juː"), ("ar", "ɑɹ", "ɑː"), ("er", "əɹ", "ə"), ("ir", "ɜɹ", "ɜː"),
    ("or", "ɔɹ", "ɔː"), ("ur", "ɜɹ", "ɜː"), ("ce", "s", "s"), ("ci", "sɪ", "sɪ"), ("cy", "si", "si"), ("ge$", "ʤ", "ʤ"), ("a$", "ə", "ə"), ("o$", "O", "Q"), ("i$", "i", "i"),
    ("a", "æ", "a"), ("b", "b", "b"), ("c", "k", "k"), ("d", "d", "d"), ("e", "ɛ", "ɛ"), ("f", "f", "f"), ("g", "ɡ", "ɡ"), ("h", "h", "h"), ("i", "ɪ", "ɪ"), ("j", "ʤ", "ʤ"), ("k", "k", "k"),
    ("l", "l", "l"), ("m", "m", "m"), ("n", "n", "n"), ("o", "ɑ", "ɒ"), ("p", "p", "p"), ("q", "k", "k"), ("r", "ɹ", "ɹ"), ("s", "s", "s"), ("t", "t", "t"), ("u", "ʌ", "ʌ"), ("v", "v", "v"),
    ("w", "w", "w"), ("x", "ks", "ks"), ("y", "ɪ", "ɪ"), ("z", "z", "z"),
];

/// The vowels a final silent "e" makes long: "zane".
const LONG: &[(char, &str, &str)] = &[('a', "A", "A"), ('e', "i", "iː"), ('i', "I", "I"), ('o', "O", "Q"), ('u', "u", "uː")];

const VOWELS: &str = "AIOQWYaiuæɑɒɔəɛɜɪʊʌ";

pub(crate) fn say(word: &str, british: bool) -> String {
    let letters: Vec<char> = word.to_lowercase().chars().flat_map(plain).collect();
    let mut sounds: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < letters.len() {
        // A doubled consonant is one sound.
        if i > 0 && letters[i] == letters[i - 1] && !"aeiou".contains(letters[i]) {
            i += 1;
            continue;
        }
        // vowel, consonant, final e
        let long = LONG.iter().find(|(c, ..)| *c == letters[i]).filter(|_| i + 3 == letters.len() && letters[i + 2] == 'e' && !"aeiourwxy".contains(letters[i + 1]));
        if let Some((_, us, gb)) = long {
            sounds.push(if british { gb } else { us });
            i += 1;
            continue;
        }
        let rule = RULES.iter().find(|(spelling, ..)| {
            let (start, s) = spelling.strip_prefix('^').map_or((false, *spelling), |s| (true, s));
            let (end, s) = s.strip_suffix('$').map_or((false, s), |s| (true, s));
            let n = s.len();
            (!start || i == 0) && i + n <= letters.len() && (!end || (i > 0 && i + n == letters.len())) && s.chars().eq(letters[i..i + n].iter().copied())
        });
        match rule {
            Some((s, us, gb)) => {
                sounds.push(if british { gb } else { us });
                i += s.trim_matches(['^', '$']).len();
            }
            None => i += 1,
        }
    }
    let ps = sounds.concat();
    // English words mostly lean on their first vowel.
    match ps.find(|c| VOWELS.contains(c)) {
        Some(at) => format!("{}ˈ{}", &ps[..at], &ps[at..]),
        None => ps,
    }
}

/// A letter without its accent, as one or two plain ones.
fn plain(c: char) -> impl Iterator<Item = char> {
    let s = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => "",
    };
    s.chars().chain((s.is_empty() && c.is_ascii_lowercase()).then_some(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_up_words_are_readable() {
        for (w, us) in [("blick", "blˈɪk"), ("zane", "zˈAn"), ("Thackery", "θˈækəɹi"), ("Müller", "mˈʌləɹ"), ("Quibble", "kwˈɪbᵊl"), ("xylo", "zˈɪlO"), ("shmeetion", "ʃmˈiʃən")] {
            assert_eq!(say(w, false), us, "{w}");
        }
        assert_eq!(say("Parter", true), "pˈɑːtə");
    }

    #[test]
    fn nothing_to_read_is_nothing() {
        assert_eq!(say("", false), "");
        assert_eq!(say("漢字", false), "");
        assert_eq!(say("bst", false), "bst");
    }
}
