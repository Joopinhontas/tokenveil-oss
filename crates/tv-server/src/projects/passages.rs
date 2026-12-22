//! Cuts a document into extracts without losing what was found in it.
//!
//! An extract alone says less than its document: half of a private key is not
//! a key for the engine. So the whole document is analysed, and each extract
//! keeps the ranges that were found there.

use tv_core::{Detected, EngineError, EntityType, Escape, RestorePolicy, Session, Span};

use crate::error::ApiResult;
use crate::veil::Findings;

/// Aim for the length of an extract, in bytes: a few paragraphs.
const LENGTH: usize = 1500;

/// A text with its sensitive ranges.
#[derive(Clone)]
pub struct Spanned {
    pub text: String,
    pub spans: Vec<Span>,
    /// For an extract, the text of its document just before and just after
    /// it. Never sent: a value that the conversation knows may start in one
    /// extract and end in the next.
    pub around: (String, String),
}

impl Spanned {
    pub fn new(text: String) -> Self {
        Self {
            text,
            spans: Vec::new(),
            around: Default::default(),
        }
    }

    /// The extract between its neighbours, and where it starts and ends
    /// there. `None` for a whole text.
    pub fn in_place(&self) -> Option<(Spanned, usize, usize)> {
        let (before, after) = &self.around;
        if before.is_empty() && after.is_empty() {
            return None;
        }
        let start = before.len();
        let spans = self.spans.iter().map(|span| Span {
            start: span.start + start,
            end: span.end + start,
            ..span.clone()
        });
        let wider = Spanned {
            spans: spans.collect(),
            text: format!("{before}{}{after}", self.text),
            around: Default::default(),
        };
        Some((wider, start, start + self.text.len()))
    }

    pub fn detected(&self) -> Detected<'_> {
        Detected {
            text: &self.text,
            spans: self.spans.clone(),
        }
    }
}

/// What was found in `text`, with its own scores, and every other place where
/// the values found occur: an extract may hold a name that was only recognised
/// elsewhere in its document. `findings` must come from that text only.
pub fn located(findings: &Findings, text: &str) -> ApiResult<Vec<Span>> {
    let mut spans: Vec<Span> = findings.detected().flatten().cloned().collect();
    let mut session = Session::new();
    let masked = findings.mask_alone(&mut session)?.text;
    let mut masked = replaced(&session, &masked, text)
        .ok_or_else(|| EngineError::Detection("ranges do not match their document".into()))?;
    // What was found is already there, and a doubtful range stays doubtful.
    masked.retain(|place| !is_covered(place, &spans));
    spans.append(&mut masked);
    Ok(spans)
}

/// Whether the ranges of `spans`, put together, hold the whole of `place`.
fn is_covered(place: &Span, spans: &[Span]) -> bool {
    let mut at = place.start;
    while at < place.end {
        let further = spans.iter().filter(|s| s.start <= at && at < s.end);
        match further.map(|span| span.end).max() {
            Some(end) => at = end,
            None => return false,
        }
    }
    true
}

/// Ranges of `text` that `session` replaced to give `masked`. `None` when the
/// two cannot be matched: nothing may be sent then.
pub fn replaced(session: &Session, masked: &str, text: &str) -> Option<Vec<Span>> {
    let everything = RestorePolicy::everything();
    let mut spans = Vec::new();
    let mut at = 0;
    let mut rest = masked;
    while !rest.is_empty() {
        let token = token_at(rest).map(|(token, entity)| {
            let value = session.restore(token, Escape::None, &everything).text;
            (token, entity, value)
        });
        // A token that the document quotes stands for nothing here.
        let value = token.filter(|(token, _, value)| token != value);
        let (read, length) = match value {
            Some((token, entity, value)) => {
                let end = at + value.len();
                if text.get(at..end) != Some(value.as_str()) {
                    return None;
                }
                spans.push(Span {
                    start: at,
                    end,
                    entity,
                    // The session no longer tells which ones were doubtful:
                    // those come with the findings.
                    score: 1.0,
                });
                (token.len(), value.len())
            }
            None => {
                let first = rest.chars().next().map_or(0, char::len_utf8);
                let next = rest[first..].find('<');
                let next = next.map_or(rest.len(), |next| first + next);
                if text.get(at..at + next) != Some(&rest[..next]) {
                    return None;
                }
                (next, next)
            }
        };
        at += length;
        rest = &rest[read..];
    }
    (at == text.len()).then_some(spans)
}

/// The token that `text` starts with, as written by a [`Session`].
fn token_at(text: &str) -> Option<(&str, EntityType)> {
    let inside = text.strip_prefix('<')?;
    let end = inside.find('>')?;
    let (name, number) = inside[..end].rsplit_once('_')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let entity = EntityType::new(name).ok()?;
    Some((&text[..end + 2], entity))
}

/// Extracts that cover the whole document, cut between paragraphs, lines or
/// words, and never inside a sensitive range. Each one knows its neighbours.
pub fn cut(document: &Spanned) -> Vec<Spanned> {
    let text = document.text.as_str();
    let mut bounds = vec![0];
    let mut start = 0;
    while start < text.len() {
        start = end_of_passage(text, start, &document.spans);
        bounds.push(start);
    }
    let mut passages = Vec::new();
    for (index, pair) in bounds.windows(2).enumerate() {
        let &[start, end] = pair else { continue };
        if text[start..end].trim().is_empty() {
            continue;
        }
        let spans = document
            .spans
            .iter()
            .filter(|span| span.start >= start && span.end <= end)
            .map(|span| Span {
                start: span.start - start,
                end: span.end - start,
                ..span.clone()
            })
            .collect();
        let before = index.checked_sub(1).and_then(|index| bounds.get(index));
        let after = bounds.get(index + 2);
        passages.push(Spanned {
            text: text[start..end].to_owned(),
            spans,
            around: (
                before.map_or("", |&from| &text[from..start]).to_owned(),
                after.map_or("", |&to| &text[end..to]).to_owned(),
            ),
        });
    }
    passages
}

fn end_of_passage(text: &str, start: usize, spans: &[Span]) -> usize {
    let mut limit = start + LENGTH;
    if limit >= text.len() {
        return text.len();
    }
    while !text.is_char_boundary(limit) {
        limit -= 1;
    }
    let window = &text[start..limit];
    let end = ["\n\n", "\n", " "]
        .iter()
        .filter_map(|separator| Some(window.rfind(separator)? + separator.len()))
        .find(|length| *length > LENGTH / 2)
        .map_or(limit, |length| start + length);
    // Ranges may overlap: go before the first one, else after the last one.
    let across = |end: usize| {
        spans
            .iter()
            .filter(move |span| span.start < end && end < span.end)
    };
    let mut before = end;
    while let Some(first) = across(before).map(|span| span.start).min() {
        before = first;
    }
    if before > start {
        return before;
    }
    let mut after = end;
    while let Some(last) = across(after).map(|span| span.end).max() {
        after = last;
    }
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spanned(text: &str, secret: &str) -> Spanned {
        let spans = text.match_indices(secret).map(|(start, found)| Span {
            start,
            end: start + found.len(),
            entity: EntityType::new("PRIVATE_KEY").unwrap(),
            score: 1.0,
        });
        Spanned {
            spans: spans.collect(),
            text: text.to_owned(),
            around: Default::default(),
        }
    }

    fn check(document: &Spanned, secret: &str) -> usize {
        let passages = cut(document);
        let joined: String = passages.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(joined, document.text);
        let mut found = 0;
        for passage in &passages {
            for span in &passage.spans {
                assert_eq!(&passage.text[span.start..span.end], secret);
                found += 1;
            }
        }
        assert_eq!(found, document.spans.len(), "a range was lost");
        passages.len()
    }

    #[test]
    fn a_range_is_never_cut() {
        let secret = "line of a key\n".repeat(20);
        let filler = "Café crème, \u{1f600} et thé. ".repeat(45);
        for padding in 0..40 {
            let text = format!("{}{filler}{secret}{filler}", "é".repeat(padding));
            assert!(check(&spanned(&text, &secret), &secret) > 1);
        }
        let long = "secret words ".repeat(400);
        check(&spanned(&format!("a {long}b"), &long), &long);
        check(&spanned(&long, &long), &long);
    }

    #[test]
    fn overlapping_ranges_stay_together() {
        let text = "word ".repeat(1000);
        let range = |start, end| Span {
            start,
            end,
            entity: EntityType::new("A").unwrap(),
            score: 1.0,
        };
        let document = Spanned {
            spans: vec![
                range(0, 1200),
                range(1000, 1499),
                range(1400, 2100),
                range(2000, 2600),
            ],
            text,
            around: Default::default(),
        };
        let spans: usize = cut(&document).iter().map(|p| p.spans.len()).sum();
        assert_eq!(spans, 4);
    }
}
