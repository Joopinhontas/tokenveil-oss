//! Cuts a text into pieces a model can read at once.

use std::ops::Range;

/// Text analysed per chunk, about 200 tokens: larger chunks are no faster per
/// byte, smaller ones lose context.
const CORE: usize = 800;

/// Text repeated from the previous chunk and the next one, so that a name cut
/// by a boundary is whole in one of them.
const MARGIN: usize = 96;

/// Overlapping chunks that cover `text`. Boundaries depend only on the text
/// before them: when text is appended, as in a conversation sent again with
/// one more message, all chunks but the last ones stay the same.
pub(super) fn split(text: &str) -> Vec<Range<usize>> {
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = core_end(text, start);
        let from = word_start(text, start.saturating_sub(MARGIN), start);
        let to = word_end(text, end, (end + MARGIN).min(text.len()));
        if text[start..end].contains(char::is_alphabetic) {
            chunks.push(from..to);
        }
        start = end;
    }
    chunks
}

/// End of the core: the last line break in its second half, else the last
/// space, else its full size.
fn core_end(text: &str, start: usize) -> usize {
    let limit = boundary(text, start + CORE);
    if limit == text.len() {
        return limit;
    }
    let half = boundary(text, start + CORE / 2);
    let window = &text[half..limit];
    let cut = window.rfind('\n').or_else(|| window.rfind(' '));
    cut.map_or(limit, |i| half + i + 1)
}

fn boundary(text: &str, mut at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// First word that starts in `from..to`, or `to`.
fn word_start(text: &str, from: usize, to: usize) -> usize {
    if from == 0 {
        return 0;
    }
    let from = boundary(text, from);
    text[from..to]
        .find(char::is_whitespace)
        .map_or(to, |i| from + i)
}

fn word_end(text: &str, from: usize, to: usize) -> usize {
    if to == text.len() {
        return to;
    }
    let to = boundary(text, to);
    text[from..to]
        .rfind(char::is_whitespace)
        .map_or(from, |i| from + i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(size: usize) -> String {
        "Réunion avec Zoé, puis l'équipe.\nsuite "
            .chars()
            .cycle()
            .take(size)
            .collect()
    }

    #[test]
    fn chunks_cover_the_text_and_overlap() {
        let text = sample(5000);
        let chunks = split(&text);
        assert!(chunks.len() > 5);
        assert_eq!(
            (chunks[0].start, chunks.last().unwrap().end),
            (0, text.len())
        );
        for pair in chunks.windows(2) {
            assert!(pair[1].start + MARGIN / 2 < pair[0].end);
        }
    }

    #[test]
    fn appended_text_changes_only_the_last_chunks() {
        let text = sample(5000);
        let before = split(&text[..boundary(&text, 4000)]);
        let after = split(&text);
        assert_eq!(before[..before.len() - 2], after[..before.len() - 2]);
    }

    #[test]
    fn any_text_is_split() {
        for text in [
            "",
            "a",
            &"é".repeat(3000),
            &"\n".repeat(3000),
            &"x".repeat(3000),
        ] {
            for chunk in split(text) {
                assert!(text.get(chunk).is_some());
            }
        }
    }
}
