//! JSON without the spaces between its parts, for files built into a program.
//! Shared by this crate's build script and the studio's.

/// `json` without whitespace outside its strings. Nothing else is touched.
pub fn pack(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let (mut in_string, mut escaped) = (false, false);
    for c in json.chars() {
        if in_string {
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if matches!(c, ' ' | '\n' | '\r' | '\t') {
            continue;
        } else {
            in_string = c == '"';
        }
        out.push(c);
    }
    out
}
