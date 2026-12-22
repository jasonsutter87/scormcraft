//! The translation as a table: `id`, `source`, `target`, `context`. Opens in
//! any spreadsheet.

use crate::units::Unit;
use crate::TranslateError;

/// A cell that starts like this would be run as a formula by a spreadsheet.
/// Written out, such a cell gets a leading apostrophe; read back, it loses it.
fn dangerous(c: char) -> bool {
    matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r')
}

fn cell(out: &mut String, s: &str) {
    let guarded = s.starts_with(dangerous);
    let text = if guarded { format!("'{s}") } else { s.to_owned() };
    if text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ') {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(&text);
    }
}

fn row(out: &mut String, cols: &[&str], guard: &[bool]) {
    for (i, c) in cols.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if guard[i] {
            cell(out, c);
        } else {
            out.push_str(c);
        }
    }
    out.push_str("\r\n");
}

/// UTF-8 with a byte order mark, which is what makes Excel read it as UTF-8.
pub(crate) fn write(units: &[Unit], source: &str, target: Option<&str>) -> String {
    let mut o = String::from("\u{feff}");
    let src = format!("source ({source})");
    let tgt = target.map_or("target".to_owned(), |t| format!("target ({t})"));
    row(&mut o, &["id", &src, &tgt, "context"], &[false; 4]);
    for u in units {
        row(&mut o, &[&u.id, &u.source, u.target.as_deref().unwrap_or(""), &u.context], &[false, true, true, true]);
    }
    o
}

pub(crate) struct Row {
    pub id: String,
    pub source: String,
    pub target: String,
}

pub(crate) struct Table {
    pub rows: Vec<Row>,
    /// The locale the target column's heading names, as `target (es)`.
    pub target_lang: Option<String>,
    pub source_lang: Option<String>,
}

pub(crate) fn read(text: &str, max_rows: usize) -> Result<Table, TranslateError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first_line = text.lines().next().unwrap_or("");
    // Spreadsheets in many countries write semicolons.
    let sep = if first_line.contains(';') && !first_line.contains(',') { ';' } else { ',' };
    let mut records = Records { chars: text.chars().peekable(), sep };
    let header = records.next().ok_or_else(|| TranslateError::Malformed("the table is empty".into()))?;
    let find = |name: &str| header.iter().position(|h| h.trim().to_lowercase().starts_with(name));
    let (Some(id), Some(source), Some(target)) = (find("id"), find("source"), find("target")) else {
        return Err(TranslateError::Malformed("the first row must name the columns id, source and target".into()));
    };
    let lang = |h: &str| h.split_once('(').and_then(|(_, r)| r.split_once(')')).map(|(l, _)| l.trim().to_owned()).filter(|l| !l.is_empty());
    let (source_lang, target_lang) = (lang(&header[source]), lang(&header[target]));
    let mut rows = Vec::new();
    for rec in records {
        if rec.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if rows.len() >= max_rows {
            return Err(TranslateError::TooLarge(format!("more than {max_rows} rows")));
        }
        let get = |i: usize| unguard(rec.get(i).map_or("", String::as_str));
        rows.push(Row { id: get(id).trim().to_owned(), source: get(source), target: get(target) });
    }
    Ok(Table { rows, target_lang, source_lang })
}

fn unguard(s: &str) -> String {
    match s.strip_prefix('\'') {
        Some(rest) if rest.starts_with(dangerous) => rest.to_owned(),
        _ => s.to_owned(),
    }
}

/// Records of a table, one pass, with quotes and line breaks inside cells.
struct Records<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    sep: char,
}

impl Iterator for Records<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Vec<String>> {
        self.chars.peek()?;
        let mut rec = Vec::new();
        let mut cur = String::new();
        let mut quoted = false;
        while let Some(c) = self.chars.next() {
            if quoted {
                if c == '"' {
                    if self.chars.peek() == Some(&'"') {
                        self.chars.next();
                        cur.push('"');
                    } else {
                        quoted = false;
                    }
                } else {
                    cur.push(c);
                }
            } else if c == '"' && cur.is_empty() {
                quoted = true;
            } else if c == self.sep {
                rec.push(std::mem::take(&mut cur));
            } else if c == '\n' || c == '\r' {
                if c == '\r' && self.chars.peek() == Some(&'\n') {
                    self.chars.next();
                }
                rec.push(cur);
                return Some(rec);
            } else {
                cur.push(c);
            }
        }
        rec.push(cur);
        Some(rec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quotes_breaks_and_semicolons() {
        let t = read("id;source (en);target (es)\r\na;\"he said \"\"hi\"\"\nthere\";hola\r\nb;x;\r\n", 10).unwrap();
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0].source, "he said \"hi\"\nthere");
        assert_eq!(t.rows[0].target, "hola");
        assert_eq!(t.target_lang.as_deref(), Some("es"));
        assert!(read("a,b\r\n1,2", 10).is_err());
        assert!(read("id,source,target\r\na,b,c\r\nd,e,f\r\n", 1).is_err());
    }

    #[test]
    fn formula_cells_are_guarded_and_come_back() {
        let units = vec![Unit { id: "a".into(), source: "=1+1".into(), target: Some("-5, \"q\"".into()), html: false, context: "c".into(), parent: String::new(), max: 10 }];
        let csv = write(&units, "en", Some("es"));
        assert!(csv.contains("'=1+1"));
        let t = read(&csv, 10).unwrap();
        assert_eq!(t.rows[0].source, "=1+1");
        assert_eq!(t.rows[0].target, "-5, \"q\"");
    }
}
