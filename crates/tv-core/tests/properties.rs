//! Properties that must hold for any input, any ranges and any session
//! state. The generators are biased towards what breaks a round trip: tokens,
//! pieces of tokens, escaped delimiters and values next to them.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use proptest::prelude::*;
use proptest::sample::{select, Index};
use tv_core::*;

const PIECES: &[&str] = &[
    "<",
    ">",
    "_",
    "PERSON",
    "person",
    "LITERAL",
    "A",
    "1",
    "2",
    "10",
    "<PERSON_1>",
    "<PERSON_2>",
    "<A_1>",
    "<LITERAL_1>",
    "<person_1>",
    "<PERSON_",
    "_1>",
    "&lt;",
    "&gt;",
    "&#60;",
    "&#x3e;",
    "\\u003c",
    "\\u003e",
    "\\",
    "\\_",
    " ",
    "\n",
    "\"",
    "é",
    "Zoé",
    "abcd",
    "ab-cd",
    "cd-ef",
    "Lebrun",
    "x",
    "-",
    "&",
    "u003",
    "Zoe",
    "ZO\u{c9}",
    "E",
    "LEBRUN",
    "%C3%A9",
    "%3C",
    "\\u00e9",
    "\\n",
    "&eacute;",
    "&amp;",
    "\u{a0}",
    "\u{200b}",
    "e\u{301}",
    "06 39 98 12 45",
    "0639981245",
    "+33 6",
    "39981245",
    "Claire Morel",
    "claire.morel",
    "Morel",
    "MOREL Claire",
    "YWRtaW4=",
    "admin",
    ".",
];

const ENTITIES: &[&str] = &["PERSON", "A", "LITERAL", "API_SECRET", "PHONE_NUMBER"];
const SCORES: &[f32] = &[0.1, 0.5, 0.9];

/// Values a session learns before the model answers. The two short ones use
/// characters no other piece of a reply has, so that they can only come back
/// through a token.
const KNOWN: &[(&str, &str)] = &[
    ("API_SECRET", "Qk9x-77Lm"),
    ("API_SECRET", "s3cr3t"),
    ("PASSWORD", "admin"),
    ("PASSWORD", "hunter2!"),
    ("PASSWORD", "q7"),
    ("PRIVATE_KEY", "wé3"),
    ("PASSWORD", "pass word"),
    ("PERSON", "lebrun"),
];

/// What a model may write around the tokens it was given: any neighbour,
/// lenient spellings, tokens nobody issued, and the long values in clear,
/// whole or in halves.
const REPLY: &[&str] = &[
    "<API_SECRET_1>",
    "<API_SECRET_2>",
    "<PASSWORD_1>",
    "<PASSWORD_2>",
    "<PASSWORD_3>",
    "<PASSWORD_4>",
    "<PRIVATE_KEY_1>",
    "<PERSON_1>",
    "&lt;PASSWORD_1&gt;",
    "< api_secret_1 >",
    "\\<PERSON\\_1\\>",
    "<PERSON_9>",
    "x",
    "A",
    "é",
    "1",
    "_",
    " ",
    "-",
    "<",
    ">",
    "\n",
    "admin",
    "adm",
    "in",
    "hunter2!",
    "hunt",
    "er2!",
    "s3cr3t",
    "pass word",
    "pass",
    " word",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(select(PIECES), 0..24).prop_map(|p| p.concat())
}

/// A range given as two positions among the character boundaries, with the
/// indexes of its category and score.
type RawSpan = (Index, Index, usize, usize);

fn raw_spans() -> impl Strategy<Value = Vec<RawSpan>> {
    let span = (
        any::<Index>(),
        any::<Index>(),
        0..ENTITIES.len(),
        0..SCORES.len(),
    );
    prop::collection::vec(span, 0..6)
}

fn boundaries(text: &str) -> Vec<usize> {
    (0..=text.len())
        .filter(|at| text.is_char_boundary(*at))
        .collect()
}

fn spans(text: &str, raw: &[RawSpan]) -> Vec<Span> {
    let cuts = boundaries(text);
    raw.iter()
        .filter_map(|(a, b, e, s)| {
            let (a, b) = (cuts[a.index(cuts.len())], cuts[b.index(cuts.len())]);
            (a != b).then(|| Span {
                start: a.min(b),
                end: a.max(b),
                entity: entity(ENTITIES[*e]),
                score: SCORES[*s],
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
struct Piece {
    text: String,
    raw: Vec<RawSpan>,
    origin: Origin,
}

type Batch = Vec<Piece>;

fn piece() -> impl Strategy<Value = Piece> {
    (text(), raw_spans(), any::<bool>()).prop_map(|(text, raw, model)| Piece {
        text,
        raw,
        origin: if model {
            Origin::Model
        } else {
            Origin::External
        },
    })
}

fn batch() -> impl Strategy<Value = Batch> {
    prop::collection::vec(piece(), 1..4)
}

fn history() -> impl Strategy<Value = Vec<Batch>> {
    prop::collection::vec(batch(), 1..4)
}

fn run(session: &mut Session, batch: &Batch) -> Vec<String> {
    let detected: Vec<(Origin, Detected<'_>)> = batch
        .iter()
        .map(|piece| {
            let detected = Detected {
                text: &piece.text,
                spans: spans(&piece.text, &piece.raw),
            };
            (piece.origin, detected)
        })
        .collect();
    session
        .anonymize_with_origins(&detected, &DetectOptions::default())
        .unwrap()
        .into_iter()
        .map(|a| a.text)
        .collect()
}

fn stored(session: &Session) -> String {
    serde_json::to_string(session).unwrap()
}

fn chunks(text: &str, cuts: &[Index]) -> Vec<String> {
    let all = boundaries(text);
    let mut at: Vec<usize> = cuts.iter().map(|c| all[c.index(all.len())]).collect();
    at.extend([0, text.len()]);
    at.sort_unstable();
    at.windows(2).map(|w| text[w[0]..w[1]].to_owned()).collect()
}

/// Whether the lowercase word at `found` touches no other letter.
fn is_whole(text: &str, word: &str, found: usize) -> bool {
    let glued = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    let end = found + word.len();
    !glued(text[..found].chars().next_back()) && !glued(text[end..].chars().next())
}

/// Reference for the sweep of a name made of lowercase letters: every
/// occurrence that is a word of its own becomes `<PERSON_1>`, and every
/// occurrence at all once `anywhere` is set.
fn mask(text: &str, word: &str, anywhere: bool) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = text[at..].find(word).map(|i| i + at) {
        let whole = anywhere || is_whole(text, word, found);
        out.push_str(&text[at..found]);
        out.push_str(if whole { "<PERSON_1>" } else { word });
        at = found + word.len();
    }
    out + &text[at..]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// External text comes back byte for byte. For text written by the
    /// model, masking changes nothing to what the text restores to: the
    /// tokens it was given still stand for their values, the rest comes
    /// back as written.
    #[test]
    fn round_trip_is_exact_for_any_input_and_any_ranges(history in history()) {
        let exact = |session: &Session, piece: &Piece, anonymized: &str| {
            let expected = match piece.origin {
                Origin::External => piece.text.clone(),
                Origin::Model => restore(session, &piece.text),
            };
            (restore(session, anonymized), expected)
        };
        let mut session = Session::new();
        let mut sent = Vec::new();
        for batch in &history {
            let out = run(&mut session, batch);
            for (piece, anonymized) in batch.iter().zip(out) {
                let (restored, expected) = exact(&session, piece, &anonymized);
                prop_assert_eq!(restored, expected);
                sent.push((piece, anonymized));
            }
        }
        // The state only grows: what was sent earlier still restores, also
        // after the session went through storage.
        let reloaded: Session = serde_json::from_str(&stored(&session)).unwrap();
        for (piece, anonymized) in &sent {
            for session in [&session, &reloaded] {
                let (restored, expected) = exact(session, piece, anonymized);
                prop_assert_eq!(restored, expected);
            }
        }
    }

    #[test]
    fn the_same_request_gives_the_same_bytes_again(history in history()) {
        let mut session = Session::new();
        for batch in &history {
            let first = run(&mut session, batch);
            let state = stored(&session);
            let mut reloaded: Session = serde_json::from_str(&state).unwrap();
            prop_assert_eq!(&run(&mut session, batch), &first);
            prop_assert_eq!(&stored(&session), &state);
            prop_assert_eq!(&run(&mut reloaded, batch), &first);
            prop_assert_eq!(&stored(&reloaded), &state);
        }
    }

    #[test]
    fn the_order_of_the_ranges_does_not_matter(batch in batch()) {
        let mut reversed = batch.clone();
        for piece in &mut reversed {
            piece.raw.reverse();
        }
        let (mut a, mut b) = (Session::new(), Session::new());
        prop_assert_eq!(run(&mut a, &batch), run(&mut b, &reversed));
        prop_assert_eq!(stored(&a), stored(&b));
    }

    #[test]
    fn the_tokens_of_the_session_stay_as_written_in_model_text(
        history in history(),
        reply in text(),
        raw in raw_spans(),
    ) {
        let mut session = Session::new();
        let mut reply = reply;
        for batch in &history {
            reply.push_str(&run(&mut session, batch).concat());
        }
        let before = session.clone();
        let piece = Piece { text: reply, raw, origin: Origin::Model };
        let out = run(&mut session, &vec![piece.clone()]).remove(0);
        // Only the withheld tokens are left by this restore: they must be
        // the same, in the same order, before and after.
        let nothing = RestorePolicy::withholding(ENTITIES.iter().map(|e| entity(e)));
        let live = |session: &Session, text: &str| {
            session.restore(text, Escape::None, &nothing).withheld
        };
        let kept = live(&before, &piece.text);
        for (category, count) in &kept {
            prop_assert!(live(&before, &out).get(category) >= Some(count));
        }
    }

    #[test]
    fn a_stream_gives_the_same_text_as_a_single_restore(
        history in history(),
        reply in text(),
        cuts in prop::collection::vec(any::<Index>(), 0..8),
        json in any::<bool>(),
        tool in any::<bool>(),
    ) {
        let mut session = Session::new();
        let mut reply = reply;
        for batch in &history {
            // The reply quotes what the model received, tokens included.
            reply.push_str(&run(&mut session, batch).concat());
        }
        let escape = if json { Escape::Json } else { Escape::None };
        let policy = if tool {
            RestorePolicy::withholding([entity("PERSON")])
        } else {
            RestorePolicy::everything()
        };
        let whole = session.restore(&reply, escape, &policy);

        let mut restorer = StreamRestorer::new(escape, policy);
        let mut streamed = String::new();
        for chunk in chunks(&reply, &cuts) {
            streamed.push_str(&restorer.push(&session, &chunk));
        }
        streamed.push_str(&restorer.finish(&session));
        prop_assert_eq!(&streamed, &whole.text);
        prop_assert_eq!(restorer.withheld(), &whole.withheld);
    }

    #[test]
    fn withheld_categories_never_come_back(history in history()) {
        let mut session = Session::new();
        let all = RestorePolicy::withholding(ENTITIES.iter().map(|e| entity(e)));
        for batch in &history {
            for anonymized in run(&mut session, batch) {
                let kept = session.restore(&anonymized, Escape::None, &all);
                prop_assert_eq!(kept.text, anonymized);
            }
        }
    }

    #[test]
    fn a_remembered_value_never_stays_in_clear_as_a_whole_word(
        words in prop::collection::vec(
            select(&["abcd", "wxyz", "lebrun", "été", "x", "7", " ", ", ", "-", "\n"][..]),
            1..30,
        ),
        secret in select(&["abcd", "wxyz", "lebrun"][..]),
        elsewhere in prop::collection::vec(
            select(&["abcd", "wxyz", "lebrun", " ", "/", "abcdx"][..]),
            0..10,
        ),
    ) {
        let texts = [words.concat(), elsewhere.concat()];
        // The engine only sees the first occurrence, in the first text.
        let first = texts[0].find(secret);
        let batch: Vec<Detected<'_>> = texts
            .iter()
            .enumerate()
            .map(|(i, text)| Detected {
                text,
                spans: first
                    .filter(|_| i == 0)
                    .map(|at| Span {
                        start: at,
                        end: at + secret.len(),
                        entity: entity("PERSON"),
                        score: 0.9,
                    })
                    .into_iter()
                    .collect(),
            })
            .collect();
        let mut session = Session::new();
        let out = session.anonymize(&batch, &DetectOptions::default()).unwrap();
        // Detected while glued to other letters, the name is from then on
        // masked wherever it appears.
        if let Some(first) = first {
            let anywhere = !is_whole(&texts[0], secret, first);
            for (text, anonymized) in texts.iter().zip(&out) {
                prop_assert_eq!(&anonymized.text, &mask(text, secret, anywhere));
            }
        }
    }

    /// Whatever the model writes around the tokens it was given, the text
    /// the client receives can be sent back, as its own words or as the
    /// model's, without a value of the session leaving in clear.
    #[test]
    fn a_restored_text_sent_back_never_exposes_a_known_value(
        learnt in prop::collection::vec((0..KNOWN.len(), any::<bool>(), 0..SCORES.len()), 1..6),
        reply in prop::collection::vec(select(REPLY), 0..24),
        cuts in prop::collection::vec(any::<Index>(), 0..6),
    ) {
        let mut session = Session::new();
        for (which, glued, score) in &learnt {
            let (category, value) = KNOWN[*which];
            // Seen alone, or stuck to a letter the first time.
            let text = format!("{}{value}", if *glued { "x" } else { "" });
            let span = Span {
                start: text.len() - value.len(),
                end: text.len(),
                entity: entity(category),
                // A doubtful name is not remembered: only credentials are.
                score: if category == "PERSON" { 0.9 } else { SCORES[*score] },
            };
            let batch = [Detected { text: &text, spans: vec![span] }];
            session.anonymize(&batch, &DetectOptions::default()).unwrap();
        }
        let reply = reply.concat();
        let shown = session.restore(&reply, Escape::None, &RestorePolicy::everything());
        let mut restorer = StreamRestorer::new(Escape::None, RestorePolicy::everything());
        let mut streamed = String::new();
        for chunk in chunks(&reply, &cuts) {
            streamed.push_str(&restorer.push(&session, &chunk));
        }
        streamed.push_str(&restorer.finish(&session));
        prop_assert_eq!(&streamed, &shown.text);

        let reloaded: Session = serde_json::from_str(&stored(&session)).unwrap();
        for origin in [Origin::External, Origin::Model] {
            for mut session in [session.clone(), reloaded.clone()] {
                let piece = Piece { text: shown.text.clone(), raw: Vec::new(), origin };
                let sent = run(&mut session, &vec![piece]).remove(0);
                for (which, _, _) in &learnt {
                    let value = KNOWN[*which].1;
                    prop_assert!(
                        !sent.contains(value),
                        "{:?}: {:?} left in {:?}, shown as {:?}", origin, value, sent, shown.text
                    );
                }
                if origin == Origin::External {
                    prop_assert_eq!(&restore(&session, &sent), &shown.text);
                }
            }
        }
    }
}
