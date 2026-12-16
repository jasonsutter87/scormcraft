//! Open-licence fonts SCORMCraft ships for imports. Storyline and PowerPoint
//! files name their fonts but don't carry them, so an imported course gets
//! the ones it names from here, as its own font files.
//!
//! The files are Google Fonts' Latin subsets, under the SIL Open Font
//! Licence (`files/OFL-*.txt`). Most are variable fonts: one file covers
//! every weight in its range.

//!
//! In a browser the files are not part of the program: the page fetches them
//! (see [`Face::address`]) and hands them over with [`provide`].

/// One font file.
#[derive(Debug, Clone, Copy)]
pub struct Face {
    pub family: &'static str,
    /// The file's name, `Montserrat.woff2`.
    pub file: &'static str,
    pub italic: bool,
    /// The weights it covers, lightest and heaviest; equal for a static font.
    pub weights: (u16, u16),
    pub serif: bool,
    #[cfg(not(target_arch = "wasm32"))]
    bytes: &'static [u8],
    #[cfg(target_arch = "wasm32")]
    asset: &'static manganis::Asset,
}

impl PartialEq for Face {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file
    }
}

impl Eq for Face {}

#[cfg(not(target_arch = "wasm32"))]
impl Face {
    /// The file; always there in a program that carries the fonts.
    pub fn bytes(&self) -> Option<&'static [u8]> {
        Some(self.bytes)
    }
}

#[cfg(target_arch = "wasm32")]
static FETCHED: std::sync::OnceLock<std::collections::HashMap<&'static str, Vec<u8>>> = std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
impl Face {
    /// The file, once the page has fetched it.
    pub fn bytes(&self) -> Option<&'static [u8]> {
        FETCHED.get()?.get(self.file).map(Vec::as_slice)
    }

    /// Where the page gets the file.
    pub fn address(&self) -> String {
        self.asset.to_string()
    }
}

/// Whether the files have been fetched.
#[cfg(target_arch = "wasm32")]
pub fn ready() -> bool {
    FETCHED.get().is_some()
}

/// Keep the files the page fetched, by name.
#[cfg(target_arch = "wasm32")]
pub fn provide(files: Vec<(&'static str, Vec<u8>)>) {
    let _ = FETCHED.set(files.into_iter().collect());
}

/// "/files/Lato-400.woff2" to "Lato-400.woff2".
const fn name(path: &'static str) -> &'static str {
    path.split_at("/files/".len()).1
}

macro_rules! face {
    ($family:literal, $path:literal, $italic:literal, $lo:literal, $hi:literal, $serif:literal) => {
        Face {
            family: $family,
            file: name($path),
            italic: $italic,
            weights: ($lo, $hi),
            serif: $serif,
            #[cfg(not(target_arch = "wasm32"))]
            bytes: include_bytes!(concat!("..", $path)),
            #[cfg(target_arch = "wasm32")]
            asset: {
                static FILE: manganis::Asset = manganis::asset!($path);
                &FILE
            },
        }
    };
}

pub static FACES: &[Face] = &[
    face!("Montserrat", "/files/Montserrat-Italic.woff2", true, 100, 900, false),
    face!("Montserrat", "/files/Montserrat.woff2", false, 100, 900, false),
    face!("Open Sans", "/files/OpenSans-Italic.woff2", true, 300, 800, false),
    face!("Open Sans", "/files/OpenSans.woff2", false, 300, 800, false),
    face!("Roboto", "/files/Roboto-Italic.woff2", true, 100, 900, false),
    face!("Roboto", "/files/Roboto.woff2", false, 100, 900, false),
    face!("Lato", "/files/Lato-Italic-400.woff2", true, 400, 400, false),
    face!("Lato", "/files/Lato-Italic-700.woff2", true, 700, 700, false),
    face!("Lato", "/files/Lato-400.woff2", false, 400, 400, false),
    face!("Lato", "/files/Lato-700.woff2", false, 700, 700, false),
    face!("Poppins", "/files/Poppins-Italic-400.woff2", true, 400, 400, false),
    face!("Poppins", "/files/Poppins-400.woff2", false, 400, 400, false),
    face!("Poppins", "/files/Poppins-500.woff2", false, 500, 500, false),
    face!("Poppins", "/files/Poppins-600.woff2", false, 600, 600, false),
    face!("Poppins", "/files/Poppins-700.woff2", false, 700, 700, false),
    face!("Raleway", "/files/Raleway-Italic.woff2", true, 100, 900, false),
    face!("Raleway", "/files/Raleway.woff2", false, 100, 900, false),
    face!("Nunito", "/files/Nunito-Italic.woff2", true, 200, 900, false),
    face!("Nunito", "/files/Nunito.woff2", false, 200, 900, false),
    face!("Source Sans 3", "/files/SourceSans3-Italic.woff2", true, 200, 900, false),
    face!("Source Sans 3", "/files/SourceSans3.woff2", false, 200, 900, false),
    face!("Inter", "/files/Inter-Italic.woff2", true, 100, 900, false),
    face!("Inter", "/files/Inter.woff2", false, 100, 900, false),
    face!("Merriweather", "/files/Merriweather-Italic.woff2", true, 300, 900, true),
    face!("Merriweather", "/files/Merriweather.woff2", false, 300, 900, true),
];

/// Weight words a family name can end in, as Windows names a font's
/// styles: "Montserrat Medium" is Montserrat at 500.
const WEIGHT_WORDS: &[(&str, u16)] = &[
    ("thin", 100),
    ("hairline", 100),
    ("extralight", 200),
    ("ultralight", 200),
    ("light", 300),
    ("regular", 400),
    ("medium", 500),
    ("semibold", 600),
    ("demibold", 600),
    ("bold", 700),
    ("extrabold", 800),
    ("ultrabold", 800),
    ("black", 900),
    ("heavy", 900),
];

/// A family as a document names it, matched to the faces shipped for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub faces: Vec<&'static Face>,
    /// The weight the name stands for, when it names one ("Montserrat
    /// Medium"); the faces then serve that name at that weight only.
    pub weight: Option<u16>,
}

fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '-').flat_map(char::to_lowercase).collect()
}

fn faces_of(family: &str) -> Vec<&'static Face> {
    let family = key(family);
    FACES.iter().filter(|f| key(f.family) == family).collect()
}

/// Fonts of Windows, Office and Storyline that SCORMCraft doesn't ship, and
/// the shipped family that stands in for each, by name (lower case, no
/// spaces). A stand-in is the open font closest in design and width, so text
/// breaks about where it did; the metric-compatible fonts of the same names
/// (Arimo, Carlito, Tinos) are not shipped yet.
const SUBSTITUTES: &[(&str, &str)] = &[
    ("centurygothic", "Montserrat"),
    ("avantgarde", "Montserrat"),
    ("calibri", "Source Sans 3"),
    ("candara", "Source Sans 3"),
    ("corbel", "Source Sans 3"),
    ("myriadpro", "Source Sans 3"),
    ("myriad", "Source Sans 3"),
    ("segoeui", "Open Sans"),
    ("tahoma", "Open Sans"),
    ("verdana", "Open Sans"),
    ("trebuchetms", "Open Sans"),
    ("lucidasans", "Open Sans"),
    ("articulate", "Open Sans"),
    ("arial", "Roboto"),
    ("helvetica", "Roboto"),
    ("helveticaneue", "Roboto"),
    ("arimo", "Roboto"),
    ("arima", "Nunito"),
    ("georgia", "Merriweather"),
    ("cambria", "Merriweather"),
    ("timesnewroman", "Merriweather"),
    ("times", "Merriweather"),
    ("garamond", "Merriweather"),
    ("palatinolinotype", "Merriweather"),
    ("bookantiqua", "Merriweather"),
];

/// A shipped font that stands in for `name`, which SCORMCraft doesn't ship:
/// the faces to serve and the family they are of. A weight word in the name
/// ("Articulate Light") picks the weight.
pub fn substitute(name: &str) -> Option<(Found, &'static str)> {
    let wanted = key(name);
    let stand_in = |k: &str| SUBSTITUTES.iter().find(|(n, _)| *n == k).map(|(_, f)| *f);
    if let Some(family) = stand_in(&wanted) {
        return Some((Found { faces: faces_of(family), weight: None }, family));
    }
    WEIGHT_WORDS.iter().find_map(|(word, weight)| {
        let family = stand_in(wanted.strip_suffix(word)?)?;
        let faces = faces_of(family);
        let fits = faces.iter().any(|f| (f.weights.0..=f.weights.1).contains(weight));
        (fits && !faces.is_empty()).then_some((Found { faces, weight: Some(*weight) }, family))
    })
}

/// The shipped faces for `name`, ignoring case and spaces; `None` when
/// SCORMCraft has none.
pub fn find(name: &str) -> Option<Found> {
    let wanted = key(name);
    let of = |family: &str| faces_of(family);
    let faces = of(&wanted);
    if !faces.is_empty() {
        return Some(Found { faces, weight: None });
    }
    WEIGHT_WORDS.iter().find_map(|(word, weight)| {
        let base = wanted.strip_suffix(word)?;
        let faces = of(base);
        let fits = faces.iter().any(|f| (f.weights.0..=f.weights.1).contains(weight));
        (fits && !faces.is_empty()).then_some(Found { faces, weight: Some(*weight) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_woff2() {
        for f in FACES {
            assert_eq!(&f.bytes().unwrap()[..4], b"wOF2", "{}", f.file);
            assert!(f.weights.0 <= f.weights.1 && f.weights.1 <= 900);
        }
    }

    #[test]
    fn fonts_that_are_not_shipped_have_a_stand_in() {
        let (f, family) = substitute("Century Gothic").unwrap();
        assert_eq!((family, f.weight, f.faces.len()), ("Montserrat", None, 2));
        let (f, family) = substitute("Articulate Light").unwrap();
        assert_eq!((family, f.weight), ("Open Sans", Some(300)));
        assert_eq!(substitute("Arima Medium").unwrap().1, "Nunito");
        assert_eq!(substitute("Myriad Pro").unwrap().1, "Source Sans 3");
        assert!(substitute("Comic Sans MS").is_none());
        // Lato has no 100: a weight a stand-in lacks isn't claimed.
        assert!(SUBSTITUTES.iter().all(|(_, f)| !faces_of(f).is_empty()), "every stand-in is shipped");
        assert!(find("Century Gothic").is_none(), "find is only for the fonts shipped under their own names");
    }

    #[test]
    fn names_match_loosely_and_weight_words_name_a_weight() {
        let m = find("montserrat").unwrap();
        assert_eq!((m.faces.len(), m.weight), (2, None));
        assert_eq!(find("Source Sans 3").unwrap().faces.len(), 2);
        assert_eq!(find("SourceSans3").unwrap().faces.len(), 2);
        let medium = find("Montserrat Medium").unwrap();
        assert_eq!(medium.weight, Some(500));
        assert!(medium.faces.iter().all(|f| f.family == "Montserrat"));
        assert_eq!(find("Open Sans Light").unwrap().weight, Some(300));
        // Lato ships at 400 and 700 only.
        assert!(find("Lato Thin").is_none());
        assert!(find("Comic Sans MS").is_none());
        assert!(find("Medium").is_none());
    }
}
