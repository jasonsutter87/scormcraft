//! Numbers as words: "1,250", "2nd", "1998", "10:30", "$4.50", "5-10".

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen",
    "eighteen", "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const SCALES: [(u64, &str); 4] = [(1_000_000_000_000, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million"), (1_000, "thousand")];

/// `word` in words if it is a number of some kind.
pub(crate) fn say(word: &str) -> Option<Vec<String>> {
    if !word.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(rest) = word.strip_prefix('-').or_else(|| word.strip_prefix('\u{2212}')) {
        return say(rest).map(|n| before("minus", n));
    }
    if let Some(rest) = word.strip_prefix('#') {
        return say(rest).map(|n| before("number", n));
    }
    if let Some(rest) = word.strip_suffix('%') {
        return say(rest).map(|n| after(n, "percent"));
    }
    if let Some(rest) = word.strip_suffix('°') {
        return say(rest).map(|n| after(n, "degrees"));
    }
    for (sign, one, many, small_one, small_many) in [('$', "dollar", "dollars", "cent", "cents"), ('£', "pound", "pounds", "penny", "pence"), ('€', "euro", "euros", "cent", "cents")] {
        if let Some(rest) = word.strip_prefix(sign) {
            return money(rest, [one, many, small_one, small_many]);
        }
    }
    if let Some((a, b)) = word.split_once(['-', '\u{2013}']) {
        let (from, to) = (say(a)?, say(b)?);
        return Some([from, vec!["to".into()], to].concat());
    }
    if let Some((h, m)) = word.split_once(':') {
        return time(h, m);
    }
    let digits = word.trim_end_matches(|c: char| c.is_ascii_lowercase() || c == '\'');
    match &word[digits.len()..] {
        "" => {}
        "st" | "nd" | "rd" | "th" => return Some(ordinal(whole(digits)?)),
        "s" | "'s" => {
            // "1990s": the last word as a plural.
            let mut n = say(digits)?;
            let last = n.pop()?;
            n.push(match last.strip_suffix('y') {
                Some(stem) => format!("{stem}ies"),
                None if last.ends_with('x') => format!("{last}es"),
                None => format!("{last}s"),
            });
            return Some(n);
        }
        _ => return None,
    }
    if let Some((a, b)) = word.split_once('.') {
        if b.contains('.') {
            // A version or an address: each part on its own.
            let parts: Option<Vec<Vec<String>>> = word.split('.').map(|p| whole(p).map(cardinal)).collect();
            return Some(parts?.join(&"point".to_owned()));
        }
        let start = if a.is_empty() { vec!["zero".into()] } else { cardinal(whole(a)?) };
        return Some(after(start, "point").into_iter().chain(one_by_one(b)?).collect());
    }
    if word.len() > 1 && word.starts_with('0') || (!word.contains(',') && word.len() > 15) {
        return one_by_one(word);
    }
    let n = whole(word)?;
    Some(if word.len() == 4 && (1100..2100).contains(&n) { year(n) } else { cardinal(n) })
}

fn before(word: &str, mut n: Vec<String>) -> Vec<String> {
    n.insert(0, word.into());
    n
}

fn after(mut n: Vec<String>, word: &str) -> Vec<String> {
    n.push(word.into());
    n
}

/// A whole number, with or without commas.
fn whole(s: &str) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == ',') || s.starts_with(',') {
        return None;
    }
    s.replace(',', "").parse().ok().filter(|n| *n < 1_000_000_000_000_000)
}

fn one_by_one(s: &str) -> Option<Vec<String>> {
    s.chars().map(|c| c.to_digit(10).map(|d| ONES[d as usize].to_owned())).collect()
}

fn cardinal(n: u64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = n;
    for (size, name) in SCALES {
        if rest >= size {
            out.extend(cardinal(rest / size));
            out.push(name.into());
            rest %= size;
        }
    }
    if rest >= 100 {
        out.push(ONES[(rest / 100) as usize].into());
        out.push("hundred".into());
        rest %= 100;
    }
    if rest >= 20 {
        out.push(TENS[(rest / 10) as usize].into());
        rest %= 10;
        if rest == 0 {
            return out;
        }
    }
    if rest > 0 || out.is_empty() {
        out.push(ONES[rest as usize].into());
    }
    out
}

fn ordinal(n: u64) -> Vec<String> {
    let mut out = cardinal(n);
    if let Some(last) = out.pop() {
        out.push(match last.as_str() {
            "one" => "first".into(),
            "two" => "second".into(),
            "three" => "third".into(),
            "five" => "fifth".into(),
            "eight" => "eighth".into(),
            "nine" => "ninth".into(),
            "twelve" => "twelfth".into(),
            w => match w.strip_suffix('y') {
                Some(stem) => format!("{stem}ieth"),
                None => format!("{w}th"),
            },
        });
    }
    out
}

fn year(n: u64) -> Vec<String> {
    let (century, rest) = (n / 100, n % 100);
    if (2000..2010).contains(&n) {
        return cardinal(n);
    }
    let mut out = cardinal(century);
    match rest {
        0 => out.push("hundred".into()),
        1..=9 => out.extend(["oh".to_owned(), ONES[rest as usize].into()]),
        _ => out.extend(cardinal(rest)),
    }
    out
}

fn time(h: &str, m: &str) -> Option<Vec<String>> {
    // "10:30am": the letters are said after it.
    let digits = m.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let half = &m[digits.len()..];
    let (hour, minute) = (whole(h)?, whole(digits)?);
    let mut out = cardinal(hour);
    if digits.len() != 2 || hour > 24 || minute > 59 {
        // A ratio or a score.
        out.push("to".into());
        out.extend(cardinal(minute));
    } else {
        match minute {
            0 if half.is_empty() => out.push("o'clock".into()),
            0 => {}
            1..=9 => out.extend(["oh".to_owned(), ONES[minute as usize].into()]),
            _ => out.extend(cardinal(minute)),
        }
    }
    if !half.is_empty() {
        out.push(half.to_uppercase());
    }
    Some(out)
}

fn money(s: &str, [one, many, small_one, small_many]: [&str; 4]) -> Option<Vec<String>> {
    let (scale, digits) = match s.chars().last()? {
        'k' | 'K' => (Some("thousand"), &s[..s.len() - 1]),
        'm' | 'M' => (Some("million"), &s[..s.len() - 1]),
        'b' | 'B' => (Some("billion"), &s[..s.len() - 1]),
        _ => (None, s),
    };
    if let Some(scale) = scale {
        return Some(after(after(say(digits)?, scale), many));
    }
    let (big, small) = digits.split_once('.').unwrap_or((digits, ""));
    let n = whole(big)?;
    if small.len() > 2 {
        return Some(after(say(digits)?, many));
    }
    let cents = if small.is_empty() { 0 } else { whole(small)? * if small.len() == 1 { 10 } else { 1 } };
    let mut out = Vec::new();
    if n > 0 || cents == 0 {
        out = after(cardinal(n), if n == 1 { one } else { many });
    }
    if cents > 0 {
        if !out.is_empty() {
            out.push("and".into());
        }
        out.extend(after(cardinal(cents), if cents == 1 { small_one } else { small_many }));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(s: &str) -> String {
        say(s).map(|w| w.join(" ")).unwrap_or_else(|| "-".into())
    }

    #[test]
    fn whole_numbers() {
        for (n, want) in [
            ("0", "zero"), ("7", "seven"), ("20", "twenty"), ("42", "forty two"), ("100", "one hundred"), ("315", "three hundred fifteen"), ("1,250", "one thousand two hundred fifty"),
            ("1000000", "one million"), ("007", "zero zero seven"), ("-5", "minus five"), ("#3", "number three"),
        ] {
            assert_eq!(said(n), want);
        }
    }

    #[test]
    fn years_and_orders() {
        for (n, want) in [
            ("1998", "nineteen ninety eight"), ("1905", "nineteen oh five"), ("2000", "two thousand"), ("2005", "two thousand five"), ("2026", "twenty twenty six"), ("1900", "nineteen hundred"),
            ("1990s", "nineteen nineties"), ("1st", "first"), ("22nd", "twenty second"), ("30th", "thirtieth"), ("12th", "twelfth"), ("9000", "nine thousand"),
        ] {
            assert_eq!(said(n), want);
        }
    }

    #[test]
    fn times_money_and_ranges() {
        for (n, want) in [
            ("10:30", "ten thirty"), ("9:05", "nine oh five"), ("9:00", "nine o'clock"), ("9:00am", "nine AM"), ("3:1", "three to one"), ("$5", "five dollars"), ("$1", "one dollar"),
            ("£0.50", "fifty pence"), ("$4.05", "four dollars and five cents"), ("$2M", "two million dollars"), ("5-10", "five to ten"), ("3.14", "three point one four"), ("50%", "fifty percent"),
            ("1.2.3", "one point two point three"),
        ] {
            assert_eq!(said(n), want);
        }
    }

    #[test]
    fn what_is_not_a_number() {
        for s in ["word", "MP4", "a1", "", "$", "1st2", ","] {
            assert_eq!(said(s), "-", "{s}");
        }
        // Too big to say as one number: digit by digit, never a crash.
        assert!(said("99999999999999999999999").starts_with("nine nine"));
        assert_eq!(said("99,999,999,999,999,999,999,999"), "-");
    }
}
