//! The ids Storyline ties its parts together with.

use std::collections::HashMap;

use scormcraft_core::Id;

pub const NONE: &str = "00000000-0000-0000-0000-000000000000";

/// GUIDs in a row, the same row for the same seed: a course exported twice is the same file.
pub struct Guids {
    state: u64,
    of: HashMap<Id, String>,
}

impl Guids {
    pub fn new(seed: &str) -> Self {
        // FNV-1a.
        let state = seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        Guids { state, of: HashMap::new() }
    }

    /// SplitMix64.
    fn number(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn next(&mut self) -> String {
        let (a, b) = (self.number(), self.number());
        // Marked as a random GUID (version 4), as Storyline's are.
        format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xffff, a & 0xfff, 0x8000 | (b >> 50), b & 0xffff_ffff_ffff)
    }

    /// The GUID of something of the course, the same each time.
    pub fn of(&mut self, id: &Id) -> String {
        if let Some(g) = self.of.get(id) {
            return g.clone();
        }
        let g = self.next();
        self.of.insert(id.clone(), g.clone());
        g
    }

    /// An id for a relationship nothing else names.
    pub fn relation(&mut self) -> String {
        format!("R{:016x}", self.number())
    }
}

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// The first eight bytes of a GUID, as .NET orders them, in base 62.
pub fn short(guid: &str) -> String {
    let mut fields = guid.split('-').map(|f| u64::from_str_radix(f, 16).unwrap_or(0));
    let mut next = || fields.next().unwrap_or(0);
    let (a, b, c) = (next(), next(), next());
    let mut n = c << 48 | b << 32 | a;
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 62) as usize]);
        n /= 62;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_id_is_the_one_storyline_makes() {
        // A slide's GUID and its relationship id, from a file Storyline saved.
        assert_eq!(short("49f03000-9b72-4cf8-b278-45c7802856fd"), "6biMHvwQeQa");
    }

    #[test]
    fn guids_are_repeatable_and_well_formed() {
        let (mut a, mut b) = (Guids::new("x"), Guids::new("x"));
        let g = a.next();
        assert_eq!(g, b.next());
        assert_ne!(g, a.next());
        assert_eq!(g.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert_eq!(g.as_bytes()[14], b'4');
    }
}
