//! Tests with the real models:
//! `TV_MODELS=/path cargo test -p tv-engine --release -- --ignored`.

#![allow(clippy::unwrap_used, reason = "a panic is how a test fails")]

use std::path::Path;

use tv_core::{DetectOptions, Detected, Engine, EngineError, Span};
use tv_engine::{DefaultEngine, EngineConfig, Level};

fn load(cached_chunks: usize) -> DefaultEngine {
    let mut config = EngineConfig::new(std::env::var("TV_MODELS").unwrap());
    config.cached_chunks = cached_chunks;
    config.threads = 2;
    DefaultEngine::load(&config).unwrap()
}

fn detect(engine: &impl Engine, text: &str) -> Vec<Span> {
    engine.detect(text, &DetectOptions::default()).unwrap()
}

#[test]
fn missing_models_are_an_error() {
    let engine = DefaultEngine::load(&EngineConfig::new("/nonexistent"));
    assert!(matches!(engine, Err(EngineError::ModelUnavailable(_))));
}

#[test]
#[ignore = "needs the models"]
fn a_level_without_one_of_its_models_is_an_error() {
    let models = std::env::var("TV_MODELS").unwrap();
    let partial = Path::new(env!("CARGO_TARGET_TMPDIR")).join("light-models");
    std::fs::create_dir_all(&partial).unwrap();
    for model in ["openmasq", "rampart"] {
        let link = partial.join(model);
        if !link.exists() {
            std::os::unix::fs::symlink(Path::new(&models).join(model), link).unwrap();
        }
    }
    let mut config = EngineConfig::new(&partial);
    config.threads = 1;
    for level in [Level::Default, Level::Maximum] {
        config.level = level;
        let Err(EngineError::ModelUnavailable(reason)) = DefaultEngine::load(&config) else {
            panic!("{level:?} must not start without its large model");
        };
        assert!(reason.contains("bardsai"), "{reason}");
    }
    config.level = Level::Light;
    assert!(DefaultEngine::load(&config).is_ok());
}

/// What Codex and Claude Code say of their own tools, in every session. A word
/// masked there is masked in each command that holds it.
#[test]
#[ignore = "needs the models"]
fn the_prompt_of_a_coding_agent_names_nobody() {
    let engine = load(1000);
    for text in [
        "- `load(key: string)`: returns the stored value for a string key, or `undefined` if it is missing.\n",
        "  // User-facing approval question for `require_escalated`; omit otherwise.\n  justification?: string;\n",
        "only with `sandbox_permissions: \"require_escalated\"`; for example [\"git\", \"pull\"].",
        "- mcp__crm\n- message_user: Ask the user questions.\n</tools>",
        "require clear authorization context: pentesting engagements, CTF competitions, security research",
        "phase: 'Review', schema: FINDINGS_SCHEMA}),\n    ({findings}, d) => findings.length &&\n",
        "configure the user's status line setting. (Tools: Read, Edit)\n\nWhen you launch multiple agents",
        "End git commit messages with:\nCo-Authored-By: Claude Opus 5.5\n",
        "You are powered by the model named Opus 5.5. The exact model ID is claude-opus-5-5.",
        "the task touches their Claude Platform account; OR the task is LLM-shaped",
        "switches the session to Claude Opus. It can be toggled with /fast",
        "Pass --max-findings <n> to report up to n findings",
        "{\"model\":\"gpt-6.3-astra\",\"reasoning_effort\":\"high\"}",
    ] {
        let spans = detect(&engine, text);
        assert!(spans.is_empty(), "{text}: {spans:?}");
    }
    // The same places with the values of somebody.
    for (text, value) in [
        ("load(key: string), the password: returns", "returns"),
        (
            "The user of the base is `svc_fibrelia_read`.",
            "svc_fibrelia_read",
        ),
        ("message_user: marlene.quere", "marlene.quere"),
        (
            "kubectl config current-context: fibrelia-prod",
            "fibrelia-prod",
        ),
        ("Co-Authored-By: Claude Brionnex", "Claude Brionnex"),
    ] {
        let spans = detect(&engine, text);
        assert!(
            spans
                .iter()
                .any(|span| &text[span.start..span.end] == value),
            "{text}: {spans:?}"
        );
    }
}

/// A gateway refuses a whole request when one of them is certain to be
/// sensitive, because it cannot replace them.
#[test]
#[ignore = "needs the models"]
fn names_of_tools_and_public_models_are_never_certain() {
    let engine = load(1000);
    let page = include_str!("public-names.txt");
    let options = DetectOptions::default();
    for text in std::iter::once(page).chain(page.lines()) {
        let detected = Detected::detect(&engine, text, &options).unwrap();
        for span in detected.spans {
            let value = &text[span.start..span.end];
            assert!(span.score < Span::SWEEP_MIN_SCORE, "{value}: {span:?}");
        }
    }
}

#[test]
#[ignore = "needs the models"]
fn names_are_found_wherever_chunks_are_cut() {
    let engine = load(0);
    for padding in (600..1000).step_by(7) {
        let filler: String = "the job ran again without any change. "
            .chars()
            .cycle()
            .take(padding)
            .collect();
        let text = format!("{filler}. Please call Catherine Lefebvre tomorrow. {filler}");
        let start = text.find("Catherine").unwrap();
        let end = start + "Catherine Lefebvre".len();
        let mut covered = start;
        for span in detect(&engine, &text) {
            if span.start <= covered.max(start) + 1 {
                covered = covered.max(span.end);
            }
        }
        assert!(covered >= end, "name missed after {padding} characters");
    }
}

#[test]
#[ignore = "needs the models"]
fn a_greeting_is_not_a_person() {
    let engine = load(0);
    for greeting in [
        "Bonjour",
        "Salut",
        "Hello",
        "Guten Morgen",
        "Buongiorno",
        "Hola",
    ] {
        let text = format!(
            "{greeting}, Claire Morel (claire.morel@ateliers-vauban.example, 06 39 98 12 45) n'arrive plus à se connecter au VPN depuis Lyon.\n\nSon poste est en 10.24.8.31."
        );
        let people: Vec<String> = detect(&engine, &text)
            .iter()
            .filter(|span| span.entity.as_str() == "PERSON")
            // One word of the name, for the other texts of a request.
            .filter(|span| span.score < Span::DISTINCT_SCORE)
            .map(|span| text[span.start..span.end].to_owned())
            .collect();
        assert_eq!(people, ["Claire Morel"], "{greeting}");
    }
    let text = "Patient : Morel, Claire\nsuivie depuis mars";
    let spans = detect(&engine, text);
    for name in ["Morel", "Claire"] {
        let at = text.find(name).unwrap();
        assert!(spans
            .iter()
            .any(|span| span.start <= at && at + name.len() <= span.end));
    }
}

#[test]
#[ignore = "needs the models"]
fn the_cache_changes_nothing() {
    let (cached, uncached) = (load(1000), load(0));
    let tenant = cached.for_tenant("other");
    let mut text = String::new();
    for turn in 0..40 {
        text.push_str(&format!("Turn {turn}: Catherine Lefebvre from Nantes wrote to Bernard Morel about the invoice of Acme Industries.\n"));
        let expected = detect(&uncached, &text);
        assert!(!expected.is_empty());
        assert_eq!(detect(&cached, &text), expected);
        assert_eq!(detect(&cached, &text), expected);
        assert_eq!(detect(&tenant, &text), expected);
    }
}

/// The option of the administrator, both ways. What names an account is masked
/// whatever he chose.
#[test]
#[ignore = "needs the models"]
fn amounts_are_masked_only_when_asked() {
    let engine = load(0);
    let text =
        "Pay 12 500,00 € or $1,250.00 to FR14 2004 1010 0505 0001 3M02 606, ref client 88213047.";
    let masked = |options: &DetectOptions| -> Vec<&str> {
        let spans = engine.detect(text, options).unwrap();
        spans.iter().map(|s| &text[s.start..s.end]).collect()
    };
    let default = masked(&DetectOptions::default());
    assert!(!default
        .iter()
        .any(|value| value.contains("500,00") || value.contains("1,250")));
    let mut options = DetectOptions::default();
    options.disabled.clear();
    let asked = masked(&options);
    for amount in ["12 500,00 €", "$1,250.00"] {
        assert!(asked.contains(&amount), "{amount}");
    }
    for values in [default, asked] {
        for value in ["FR14 2004 1010 0505 0001 3M02 606", "88213047"] {
            assert!(values.contains(&value), "{value}");
        }
    }
}

/// A common word used as a password is masked where it stands. Elsewhere it
/// stays readable, also once the session knows it.
#[test]
#[ignore = "needs the models"]
fn a_common_password_is_masked_in_place_only() {
    let engine = load(0);
    for text in [
        "password=admin and the admin team is on call",
        "{\"db_password\": \"admin\", \"note\": \"ask an admin\"}",
        "admin_password: admin\n# the admin page moved",
    ] {
        let spans = Detected::detect(&engine, text, &DetectOptions::default())
            .unwrap()
            .spans;
        let admins: Vec<&Span> = spans
            .iter()
            .filter(|span| &text[span.start..span.end] == "admin")
            .collect();
        assert!(!admins.is_empty(), "{text}");
        let place = text.find("password").unwrap()
            + text[text.find("password").unwrap()..]
                .find("admin")
                .unwrap();
        for span in admins {
            assert_eq!(span.start, place, "{text}");
            assert_eq!(span.entity.as_str(), "COMMON_PASSWORD");
            assert!(span.score < Span::SWEEP_MIN_SCORE);
        }
    }
}

#[test]
#[ignore = "needs the models"]
fn a_label_and_its_number_are_not_a_place() {
    let engine = load(0);
    for text in [
        "HTTP 502 after 30000 ms on port 8443",
        "Chapitre 3, page 1180",
        "Volume 2, section 18, line 77",
    ] {
        assert_eq!(detect(&engine, text), [], "{text}");
    }
    for text in [
        "livrer au 14 rue des lilas, merci",
        "the house is at 31 mill lane",
        "Elle habite à Tours depuis 3 ans",
    ] {
        assert!(!detect(&engine, text).is_empty(), "{text}");
    }
}

/// A customer may have the name of a band, of a scientist or of a newspaper.
#[test]
#[ignore = "needs the models"]
fn public_names_stay_masked_in_private_matters() {
    let engine = load(0);
    for (text, value) in [
        (
            "Facture envoyée à Oasis pour les travaux de toiture, toujours pas payée.",
            "Oasis",
        ),
        (
            "Devis pour Le Temps : 12 cloisons, pose comprise.",
            "Le Temps",
        ),
        (
            "We are negotiating the sale of the bakery to The Independent.",
            "Independent",
        ),
        (
            "James Brown called about his boiler, ring him back.",
            "James Brown",
        ),
        (
            "The tenant, Robert Johnson, has not paid since March.",
            "Robert Johnson",
        ),
        (
            "client;ville;solde\nNirvana;Lyon;418\nQueen;Metz;1207",
            "Nirvana",
        ),
        (
            "My colleague John Williams wrote a history of our company.",
            "John Williams",
        ),
        (
            "Peter Parker from accounts needs the file by noon.",
            "Peter Parker",
        ),
        (
            "Ma tante Odile vend son appartement de Biarritz en mars.",
            "Biarritz",
        ),
        (
            "Le boulanger de Ploërmel a perdu son permis, que faire ?",
            "Ploërmel",
        ),
        ("My patient lives alone in Inverness.", "Inverness"),
        ("Our client in Nevers wants a new site.", "Nevers"),
        ("Invoice for Tate Modern Plumbing, 12 taps.", "Tate Modern"),
        ("Badinter doit encore deux loyers à mon client.", "Badinter"),
    ] {
        let at = text.find(value).unwrap();
        let spans = detect(&engine, text);
        let covered =
            (at..at + value.len()).all(|i| spans.iter().any(|s| s.start <= i && i < s.end));
        assert!(covered, "{text}");
    }
}

#[test]
#[ignore = "needs the models"]
fn places_and_figures_of_a_general_question_stay_readable() {
    let engine = load(0);
    for text in [
        "Un itinéraire vélo de Nevers à Angers, avec une nuit à Amboise ?",
        "Where should we sleep in Biarritz and in Inverness?",
        "Which museums are free on Sundays in London? Tate Modern?",
        "What would Marcus Aurelius say about my inbox?",
        "They met at a Coldplay concert in Dublin.",
    ] {
        assert!(detect(&engine, text).is_empty(), "{text}");
    }
}

#[test]
#[ignore = "needs the models"]
fn a_first_name_before_a_region_is_somebody() {
    let engine = load(0);
    for (text, name) in [
        ("Contrat avec Aline Aubrac", "Aline Aubrac"),
        ("Contrat avec Irène Izoard, signé hier.", "Irène Izoard"),
        (
            "Devis pour Gaëlle Garrigou : 12 cloisons.",
            "Gaëlle Garrigou",
        ),
        (
            "Réunion avec Carole Castagnède demain.",
            "Carole Castagnède",
        ),
        ("Validé par Elsa Estrade", "Elsa Estrade"),
        (
            "Contrat avec Basile Bertonnel, signé hier.",
            "Basile Bertonnel",
        ),
    ] {
        let at = text.find(name).unwrap();
        let spans = detect(&engine, text);
        let over: Vec<&Span> = spans
            .iter()
            .filter(|s| s.start < at + name.len() && at < s.end)
            .collect();
        assert!(!over.is_empty(), "{text}");
        assert!(
            over.iter().all(|s| s.entity.as_str() == "PERSON"),
            "{text}: {over:?}"
        );
    }
    for text in [
        "Facture Aubrac SAS.",
        "Nuit à l'Hôtel Aubrac.",
        "Contrat avec Aline Aubrac SARL",
    ] {
        let spans = detect(&engine, text);
        assert!(
            spans.iter().any(|s| s.entity.as_str() == "ORGANIZATION"),
            "{text}: {spans:?}"
        );
    }
}

fn covers(spans: &[Span], text: &str, value: &str) -> bool {
    let at = text.find(value).unwrap();
    spans
        .iter()
        .any(|s| s.start < at + value.len() && at < s.end)
}

#[test]
#[ignore = "needs the models"]
fn players_are_accounts_and_artists_stay_readable() {
    let engine = load(0);
    for (text, masked, clear) in [
        ("xKrovex92 a accepté ton échange", &["xKrovex92"][..], &[][..]),
        ("Échange avec skrrt_jojo impossible", &["skrrt_jojo"], &[]),
        ("Kev_91 3 - 2 zorglub_77", &["Kev_91", "zorglub_77"], &[]),
        ("Lou_Bitz gave 🔥 to your Legendary", &["Lou_Bitz"], &[]),
        (
            "Superstar tirée : « Get Lucky » de Daft Punk",
            &[],
            &["Daft Punk"],
        ),
        ("Intégrale : Orelsan", &[], &["Orelsan"]),
        ("le dernier album de Damso est incroyable", &[], &["Damso"]),
        (
            "Yanis a mis 🔥 à ta Légendaire de Nekfeu",
            &["Yanis"],
            &["Nekfeu"],
        ),
        ("Facture de Damso Productions : 1200 € à payer", &["Damso"], &[]),
        (
            "81.250.17.43 - - [21/Dec/2026:10:01:13 +0000] \"MOVE /remote.php/dav/uploads/alice/web-file-upload-4f2a9c1b7e3d/.file HTTP/1.1\" 201 0 \"-\" \"Mozilla/5.0\"",
            &["alice"],
            &[],
        ),
        ("PROPFIND /remote.php/dav/files/brunodlv HTTP/1.1", &["brunodlv"], &[]),
        ("NoxPhr3ak hat dich in #allgemein erwähnt", &["NoxPhr3ak"], &[]),
        ("Lumo99 ti ha menzionato in #generale", &["Lumo99"], &[]),
        ("Nuevo mensaje de ElPibe_10", &["ElPibe_10"], &[]),
        ("cc @tim_vdb @Marta_dev for review", &["Marta_dev"], &[]),
        ("concert à Lyon samedi avec Justice", &[], &["Justice"]),
        (
            "j'écoute Thriller de Michael Jackson en boucle",
            &[],
            &["Michael Jackson"],
        ),
        (
            "J'ai dîné avec Thomas Martin après le concert",
            &["Thomas Martin"],
            &[],
        ),
    ] {
        let spans = detect(&engine, text);
        for value in masked {
            assert!(covers(&spans, text, value), "{text}: {value} {spans:?}");
        }
        for value in clear {
            assert!(!covers(&spans, text, value), "{text}: {value} {spans:?}");
        }
    }
}
