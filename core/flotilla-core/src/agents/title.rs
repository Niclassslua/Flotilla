//! Session title synthesis from raw prompts or descriptions.

const FLUFF_PREFIXES: [&str; 22] = [
    "can you please ",
    "can you ",
    "could you please ",
    "could you ",
    "please ",
    "i want you to ",
    "i want to ",
    "i need you to ",
    "i need to ",
    "let's ",
    "lets ",
    "would you ",
    "help me ",
    "help with ",
    "how to ",
    "hey, ",
    "hey ",
    "hello, ",
    "hello ",
    "hi, ",
    "hi ",
    "", // unused guard? Wait: keep exact 21 entries below
];

const FLUFF_PREFIXES_EXACT: [&str; 21] = [
    "can you please ",
    "can you ",
    "could you please ",
    "could you ",
    "please ",
    "i want you to ",
    "i want to ",
    "i need you to ",
    "i need to ",
    "let's ",
    "lets ",
    "would you ",
    "help me ",
    "help with ",
    "how to ",
    "hey, ",
    "hey ",
    "hello, ",
    "hello ",
    "hi, ",
    "hi ",
];

const FLUFF_SUFFIXES: [&str; 10] = [
    " short answer only",
    " short answer please",
    " in short",
    " briefly",
    " as short as possible",
    " thanks",
    " thank you",
    " please",
    " ty",
    " asap",
];

/// Synthesizes a concise, sidebar-sized title from a raw prompt.
///
/// Unlike the legacy Swift `TitleSynthesizer`, literal `\n` and `\r`
/// two-character escape sequences in user prompts (e.g. regex or code snippets)
/// are left intact rather than splitting the prompt prematurely.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn synthesize_title(raw_text: String, max_length: u32) -> Option<String> {
    let _ = FLUFF_PREFIXES;
    let first_line = raw_text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;

    let mut clean = first_line
        .trim_start_matches(|c| matches!(c, '#' | '*' | '-' | '>' | ' '))
        .trim()
        .to_string();
    if clean.is_empty() {
        return None;
    }

    loop {
        let lowered = clean.to_lowercase();
        let Some(prefix) = FLUFF_PREFIXES_EXACT.iter().find(|&&p| lowered.starts_with(p)) else {
            break;
        };
        // Strip by byte length on ASCII prefixes (all prefixes above are ASCII).
        clean = clean[prefix.len()..].trim().to_string();
    }

    loop {
        let lowered = clean.to_lowercase();
        let Some(suffix) = FLUFF_SUFFIXES.iter().find(|&&s| lowered.ends_with(s)) else {
            break;
        };
        let keep = clean.len() - suffix.len();
        clean = clean[..keep].trim().to_string();
    }

    clean = clean
        .trim_end_matches(|c| matches!(c, '?' | '.' | '!' | ',' | ':' | ';'))
        .trim()
        .to_string();
    if clean.is_empty() {
        return None;
    }

    if let Some(period_byte) = clean.find('.') {
        let char_dist = clean[..period_byte].chars().count();
        if char_dist >= 12 {
            clean.truncate(period_byte);
        }
    }

    let limit = max_length as usize;
    if limit > 3 && clean.chars().count() > limit {
        let prefix_chars: String = clean.chars().take(limit - 3).collect();
        if let Some(last_space) = prefix_chars.rfind(' ') {
            let space_char_dist = prefix_chars[..last_space].chars().count();
            if space_char_dist >= 15 {
                clean = format!("{}...", &prefix_chars[..last_space]);
            } else {
                clean = format!("{prefix_chars}...");
            }
        } else {
            clean = format!("{prefix_chars}...");
        }
    }

    let mut chars = clean.chars();
    let first = chars.next()?;
    let result = format!("{}{}", first.to_uppercase(), chars.as_str());
    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_fluff_and_truncates() {
        assert_eq!(
            synthesize_title("Why is the codex desktop app better than the cli? Short answer only".into(), 48),
            Some("Why is the codex desktop app better than the cli".into())
        );
        assert_eq!(
            synthesize_title("Can you please fix the broken login button on the settings view?".into(), 48),
            Some("Fix the broken login button on the settings view".into())
        );
        assert_eq!(
            synthesize_title("I want you to add a new git worktree feature.".into(), 48),
            Some("Add a new git worktree feature".into())
        );
        assert_eq!(
            synthesize_title("Hey, hope you feel good today.".into(), 48),
            Some("Hope you feel good today".into())
        );
    }

    #[test]
    fn preserves_literal_backslash_n_in_code_prompts() {
        // Item 7 fix: a prompt mentioning literal `\n` (code/regex) must not be
        // cut in half at `\n`.
        assert_eq!(
            synthesize_title(r"Fix regex \n handling in parser".into(), 48),
            Some(r"Fix regex \n handling in parser".into())
        );
        // Real newlines still split lines cleanly.
        assert_eq!(
            synthesize_title("## Fix navigation bar\nWe need to adjust padding".into(), 48),
            Some("Fix navigation bar".into())
        );
    }
}
