//! String primitives that behave like the Swift originals, so ports produce
//! identical output. Each notes the Swift API it mirrors.

/// `CharacterSet.whitespaces`: tab plus Unicode space separators (Zs).
pub(crate) fn is_whitespace(c: char) -> bool {
    matches!(c, '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

/// `trimmingCharacters(in: .whitespaces)`.
pub(crate) fn trim_ws(s: &str) -> &str {
    s.trim_matches(is_whitespace)
}

/// `trimmingCharacters(in: .whitespacesAndNewlines)`: Unicode White_Space,
/// which is the same set as Foundation's.
pub(crate) fn trim_ws_nl(s: &str) -> &str {
    s.trim_matches(char::is_whitespace)
}

/// `String.count`: extended grapheme clusters.
pub(crate) fn char_count(s: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    s.graphemes(true).count()
}

/// `String.prefix(n)` in Characters.
pub(crate) fn char_prefix(s: &str, n: usize) -> &str {
    use unicode_segmentation::UnicodeSegmentation;
    match s.grapheme_indices(true).nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// `split(separator: "\n", omittingEmptySubsequences: false)`. Swift compares
/// Characters and "\r\n" is one Character, so a CRLF break does not split.
// ponytail: replicates a Swift quirk (CRLF lines run together); drop for plain
// `split('\n')` once no Swift parser remains to stay identical to.
pub(crate) fn lines(raw: &str) -> Vec<&str> {
    let bytes = raw.as_bytes();
    let mut out = vec![];
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' && !(i > 0 && bytes[i - 1] == b'\r') {
            out.push(&raw[start..i]);
            start = i + 1;
        }
    }
    out.push(&raw[start..]);
    out
}

/// `split(separator: "\n")` (empty lines omitted).
pub(crate) fn non_empty_lines(raw: &str) -> Vec<&str> {
    lines(raw).into_iter().filter(|l| !l.is_empty()).collect()
}

/// `Int(String)`: optional sign, ASCII digits, no whitespace.
pub(crate) fn int(s: &str) -> Option<i64> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `Double(String)` for decimal input (Swift also accepts hex floats; git never prints them).
pub(crate) fn double(s: &str) -> Option<f64> {
    if s.is_empty() || s.trim() != s {
        return None;
    }
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn crlf_does_not_split() {
        assert_eq!(super::lines("a\r\nb\nc"), vec!["a\r\nb", "c"]);
        assert_eq!(super::int("+5"), Some(5));
        assert_eq!(super::int(" 5"), None);
    }
}
