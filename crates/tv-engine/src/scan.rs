//! Runs every rule on every reading of a text.

use std::ops::Range;

use crate::compound::Compound;
use crate::context::{account_before, Context};
use crate::cover::Cover;
use crate::dialogue::Dialogue;
use crate::dictated;
use crate::embedded::Embedded;
use crate::keyed::Keyed;
use crate::keys::is_common_word;
use crate::rule::{Compiled, Rule};
use crate::rules::{ACROSS_LINES, FAMILIES};
use crate::slots::Slots;
use crate::spoken;
use crate::table::Tables;
use crate::unexplained::{self, Unexplained};
use crate::view::View;
use crate::world::Phones;

/// A sensitive range of the input.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Finding {
    pub(crate) range: Range<usize>,
    pub(crate) entity: &'static str,
    pub(crate) score: f32,
}

/// Credentials win over anything they overlap: restoring them is restricted.
const CREDENTIAL: f32 = 1.0;
pub(crate) const IDENTIFIER: f32 = 0.95;

/// A password such as `admin`. It is masked where it stands and is not a
/// credential for the core, which would mask the word in every other text.
pub(crate) const COMMON_PASSWORD: &str = "COMMON_PASSWORD";
pub(crate) const NOT_SWEPT: f32 = 0.4;

pub(crate) fn is_credential(entity: &str) -> bool {
    matches!(entity, "API_SECRET" | "PASSWORD" | "PRIVATE_KEY")
}

pub(crate) struct Scanner {
    rules: Vec<Compiled>,
    across_lines: Vec<Compiled>,
    keyed: Keyed,
    context: Context,
    dialogue: Dialogue,
    tables: Tables,
    embedded: Embedded,
    phones: Phones,
    unexplained: Unexplained,
    compound: Compound,
    slots: Slots,
}

impl Scanner {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        let compile = |families: &[&'static [Rule]]| {
            families
                .iter()
                .flat_map(|family| family.iter())
                .map(Compiled::new)
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            rules: compile(FAMILIES)?,
            across_lines: compile(ACROSS_LINES)?,
            keyed: Keyed::new()?,
            context: Context::new()?,
            dialogue: Dialogue::new()?,
            tables: Tables::new()?,
            embedded: Embedded::new()?,
            phones: Phones::new(),
            unexplained: Unexplained::new()?,
            compound: Compound::new()?,
            slots: Slots::new()?,
        })
    }

    /// Findings on the folded text and on each of its decodings.
    pub(crate) fn scan(&self, folded: &View, decoded: &[View]) -> Vec<Finding> {
        let mut findings = Vec::new();
        let mut unexplained = Vec::new();
        let views: Vec<&View> = std::iter::once(folded).chain(decoded).collect();
        let readings = in_parallel(folded.text.len(), &views, |view| {
            let mut read = Vec::new();
            self.read(&view.text, |range, entity, score| {
                read.push((range, entity, score));
            });
            read
        });
        for (view, read) in views.into_iter().zip(readings) {
            for (range, entity, score) in read {
                let found = finding(view.origin(range), entity);
                let score = score.unwrap_or(found.score);
                findings.push(Finding { score, ..found });
            }
            self.unexplained.find(&view.text, |range| {
                unexplained.push(finding(view.origin(range), unexplained::ENTITY));
            });
            let mut place = |range, entity, score| {
                unexplained.push(Finding {
                    range: view.origin(range),
                    entity,
                    score,
                });
            };
            self.compound.find(&view.text, &mut place);
            self.slots.find(&view.text, &mut place);
            for (range, text) in self.embedded.find(&view.text) {
                if let Some(entity) = self.worst(&text) {
                    findings.push(finding(view.origin(range), entity));
                }
            }
        }
        // A rule that knows what the number is names it.
        let known = Cover::new(findings.iter().map(|known| known.range.clone()));
        unexplained.retain(|number| !known.holds(&number.range));
        findings.append(&mut unexplained);
        if let Some((joined, breaks)) = folded.unwrapped() {
            for rule in &self.across_lines {
                rule.find(&joined.text, |range| {
                    let after = breaks.partition_point(|b| *b <= range.start);
                    // A value that continues on the next line fills it: otherwise the
                    // next line is something else, glued by the removed break.
                    let filled = !is_credential(rule.rule.entity)
                        || !joined.text[range.end..]
                            .starts_with([' ', '\t', ':', '=', '-', '_', '.', '/', ',']);
                    if filled && breaks.get(after).is_some_and(|b| *b < range.end) {
                        findings.push(finding(joined.origin(range), rule.rule.entity));
                    }
                });
            }
        }
        findings
    }

    /// Values of `text` that answer what `previous`, the turn before it, asks.
    pub(crate) fn answer(&self, previous: &str, text: &str) -> Vec<Finding> {
        let folded = View::folded(text);
        let mut findings = Vec::new();
        self.dialogue
            .find_answer(previous, &folded.text, |range, entity| {
                let common = is_credential(entity) && is_common_word(&folded.text[range.clone()]);
                let entity = if common { COMMON_PASSWORD } else { entity };
                findings.push(finding(folded.origin(range), entity));
            });
        findings
    }

    /// Every rule on one reading, with a score where the rule is not certain.
    fn read(&self, text: &str, mut report: impl FnMut(Range<usize>, &'static str, Option<f32>)) {
        let mut doubtful = Vec::new();
        self.certain(
            text,
            |range, entity| report(range, entity, None),
            &mut doubtful,
        );
        for (range, entity, score) in doubtful {
            report(range, entity, Some(score));
        }
    }

    fn certain(
        &self,
        text: &str,
        mut found: impl FnMut(Range<usize>, &'static str),
        doubtful: &mut Vec<(Range<usize>, &'static str, f32)>,
    ) {
        let mut found = |mut range: Range<usize>, entity: &'static str| {
            if is_credential(entity) {
                // "1990#": the key that ends a code is a part of it.
                let keypad = text[range.clone()].bytes().all(|b| b.is_ascii_digit());
                if keypad && text[range.end..].starts_with(['#', '*']) {
                    range.end += 1;
                }
                if let Some(account) = account_before(text, &range) {
                    found(account, "SYSTEM_USER");
                }
                if is_common_word(&text[range.clone()]) {
                    return found(range, COMMON_PASSWORD);
                }
            }
            // "compte bloqué", read up to its accent.
            let cut = entity == "SYSTEM_USER"
                && text[range.end..].starts_with(|c: char| c.is_alphabetic() && !c.is_ascii());
            if !cut {
                found(range, entity);
            }
        };
        let share = self.rules.len().div_ceil(SHARES);
        let shares: Vec<&[Compiled]> = self.rules.chunks(share).collect();
        let matches = in_parallel(text.len(), &shares, |rules| {
            let mut matches = Vec::new();
            for rule in *rules {
                rule.find(text, |range| matches.push((range, rule.rule.entity)));
            }
            matches
        });
        for (range, entity) in matches.into_iter().flatten() {
            found(range, entity);
        }
        self.keyed
            .find(text, |range, kind| found(range, kind.entity()));
        self.tables.find(text, |range, entity, score| {
            match score < IDENTIFIER && !is_credential(entity) {
                true => doubtful.push((range, entity, score)),
                false => found(range, entity),
            }
        });
        self.phones.find(text, |range| found(range, "PHONE_NUMBER"));
        spoken::find(text, &mut found);
        dictated::find(text, &mut found);
        self.dialogue.find(text, &mut found);
        self.context.find(text, found);
    }

    /// What an encoded text hides, if anything: it is masked as a whole.
    fn worst(&self, text: &str) -> Option<&'static str> {
        let mut worst = None;
        self.read(text, |_, entity, _| {
            if worst.is_none() || is_credential(entity) {
                worst = Some(entity);
            }
        });
        worst
    }
}

/// Parts of the rules read at the same time on a long text.
const SHARES: usize = 4;
/// Below this, in bytes, a thread costs more than it saves.
const LONG_TEXT: usize = 8 * 1024;

/// The result of `work` on each item, in their order.
fn in_parallel<T: Sync, R: Send>(
    length: usize,
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let (Some((first, others)), true) = (items.split_first(), length >= LONG_TEXT) else {
        return items.iter().map(work).collect();
    };
    let work = &work;
    std::thread::scope(|scope| {
        let running: Vec<_> = others
            .iter()
            .map(|item| scope.spawn(move || work(item)))
            .collect();
        let mut results = vec![work(first)];
        for thread in running {
            match thread.join() {
                Ok(result) => results.push(result),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        results
    })
}

/// Score of a value that a rule explains.
pub(crate) fn field_score(entity: &str) -> f32 {
    match entity {
        COMMON_PASSWORD => NOT_SWEPT,
        _ if is_credential(entity) => CREDENTIAL,
        _ => IDENTIFIER,
    }
}

fn finding(range: Range<usize>, entity: &'static str) -> Finding {
    let score = field_score(entity);
    Finding {
        range,
        entity,
        score,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(String, &'static str)> {
        let folded = View::folded(text);
        let decoded = folded.decoded();
        let mut found: Vec<_> = Scanner::new()
            .unwrap()
            .scan(&folded, &decoded)
            .into_iter()
            .map(|f| (text[f.range].to_owned(), f.entity))
            .collect();
        found.sort();
        found.dedup();
        found
    }

    #[test]
    fn a_number_before_a_cell_hides_nothing() {
        let card = format!("4539{}", "099833197126");
        for text in [
            format!("id,card\n7,{card}"),
            format!("id,card\n7,{card},12"),
            format!("x\n2024-12-18,{card},3"),
        ] {
            assert!(
                found(&text).contains(&(card.clone(), "CREDIT_CARD")),
                "{text}"
            );
        }
    }

    #[test]
    fn instructions_and_command_results_hold_no_secret() {
        for text in [
            "Process exited with code 0\nid,name\nC-001,Camille",
            "Access denied\nC-001,Camille",
            "codes\nC-001,Camille",
            "pass the literal sentinel `<<x>>` as `prompt` instead",
            "Pass the API key with `curl` or as `header`",
            "Send the token as `bearer` in the header",
            "query \"select:<name>[,<name>...]\" to load",
            "`user`: who is asking",
            "`login`: the page shown first",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn words_in_quotes_are_still_passwords_when_stated() {
        for (text, value) in [
            ("the password is `tortue`", "tortue"),
            ("pass is \"tortue\"", "tortue"),
            ("codes\nporte: tulipe1234", "tulipe1234"),
        ] {
            assert_eq!(found(text), [(value.to_owned(), "PASSWORD")], "{text}");
        }
    }
}
