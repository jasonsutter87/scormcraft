//! Kokoro's tokenizer: one token per phoneme character.

use std::collections::HashMap;

use crate::error::TtsError;
use crate::text::MARKS;

/// The id Kokoro wraps every sequence in.
pub(crate) const PAD: i64 = 0;
/// The most phoneme tokens one model call takes, not counting the pads.
pub(crate) const MAX_TOKENS: usize = 510;

pub(crate) struct Vocab {
    ids: HashMap<char, i64>,
}

impl Vocab {
    /// Read `model.vocab` from a `tokenizer.json`.
    pub fn from_json(json: &str) -> Result<Self, TtsError> {
        let doc: serde_json::Value = serde_json::from_str(json).map_err(|e| TtsError::BadModel(format!("tokenizer.json: {e}")))?;
        let vocab = doc
            .pointer("/model/vocab")
            .and_then(|v| v.as_object())
            .ok_or_else(|| TtsError::BadModel("tokenizer.json has no model.vocab".into()))?;
        let mut ids = HashMap::new();
        for (token, id) in vocab {
            let mut chars = token.chars();
            if let (Some(c), None, Some(id)) = (chars.next(), chars.next(), id.as_i64()) {
                ids.insert(c, id);
            }
        }
        if ids.is_empty() {
            return Err(TtsError::BadModel("tokenizer.json has an empty vocabulary".into()));
        }
        Ok(Self { ids })
    }

    /// Token ids for the phonemes, without the pads. Characters the
    /// vocabulary lacks are dropped, as Kokoro's own normalizer does.
    pub fn encode(&self, phonemes: &str) -> Vec<i64> {
        phonemes.chars().filter_map(|c| self.ids.get(&c).copied()).collect()
    }

    /// Like [`encode`](Self::encode), but cut into runs of at most `max`
    /// tokens. A run ends at a space or mark where it can, so the split
    /// lands between words.
    pub fn encode_chunks(&self, phonemes: &str, max: usize) -> Vec<Vec<i64>> {
        let breaks: Vec<i64> = std::iter::once(' ').chain(MARKS.chars()).filter_map(|c| self.ids.get(&c).copied()).collect();
        let mut rest = self.encode(phonemes);
        let mut out = Vec::new();
        while rest.len() > max {
            let cut = rest[..max].iter().rposition(|t| breaks.contains(t)).map_or(max, |i| i + 1);
            let tail = rest.split_off(cut);
            out.push(std::mem::replace(&mut rest, tail));
        }
        if rest.iter().any(|t| !breaks.contains(t)) {
            out.push(rest);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"model":{"vocab":{"$":0,";":1,",":3,".":4," ":16,"a":43,"b":44,"ˈ":156,"ab":99}}}"#;

    #[test]
    fn maps_characters_to_ids_and_drops_the_rest() {
        let v = Vocab::from_json(JSON).unwrap();
        assert_eq!(v.encode("ab, ˈa."), [43, 44, 3, 16, 156, 43, 4]);
        assert_eq!(v.encode("a?z\u{1F600}b"), [43, 44]);
    }

    #[test]
    fn multi_character_tokens_are_ignored() {
        let v = Vocab::from_json(JSON).unwrap();
        assert!(!v.ids.values().any(|&id| id == 99));
    }

    #[test]
    fn chunks_break_at_spaces() {
        let v = Vocab::from_json(JSON).unwrap();
        let chunks = v.encode_chunks("aaa bbb aaa", 5);
        assert_eq!(chunks, [vec![43, 43, 43, 16], vec![44, 44, 44, 16], vec![43, 43, 43]]);
    }

    #[test]
    fn chunks_split_a_long_word_hard() {
        let v = Vocab::from_json(JSON).unwrap();
        let chunks = v.encode_chunks("aaaaaaa", 3);
        assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 1]);
    }

    #[test]
    fn a_run_of_only_breaks_is_not_a_chunk() {
        let v = Vocab::from_json(JSON).unwrap();
        assert!(v.encode_chunks(" , ", 510).is_empty());
        assert!(v.encode_chunks("", 510).is_empty());
    }

    #[test]
    fn rejects_a_tokenizer_without_a_vocabulary() {
        assert!(Vocab::from_json("{}").is_err());
        assert!(Vocab::from_json("nope").is_err());
    }
}
