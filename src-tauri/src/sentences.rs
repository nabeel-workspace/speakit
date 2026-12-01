/// Maximum characters per synthesized chunk when a single sentence has no punctuation breaks.
const MAX_CHUNK_CHARS: usize = 400;

const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc", "inc", "ltd", "corp", "fig",
    "no", "vol", "approx", "est", "jan", "feb", "mar", "apr", "aug", "sep", "sept", "oct", "nov",
    "dec", "gen", "gov", "lt", "col", "sgt", "capt", "rev", "hon", "pres",
];

/// Output of splitting input text into sentences under `max_chars`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitResult {
    pub sentences: Vec<String>,
    pub was_truncated: bool,
    pub original_chars: usize,
    pub used_chars: usize,
}

/// Return true if `text` contains at least one letter or digit.
pub fn has_speakable_content(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Split `text` into speakable sentence chunks, respecting `max_chars` and preserving
/// common abbreviations (e.g. `e.g.`, `Dr.`) and decimals (`3.5`).
pub fn split_sentences(text: &str, max_chars: usize) -> SplitResult {
    let original_chars = text.chars().count();
    if max_chars == 0 || !has_speakable_content(text) {
        return SplitResult {
            sentences: Vec::new(),
            was_truncated: original_chars > max_chars && max_chars > 0,
            original_chars,
            used_chars: 0,
        };
    }

    let was_truncated = original_chars > max_chars;
    let bounded_text = if was_truncated {
        slice_to_char_limit(text, max_chars)
    } else {
        text
    };

    let mut raw_sentences = extract_raw_sentences(bounded_text);

    if was_truncated {
        // Cut at the last complete sentence end before `max_chars` when possible.
        if let Some(last) = raw_sentences.last() {
            let ends_with_terminal = last
                .trim_end_matches(['"', '\'', ')', ']', '”', '’'])
                .ends_with(['.', '!', '?']);
            if !ends_with_terminal && raw_sentences.len() > 1 {
                raw_sentences.pop();
            } else if !ends_with_terminal && raw_sentences.len() == 1 {
                // Single long sentence exceeded max_chars with no sentence boundary; trim at last space.
                if let Some(trimmed) = trim_incomplete_tail(last) {
                    raw_sentences[0] = trimmed;
                }
            }
        }
    }

    let mut sentences = Vec::new();
    for sentence in raw_sentences {
        if has_speakable_content(&sentence) {
            if sentence.chars().count() > MAX_CHUNK_CHARS {
                sentences.extend(wrap_long_sentence(&sentence, MAX_CHUNK_CHARS));
            } else {
                sentences.push(sentence);
            }
        }
    }

    let used_chars = sentences.iter().map(|s| s.chars().count()).sum();
    SplitResult {
        sentences,
        was_truncated,
        original_chars,
        used_chars,
    }
}

fn slice_to_char_limit(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => &text[..byte_idx],
        None => text,
    }
}

fn trim_incomplete_tail(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if let Some(pos) = trimmed.rfind(char::is_whitespace) {
        let head = trimmed[..pos].trim();
        if has_speakable_content(head) {
            return Some(head.to_string());
        }
    }
    None
}

fn extract_raw_sentences(input: &str) -> Vec<String> {
    let mut results = Vec::new();
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut start_byte = 0usize;
    let mut idx = 0usize;

    while idx < chars.len() {
        let (byte_pos, ch) = chars[idx];

        if ch == '\n' || ch == '\r' {
            let segment = input[start_byte..byte_pos].trim();
            if !segment.is_empty() {
                results.push(segment.to_string());
            }
            if ch == '\r' && chars.get(idx + 1).is_some_and(|&(_, next)| next == '\n') {
                idx += 1;
            }
            start_byte = chars
                .get(idx + 1)
                .map_or(input.len(), |&(next_byte, _)| next_byte);
            idx += 1;
            continue;
        }

        if ch == '.' || ch == '!' || ch == '?' {
            if ch == '.' && !is_sentence_ending_dot(input, &chars, idx) {
                idx += 1;
                continue;
            }

            // Include consecutive punctuation (e.g. "?!", "...") and closing quotes/brackets.
            let mut end_idx = idx;
            while let Some(&(_, next_ch)) = chars.get(end_idx + 1) {
                if matches!(
                    next_ch,
                    '.' | '!' | '?' | '"' | '\'' | ')' | ']' | '”' | '’'
                ) {
                    end_idx += 1;
                } else {
                    break;
                }
            }

            let next_after = chars.get(end_idx + 1).copied();
            let followed_by_boundary = match next_after {
                None => true,
                Some((_, next_ch)) => next_ch.is_whitespace(),
            };

            if followed_by_boundary {
                let end_byte = chars.get(end_idx + 1).map_or(input.len(), |&(b, _)| b);
                let segment = input[start_byte..end_byte].trim();
                if !segment.is_empty() {
                    results.push(segment.to_string());
                }
                start_byte = end_byte;
                idx = end_idx + 1;
                continue;
            }
        }

        idx += 1;
    }

    if start_byte < input.len() {
        let tail = input[start_byte..].trim();
        if !tail.is_empty() {
            results.push(tail.to_string());
        }
    }

    results
}

fn is_sentence_ending_dot(input: &str, chars: &[(usize, char)], dot_idx: usize) -> bool {
    let prev_char = dot_idx
        .checked_sub(1)
        .and_then(|i| chars.get(i))
        .map(|&(_, c)| c);
    let next_char = chars.get(dot_idx + 1).map(|&(_, c)| c);

    // Decimal or version number like 3.5 or 1.2.3
    if prev_char.is_some_and(|c| c.is_ascii_digit())
        && next_char.is_some_and(|c| c.is_ascii_digit())
    {
        return false;
    }

    // Dotted initialism/abbreviation in progress (e.g. "e.g." before 'g', "U.S." before 'S')
    if next_char.is_some_and(char::is_alphabetic) {
        return false;
    }

    // Look back at the token immediately before this dot.
    let (dot_byte, _) = chars[dot_idx];
    let prefix = &input[..dot_byte];
    let token_start = prefix
        .rfind(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\'' | '“'))
        .map_or(0, |pos| {
            pos + prefix[pos..].chars().next().map_or(1, char::len_utf8)
        });
    let token = &prefix[token_start..];

    if token.is_empty() {
        return false;
    }

    let lower = token.to_ascii_lowercase();

    // Multi-dot abbreviations such as "e.g." or "i.e." never terminate a sentence.
    if matches!(lower.as_str(), "e.g" | "i.e") {
        return false;
    }

    // Other multi-dot abbreviations (e.g. "U.S.", "a.m.") stay attached if followed by lowercase.
    if token.contains('.') {
        if let Some(after_ws) = next_non_whitespace_char(chars, dot_idx + 1) {
            if after_ws.is_lowercase() {
                return false;
            }
        }
    }

    // Single ASCII letter initial like "J." in "J. K. Rowling".
    if token.chars().count() == 1 && token.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }

    if ABBREVIATIONS.contains(&lower.as_str()) {
        return false;
    }

    true
}

fn next_non_whitespace_char(chars: &[(usize, char)], mut idx: usize) -> Option<char> {
    while let Some(&(_, ch)) = chars.get(idx) {
        if !ch.is_whitespace() {
            return Some(ch);
        }
        idx += 1;
    }
    None
}

fn wrap_long_sentence(sentence: &str, max_chunk_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut remaining = sentence.trim();

    while remaining.chars().count() > max_chunk_chars {
        let limit_byte = slice_to_char_limit(remaining, max_chunk_chars).len();
        let window = &remaining[..limit_byte];

        let split_byte = window
            .rfind([',', ';', ':'])
            .map(|p| p + 1)
            .or_else(|| window.rfind(char::is_whitespace))
            .filter(|&p| p > 0)
            .unwrap_or(limit_byte);

        let part = remaining[..split_byte].trim();
        if has_speakable_content(part) {
            chunks.push(part.to_string());
        }
        remaining = remaining[split_byte..].trim();
    }

    if has_speakable_content(remaining) {
        chunks.push(remaining.to_string());
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_text_splits_into_sentences_and_line_breaks() {
        let text = "Hello world. How are you?\nI am great! Thanks.";
        let res = split_sentences(text, 20_000);
        assert!(!res.was_truncated);
        assert_eq!(
            res.sentences,
            vec!["Hello world.", "How are you?", "I am great!", "Thanks."]
        );
    }

    #[test]
    fn abbreviations_stay_together() {
        let text = "Dr. Smith uses e.g. Rust and i.e. Piper. That works well.";
        let res = split_sentences(text, 20_000);
        assert_eq!(
            res.sentences,
            vec![
                "Dr. Smith uses e.g. Rust and i.e. Piper.",
                "That works well."
            ]
        );
    }

    #[test]
    fn decimals_and_versions_stay_together() {
        let text = "Version 3.5 costs 12.99 dollars. Next sentence here.";
        let res = split_sentences(text, 20_000);
        assert_eq!(
            res.sentences,
            vec!["Version 3.5 costs 12.99 dollars.", "Next sentence here."]
        );
    }

    #[test]
    fn no_punctuation_returns_single_sentence() {
        let text = "This selection has no ending punctuation at all";
        let res = split_sentences(text, 20_000);
        assert_eq!(
            res.sentences,
            vec!["This selection has no ending punctuation at all"]
        );
    }

    #[test]
    fn very_long_sentence_wraps_cleanly() {
        let words = vec!["word"; 150];
        let long = words.join(" ");
        assert!(long.chars().count() > MAX_CHUNK_CHARS);

        let res = split_sentences(&long, 20_000);
        assert!(res.sentences.len() >= 2);
        for chunk in &res.sentences {
            assert!(chunk.chars().count() <= MAX_CHUNK_CHARS);
        }
        assert_eq!(res.sentences.join(" "), long);
    }

    #[test]
    fn empty_and_symbols_only_return_empty() {
        assert!(split_sentences("", 20_000).sentences.is_empty());
        assert!(split_sentences("   \n\t  ", 20_000).sentences.is_empty());
        assert!(split_sentences("... --- !!! ***", 20_000)
            .sentences
            .is_empty());
        assert!(!has_speakable_content("   --- !!!   "));
    }

    #[test]
    fn max_chars_cuts_at_last_sentence_end_before_limit() {
        let text = "First sentence. Second sentence. Third sentence.";
        // "First sentence. Second sentence." is 32 chars; limit 38 cuts before "Third".
        let res = split_sentences(text, 38);
        assert!(res.was_truncated);
        assert_eq!(res.sentences, vec!["First sentence.", "Second sentence."]);
    }
}
