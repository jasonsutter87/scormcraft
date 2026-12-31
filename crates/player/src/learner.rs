//! What a course may call its learner, from the name an LMS has for them.

use scormcraft_core::schema::LearnerVariable;

/// Most characters of a name.
const MAX: usize = 200;

/// A learner's name, as one would write it: "Ada Lovelace", also where the LMS
/// has "Lovelace, Ada".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learner {
    name: String,
    first: String,
}

impl Learner {
    /// `None` when the LMS's text names no one: nothing, or an email address.
    pub fn from_lms(text: &str) -> Option<Self> {
        let clean: String = text.chars().take(4 * MAX).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        let turned = clean.split_once(',').map(|(last, first)| (last.trim(), first.trim())).filter(|(last, first)| !last.is_empty() && !first.is_empty() && !first.contains(',') && !is_title(first));
        let name = match turned {
            Some((last, first)) => format!("{first} {last}"),
            None => clean.trim_matches([',', ' ']).to_owned(),
        };
        let name: String = name.chars().take(MAX).collect::<String>().trim_end().to_owned();
        if !name.chars().any(char::is_alphabetic) || name.contains('@') {
            return None;
        }
        let first = name.split([' ', ',']).next().unwrap_or(&name).to_owned();
        Some(Self { name, first })
    }

    pub fn value(&self, which: LearnerVariable) -> &str {
        match which {
            LearnerVariable::Name => &self.name,
            LearnerVariable::FirstName => &self.first,
        }
    }
}

/// What follows a comma without being a first name: "Martin Luther King, Jr."
fn is_title(s: &str) -> bool {
    let s: String = s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_ascii_lowercase();
    ["jr", "sr", "ii", "iii", "iv", "phd", "md", "esq"].contains(&s.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_written_as_people_say_them() {
        for (text, name, first) in [
            ("Lovelace, Ada", "Ada Lovelace", "Ada"),
            ("  García Márquez ,  Gabriel José ", "Gabriel José García Márquez", "Gabriel"),
            ("Tess Tester", "Tess Tester", "Tess"),
            ("Martin Luther King, Jr.", "Martin Luther King, Jr.", "Martin"),
            ("King, Martin, Jr.", "King, Martin, Jr.", "King"),
            ("Ada,", "Ada", "Ada"),
            ("山田太郎", "山田太郎", "山田太郎"),
            ("O\u{0}Neil\nPat", "O Neil Pat", "O"),
        ] {
            let l = Learner::from_lms(text).unwrap();
            assert_eq!((l.value(LearnerVariable::Name), l.value(LearnerVariable::FirstName)), (name, first), "{text:?}");
        }
        for none in ["", "  ", ",", "ada@example.com", "12345", "-"] {
            assert_eq!(Learner::from_lms(none), None, "{none:?}");
        }
        assert_eq!(Learner::from_lms(&"é".repeat(9000)).unwrap().value(LearnerVariable::Name).chars().count(), MAX);
    }
}
