//! Who speaks in a chat: when one of the voices is somebody, all are.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use crate::lexicon::{is_family, is_given};
use crate::pattern::Regex;
use crate::scan::{Finding, NOT_SWEPT};
use crate::words::is_in_dictionary;

static VOICE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^[ \t]*(?:[\[(]?\d{1,2}[:h]\d\d(?::\d\d)?(?: ?[APap][Mm])?[\])]?[ \t,-]*)?(?P<v>\p{L}[\p{L}'’.-]{1,15}):[ \t]+\S",
    )
    .ok()
});

/// Voices that are a function, and labels that look like a voice.
#[rustfmt::skip]
const ROLES: &[&str] = &[
    "user", "assistant", "system", "human", "ai", "bot", "agent", "support", "customer", "client", "host", "guest", "me", "you", "moi", "toi", "them", "note", "notes", "nb", "ps", "re", "from",
    "to", "cc", "bcc", "subject", "date", "objet", "de", "sent", "teacher", "student", "doctor", "patient", "nurse", "interviewer", "interviewee", "narrator", "speaker", "caller", "operator",
    "alice", "manager", "boss", "todo", "fix", "feat", "chore", "docs", "name", "error", "warning", "info", "debug", "question", "answer", "role", "input", "output", "example", "max", "min",
];

/// Adds the voices that nothing found, when the lines are those of a chat.
pub(crate) fn complete(text: &str, findings: &mut Vec<Finding>) {
    let Some(voice) = VOICE.as_ref() else {
        return;
    };
    let mut voices: HashMap<String, Vec<Range<usize>>> = HashMap::new();
    for line in voice.captures_iter(text) {
        if let Some(name) = line.get(1) {
            voices
                .entry(name.as_str().to_lowercase())
                .or_default()
                .push(name.range());
        }
    }
    let lines: usize = voices.values().map(Vec::len).sum();
    let back = voices.values().any(|places| places.len() >= 2);
    if voices.len() < 2 || lines < 3 || !back || voices.len() > 12 {
        return;
    }
    // A form has labels, each of them once: "Name:", "City:".
    let label = |name: &&String| {
        !ROLES.contains(&name.as_str())
            && !is_given(name)
            && !is_family(name)
            && is_in_dictionary(name)
    };
    if voices.keys().filter(label).count() * 2 > voices.len() {
        return;
    }
    let found = |places: &Vec<Range<usize>>| {
        places.iter().any(|place| {
            findings.iter().any(|f| {
                f.entity == "PERSON" && f.range.start < place.end && f.range.end > place.start
            })
        })
    };
    if !voices.values().any(found) {
        return;
    }
    let mut more = Vec::new();
    for (name, places) in &voices {
        let somebody = is_given(name) || is_family(name) || !is_in_dictionary(name);
        if ROLES.contains(&name.as_str()) || !somebody || found(places) {
            continue;
        }
        more.extend(places.iter().map(|place| Finding {
            range: place.clone(),
            entity: "PERSON",
            score: NOT_SWEPT,
        }));
    }
    findings.extend(more);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, name: &str) -> Vec<String> {
        let start = text.find(name).unwrap();
        let mut findings = vec![Finding {
            range: start..start + name.len(),
            entity: "PERSON",
            score: 0.9,
        }];
        complete(text, &mut findings);
        let mut names: Vec<String> = findings[1..]
            .iter()
            .map(|f| text[f.range.clone()].to_owned())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    #[test]
    fn every_voice_of_a_chat_is_somebody() {
        let chat = "Ray: whats the code\nDeborah: the old one\nRay: cool\n";
        assert_eq!(found(chat, "Deborah"), ["Ray"]);
        assert!(found("Name: Deborah\nCity: Reno\nJob: cook\n", "Deborah").is_empty());
        assert!(found("User: hi\nDeborah: hello\nUser: bye\n", "Deborah").is_empty());
    }
}
