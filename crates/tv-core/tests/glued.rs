//! A value the session already knows must not leave in clear because of
//! what stands next to it. One test per class of value, for both origins and
//! every kind of neighbour.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use tv_core::*;

const ORIGINS: [Origin; 2] = [Origin::External, Origin::Model];

/// Letters, digits, accents, underscores, capitals, nothing, and one side
/// only.
const NEIGHBOURS: [(&str, &str); 10] = [
    ("pre", "post"),
    ("x", "y"),
    ("1", "2"),
    ("é", "è"),
    ("_", "_"),
    ("X", "Y"),
    ("", ""),
    ("a", ""),
    ("", "9"),
    ("É", "ß"),
];

/// Sends `text` with an engine that sees nothing in it.
fn resend(session: &mut Session, origin: Origin, text: &str) -> String {
    let batch = [(
        origin,
        Detected {
            text,
            spans: Vec::new(),
        },
    )];
    let done = session.anonymize_with_origins(&batch, &DetectOptions::default());
    done.unwrap().remove(0).text
}

/// A session that learnt `value` once, standing alone.
fn knowing(category: &str, value: &str) -> Session {
    let mut session = Session::new();
    let batch = [Detected {
        text: value,
        spans: vec![Span {
            start: 0,
            end: value.len(),
            entity: entity(category),
            score: 0.9,
        }],
    }];
    session
        .anonymize(&batch, &DetectOptions::default())
        .unwrap();
    session
}

fn secret() -> String {
    ["Zk9q", "Tr7L", "mX2w"].concat()
}

#[test]
fn credentials_and_structured_values_are_masked_whatever_surrounds_them() {
    let secret = secret();
    let card = ["4970", "1012", "3456", "7890"].concat();
    let values = [
        ("API_SECRET", secret.as_str()),
        ("PASSWORD", "admin"),
        ("PASSWORD", "hunter2!"),
        ("PRIVATE_KEY", "MIIEvQIBADANBgkq"),
        ("EMAIL_ADDRESS", "zoe.lebrun@corp.example"),
        ("IBAN_CODE", "FR7630006000011234567890189"),
        ("CREDIT_CARD", card.as_str()),
        ("FR_NIR", "285017512345678"),
        ("PHONE_NUMBER", "0612345678"),
        ("IP_ADDRESS", "10.20.30.40"),
        ("HOSTNAME", "db-prod-07.corp.example"),
        ("CUSTOMER_REF", "CLI-2024-00042"),
    ];
    for (category, value) in values {
        for origin in ORIGINS {
            for (before, after) in NEIGHBOURS {
                let mut session = knowing(category, value);
                let text = format!("a {before}{value}{after} b {value}{value}");
                let sent = resend(&mut session, origin, &text);
                assert!(!sent.contains(value), "{category} {origin:?}: {sent}");
                assert_eq!(restore(&session, &sent), text, "{category} {origin:?}");
            }
        }
    }
}

#[test]
fn the_probe_of_the_review_no_longer_leaks() {
    let secret = secret();
    for origin in ORIGINS {
        let mut session = knowing("API_SECRET", &secret);
        let sent = resend(&mut session, origin, &format!("pre{secret}post"));
        assert_eq!(sent, "pre<API_SECRET_1>post");
    }
}

#[test]
fn a_short_credential_is_masked_as_a_whole_word_only() {
    for origin in ORIGINS {
        let mut session = knowing("PASSWORD", "abc");
        let sent = resend(&mut session, origin, "abc, x=abc; abc1 _abc_ abcd xabc");
        assert_eq!(
            sent,
            "<PASSWORD_1>, x=<PASSWORD_1>; <PASSWORD_1>1 _<PASSWORD_1>_ abcd xabc"
        );
    }
    // A single character is never searched for.
    let mut session = knowing("PASSWORD", "z");
    assert_eq!(resend(&mut session, Origin::External, "z zz"), "z zz");
}

#[test]
fn a_name_is_masked_next_to_anything_but_a_letter_of_the_same_word() {
    for (category, name) in [
        ("PERSON", "Lebrun"),
        ("LOCATION", "Paris"),
        ("ORGANIZATION", "Acme"),
        ("PERSON", "Max"),
    ] {
        for origin in ORIGINS {
            for (before, after) in [
                ("1", "2"),
                ("_", "_"),
                ("", ""),
                ("get", "Invoice"),
                ("«", "»"),
            ] {
                let mut session = knowing(category, name);
                let text = format!("a {before}{name}{after} b");
                let sent = resend(&mut session, origin, &text);
                assert!(!sent.contains(name), "{category} {origin:?}: {sent}");
                assert_eq!(restore(&session, &sent), text);
            }
            // Inside a longer word it is another word: `Max` and `Maximum`.
            for (before, after) in [("x", "y"), ("é", "è"), ("", "imum"), ("X", "")] {
                let mut session = knowing(category, name);
                let text = format!("a {before}{name}{after} b");
                assert_eq!(resend(&mut session, origin, &text), text);
            }
        }
    }
}

#[test]
fn a_name_the_model_glued_keeps_its_token_so_it_cannot_come_back_in_clear() {
    for (before, after) in [("x", "y"), ("é", "è"), ("", "s"), ("X", "")] {
        let session = knowing("PERSON", "Lebrun");
        let written = format!("voir {before}<PERSON_1>{after} et <PERSON_1>.");
        let shown = session.restore(&written, Escape::None, &RestorePolicy::everything());
        assert_eq!(
            shown.text,
            format!("voir {before}<PERSON_1>{after} et Lebrun.")
        );
        assert_eq!(shown.withheld, [(entity("PERSON"), 1)].into());
        for origin in ORIGINS {
            let sent = resend(&mut session.clone(), origin, &shown.text);
            assert!(!sent.contains("Lebrun"), "{origin:?}: {sent}");
        }
    }
}

#[test]
fn a_name_stays_restorable_next_to_digits_underscores_and_capitals() {
    let session = knowing("PERSON", "Lebrun");
    for (before, after) in [("1", "2"), ("_", "_"), ("get", "Invoice"), ("/", ".txt")] {
        let written = format!("{before}<PERSON_1>{after}");
        let shown = session.restore(&written, Escape::None, &RestorePolicy::everything());
        assert_eq!(shown.text, format!("{before}Lebrun{after}"));
        for origin in ORIGINS {
            let sent = resend(&mut session.clone(), origin, &shown.text);
            assert_eq!(sent, written, "{origin:?}");
        }
    }
}

#[test]
fn json_escapes_around_a_name_are_read_as_the_characters_they_stand_for() {
    let session = knowing("PERSON", "lebrun");
    let policy = RestorePolicy::everything();
    let json = |text: &str| session.restore(text, Escape::Json, &policy).text;
    // A line break, a tab or a quote before the name: it stands alone.
    assert_eq!(json(r#"a\n<PERSON_1>\tb"#), r#"a\nlebrun\tb"#);
    assert_eq!(json(r#"\"<PERSON_1>\""#), r#"\"lebrun\""#);
    assert_eq!(json(r#"\\<PERSON_1>"#), r#"\\lebrun"#);
    // An escaped letter is a letter: the name would be glued to it.
    assert_eq!(json(r#"\u00e9<PERSON_1>"#), r#"\u00e9<PERSON_1>"#);
    assert_eq!(json(r#"<PERSON_1>\u00e9"#), r#"<PERSON_1>\u00e9"#);
    // A lowercase letter outside the basic plane, written as two escapes.
    assert_eq!(
        json(r#"<PERSON_1>\ud835\udc1a"#),
        r#"<PERSON_1>\ud835\udc1a"#
    );
    assert_eq!(json(r#"<PERSON_1>\ud83d\ude00"#), r#"lebrun\ud83d\ude00"#);
    // A backslash followed by `n` in the decoded text: glued to a letter.
    assert_eq!(json(r#"\\n<PERSON_1>"#), r#"\\n<PERSON_1>"#);
}

#[test]
fn a_name_detected_glued_is_then_masked_everywhere() {
    for origin in ORIGINS {
        let mut session = Session::new();
        let text = "xLebruny";
        let batch = [Detected {
            text,
            spans: vec![Span {
                start: 1,
                end: 7,
                entity: entity("PERSON"),
                score: 0.9,
            }],
        }];
        let options = DetectOptions::default();
        let sent = session.anonymize(&batch, &options).unwrap().remove(0);
        assert_eq!(sent.text, "x<PERSON_1>y");
        assert_eq!(
            restore(&session, &sent.text),
            text,
            "round trip stays exact"
        );

        let again = resend(&mut session, origin, "xLebruny et zLebrunw et Lebrun");
        assert_eq!(again, "x<PERSON_1>y et z<PERSON_1>w et <PERSON_1>");
        let stored = serde_json::to_string(&session).unwrap();
        let mut reloaded: Session = serde_json::from_str(&stored).unwrap();
        assert_eq!(resend(&mut reloaded, origin, "aLebrunb"), "a<PERSON_1>b");
    }
}

#[test]
fn a_value_next_to_a_live_token_is_judged_on_what_the_token_stands_for() {
    let mut session = knowing("PERSON", "lebrun");
    let text = "morel<PERSON_1>";
    let batch = [(
        Origin::Model,
        Detected {
            text,
            spans: vec![Span {
                start: 0,
                end: 5,
                entity: entity("PERSON"),
                score: 0.9,
            }],
        },
    )];
    let options = DetectOptions::default();
    let sent = session.anonymize_with_origins(&batch, &options).unwrap();
    assert_eq!(sent[0].text, "<PERSON_2><PERSON_1>");
    // `morel` was glued to the value of the token: it is searched anywhere.
    assert_eq!(
        resend(&mut session, Origin::External, "xmorelx"),
        "x<PERSON_2>x"
    );
}

#[test]
fn a_long_value_is_found_again_in_full() {
    let key = format!("-----BEGIN KEY-----{}-----END KEY-----", "Qk9x".repeat(400));
    for origin in ORIGINS {
        let mut session = knowing("PRIVATE_KEY", &key);
        let text = format!("x{key}y and {}", &key[..200]);
        let sent = resend(&mut session, origin, &text);
        assert_eq!(sent, format!("x<PRIVATE_KEY_1>y and {}", &key[..200]));
        assert_eq!(restore(&session, &sent), text);
    }
}

/// Each spelling of the value is masked and comes back as it was written.
fn masks_every_spelling(category: &str, value: &str, spellings: &[&str]) {
    for origin in ORIGINS {
        for spelling in spellings {
            let mut session = knowing(category, value);
            let text = format!("a {spelling} b, {value}.");
            let sent = resend(&mut session, origin, &text);
            assert!(!sent.contains(spelling), "{category} {origin:?}: {sent}");
            assert!(!sent.contains(value), "{category} {origin:?}: {sent}");
            assert_eq!(restore(&session, &sent), text, "{category} {origin:?}");
            // The same request again gives the same bytes.
            assert_eq!(resend(&mut session, origin, &text), sent);
        }
    }
}

#[test]
fn other_spellings_of_a_known_value_are_masked() {
    masks_every_spelling(
        "PERSON",
        "Zo\u{e9} Lebrun",
        &[
            "ZO\u{c9} LEBRUN",
            "Zoe Lebrun",
            "Zo\u{e9}\u{a0}Lebrun",
            "Zo\u{e9}\nLebrun",
            "Zoe\u{301} Lebrun",
            "Zo\u{e9} Le\u{200b}brun",
            r"Zo\u00e9 Lebrun",
            r"Zo\u00E9\u0020Lebrun",
            "Zo%C3%A9%20Lebrun",
            "Zo&eacute; Lebrun",
            "Zo&#233;&nbsp;Lebrun",
        ],
    );
    masks_every_spelling(
        "EMAIL_ADDRESS",
        "zoe.lebrun@corp.example",
        &[
            "Zoe.Lebrun@Corp.Example",
            "zoe.lebrun%40corp.example",
            r"zoe.lebrun\u0040corp.example",
            "zoe.lebrun&#64;corp.example",
            "zoe.lebrun&#x40;corp.example",
        ],
    );
    let secret = secret();
    let quoted = format!("{secret}\"x\\y");
    masks_every_spelling(
        "API_SECRET",
        &quoted,
        &[
            &quoted.to_uppercase(),
            &quoted.to_lowercase(),
            &format!(r#"{secret}\"x\\y"#),
            &format!("{secret}%22x%5Cy"),
            &format!("{secret}%22x%5cy"),
            &format!("{secret}&quot;x\\y"),
        ],
    );
}

#[test]
fn a_name_in_lowercase_is_another_word() {
    for origin in ORIGINS {
        let mut session = knowing("PERSON", "Max");
        let sent = resend(&mut session, origin, "max(a, b), MAX, Max, m\u{e0}x");
        assert_eq!(sent, "max(a, b), <PERSON_2>, <PERSON_1>, m\u{e0}x");
        // A name learnt in lowercase has no such limit.
        let mut session = knowing("PERSON", "lebrun");
        let sent = resend(&mut session, origin, "Lebrun LEBRUN lebrun");
        assert_eq!(sent, "<PERSON_2> <PERSON_3> <PERSON_1>");
    }
}

#[test]
fn a_variant_of_a_name_still_needs_to_be_a_word() {
    let mut session = knowing("PERSON", "Lebrun");
    let text = "LEBRUNETTE XLEBRUN getLEBRUN LEBRUN2024";
    assert_eq!(
        resend(&mut session, Origin::External, text),
        "LEBRUNETTE XLEBRUN get<PERSON_2> <PERSON_2>2024"
    );
}

/// Counts the runs of the engine it wraps.
struct Counting<'a>(&'a Rules, std::sync::atomic::AtomicUsize);

impl Engine for Counting<'_> {
    fn version(&self) -> &str {
        "test"
    }
    fn detect(&self, text: &str, options: &DetectOptions) -> Result<Vec<Span>, EngineError> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.detect(text, options)
    }
}

#[test]
fn an_escaped_value_is_shown_decoded_to_the_engine() {
    let mail = rules(&[("EMAIL_ADDRESS", r"[a-zé.]+@[a-z.]+\.[a-z]+", 0.9)]);
    for (text, expected) in [
        (
            r#"{"email": "jean\u0040example.com"}"#,
            r#"{"email": "<EMAIL_ADDRESS_1>"}"#,
        ),
        (
            "mailto:jean%40example.com?x=1",
            "mailto:<EMAIL_ADDRESS_1>?x=1",
        ),
        ("<a>jean&#64;example.com</a>", "<a><EMAIL_ADDRESS_1></a>"),
        (
            r"ren\u00e9@example.com, 100% sure",
            "<EMAIL_ADDRESS_1>, 100% sure",
        ),
    ] {
        let mut session = Session::new();
        let sent = anon(&mut session, &mail, text);
        assert_eq!(sent, expected);
        assert_eq!(restore(&session, &sent), text);
    }
}

#[test]
fn a_text_without_escape_costs_one_run_of_the_engine() {
    let mail = rules(&[("EMAIL_ADDRESS", r"[a-z.]+@[a-z.]+\.[a-z]+", 0.9)]);
    let runs = |text: &str| {
        let engine = Counting(&mail, std::sync::atomic::AtomicUsize::new(0));
        let found = Detected::detect(&engine, text, &DetectOptions::default()).unwrap();
        (engine.1.into_inner(), found.spans.len())
    };
    assert_eq!(
        runs("write to jean@example.com, 100% & more \\ done"),
        (1, 1)
    );
    // One more run for the one kind of escape that decodes something, and
    // the address seen in both runs is reported once.
    assert_eq!(runs(r"jean@example.com and luc\u0040example.com"), (2, 2));
}

#[test]
fn a_range_outside_the_decoded_text_blocks_the_request() {
    struct Wrong;
    impl Engine for Wrong {
        fn version(&self) -> &str {
            "test"
        }
        fn detect(&self, text: &str, _: &DetectOptions) -> Result<Vec<Span>, EngineError> {
            Ok(vec![Span {
                start: text.len(),
                end: text.len() + 1,
                entity: entity("PERSON"),
                score: 0.9,
            }])
        }
    }
    let options = DetectOptions::default();
    assert!(Detected::detect(&Wrong, r"a\u0040b", &options).is_err());
}

#[test]
fn a_name_after_a_json_escape_does_not_become_a_substring_search() {
    for origin in ORIGINS {
        let mut session = knowing("PERSON", "Max");
        let nested = r#"{"out": "line\nMax said\tMax"}"#;
        let sent = resend(&mut session, origin, nested);
        assert_eq!(sent, r#"{"out": "line\n<PERSON_1> said\t<PERSON_1>"}"#);
        assert_eq!(restore(&session, &sent), nested);
        assert_eq!(resend(&mut session, origin, "Maximum"), "Maximum");
    }
}

#[test]
fn a_value_in_base64_is_masked_with_its_whole_run() {
    // `admin` as the manifest of a Kubernetes secret holds it.
    let manifest = "data:\n  password: YWRtaW4=\n";
    for origin in ORIGINS {
        let mut session = knowing("PASSWORD", "admin");
        let sent = resend(&mut session, origin, manifest);
        assert_eq!(sent, "data:\n  password: <PASSWORD_2>\n");
        assert_eq!(restore(&session, &sent), manifest);
    }
    // Seen for the first time: the engine reads the decoded text.
    let engine = rules(&[("PASSWORD", r"password: \S+", 0.9)]);
    let mut session = Session::new();
    let sent = anon(&mut session, &engine, manifest);
    assert!(!sent.contains("YWRtaW4"), "{sent}");
    assert_eq!(restore(&session, &sent), manifest);
}

#[test]
fn a_long_number_is_found_however_it_is_grouped() {
    let phone = "06 39 98 12 45";
    let iban = "FR76 3000 6000 0112 3456 7890 189";
    let card = ["4970", "1012", "3456", "7890"].join(" ");
    for (category, value, spellings) in [
        (
            "PHONE_NUMBER",
            phone,
            vec![
                "0639981245".to_owned(),
                "06.39.98.12.45".to_owned(),
                "06-39-98-12-45".to_owned(),
                "+33 6 39 98 12 45".to_owned(),
                "+33639981245".to_owned(),
            ],
        ),
        (
            "IBAN_CODE",
            iban,
            vec![iban.replace(' ', ""), iban.to_lowercase()],
        ),
        (
            "CREDIT_CARD",
            card.as_str(),
            vec![card.replace(' ', ""), card.replace(' ', "-")],
        ),
    ] {
        for origin in ORIGINS {
            for spelling in &spellings {
                let mut session = knowing(category, value);
                let text = format!("ref: {spelling}, again {value}.");
                let sent = resend(&mut session, origin, &text);
                let token = format!("<{category}_");
                assert_eq!(sent.matches(&token).count(), 2, "{spelling}: {sent}");
                assert!(!sent.contains(spelling.as_str()), "{spelling}: {sent}");
                assert_eq!(restore(&session, &sent), text, "{spelling}");
            }
        }
    }
    // Another number that only contains it stays.
    let mut session = knowing("PHONE_NUMBER", phone);
    let other = "id 106399812459 and 10 63 99 81 24 59";
    assert_eq!(resend(&mut session, Origin::External, other), other);
}

#[test]
fn a_name_of_several_words_is_found_in_other_shapes() {
    for origin in ORIGINS {
        for spelling in [
            "claire morel",
            "CLAIRE MOREL",
            "claire.morel",
            "claire_morel",
            "Claire-Morel",
            "claire+morel",
            "claire%20morel",
            "Morel Claire",
            "MOREL Claire",
            "morel.claire",
        ] {
            let mut session = knowing("PERSON", "Claire Morel");
            let text = format!("from {spelling}@corp, by Claire Morel");
            let sent = resend(&mut session, origin, &text);
            assert_eq!(sent.matches("<PERSON_").count(), 2, "{spelling}: {sent}");
            assert!(!sent.to_lowercase().contains("morel"), "{spelling}: {sent}");
            assert_eq!(restore(&session, &sent), text, "{spelling}");
        }
    }
}

#[test]
fn a_word_of_a_known_name_is_masked_alone_unless_it_is_common() {
    for origin in ORIGINS {
        let mut session = knowing("PERSON", "Claire Morel");
        let text = "Morel a dit: une eau claire. Claire, MOREL, morel, Morelle.";
        let sent = resend(&mut session, origin, text);
        // `Claire` is also a common word and `morel` has no capital.
        assert_eq!(
            sent,
            "<PERSON_2> a dit: une eau claire. Claire, <PERSON_3>, morel, Morelle."
        );
        assert_eq!(restore(&session, &sent), text);
        // Only for people: a word of an organisation stays a word.
        let mut session = knowing("ORGANIZATION", "Acme Nord Conseil");
        let text = "Conseil du jour, par acme nord conseil";
        let sent = resend(&mut session, origin, text);
        assert_eq!(sent, "Conseil du jour, par <ORGANIZATION_2>");
    }
}

#[test]
fn a_phone_number_is_the_same_with_or_without_its_country_code() {
    for (national, abroad) in [
        ("06 39 98 12 45", "+33 6 39 98 12 45"),
        ("0470 12 34 56", "+32 470 12 34 56"),
        ("079 123 45 67", "+41 79 123 45 67"),
        ("621 123 456", "+352 621 123 456"),
        ("514-555-0199", "+1 514 555 0199"),
        ("0470 12 34 56", "0032470123456"),
    ] {
        for (known, written) in [(national, abroad), (abroad, national)] {
            for origin in ORIGINS {
                let mut session = knowing("PHONE_NUMBER", known);
                let text = format!("call {written} or {known}.");
                let sent = resend(&mut session, origin, &text);
                assert_eq!(
                    sent, "call <PHONE_NUMBER_2> or <PHONE_NUMBER_1>.",
                    "{known} then {written}"
                );
                assert_eq!(restore(&session, &sent), text);
            }
        }
    }
    // Other numbers stay: another subscriber, a longer number.
    let mut session = knowing("PHONE_NUMBER", "0470 12 34 56");
    let other = "0470 12 34 57, 1234567470123456, 470 12 34";
    assert_eq!(resend(&mut session, Origin::External, other), other);
}
