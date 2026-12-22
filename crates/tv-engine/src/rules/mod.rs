//! Rules, one module per family.

use crate::rule::Rule;

mod american;
mod bare;
mod codes;
mod contact;
mod credentials;
mod everyday;
mod exchanges;
mod finance;
mod identity;
pub(crate) mod nearby;
mod network;
pub(crate) mod people;
mod resources;
mod situated;
mod tokens;
mod unnamed;
mod world;

pub(crate) const FAMILIES: &[&[Rule]] = &[
    tokens::SHAPES,
    tokens::RULES,
    credentials::RULES,
    finance::CHECKED,
    finance::RULES,
    identity::CHECKED,
    identity::RULES,
    contact::RULES,
    network::RULES,
    nearby::RULES,
    exchanges::RULES,
    crate::handles::RULES,
    people::RULES,
    unnamed::RULES,
    everyday::RULES,
    situated::RULES,
    resources::RULES,
    codes::RULES,
    american::RULES,
    bare::RULES,
    world::identity::RULES,
    world::places::RULES,
    world::tier2::RULES,
];

/// Rules strict enough to run on a text whose line breaks were removed.
pub(crate) const ACROSS_LINES: &[&[Rule]] = &[tokens::SHAPES, finance::CHECKED, identity::CHECKED];

#[cfg(test)]
mod tests {
    use crate::rule::Compiled;
    use crate::samples::expand;

    #[test]
    fn every_rule_has_a_known_category() {
        for rule in super::FAMILIES.iter().flat_map(|family| family.iter()) {
            assert!(
                crate::CATEGORIES.contains(&rule.entity),
                "{}: {}",
                rule.name,
                rule.entity
            );
        }
    }

    #[test]
    fn every_rule_passes_its_examples() {
        let mut failures = Vec::new();
        for rule in super::FAMILIES.iter().flat_map(|family| family.iter()) {
            assert!(!rule.finds.is_empty(), "{} has no example", rule.name);
            let compiled = Compiled::new(rule).expect(rule.name);
            let values = |text: &str| {
                let mut values = Vec::new();
                compiled.find(text, |range| values.push(text[range].to_owned()));
                values
            };
            for (text, value) in rule.finds {
                let (text, value) = (expand(text), expand(value));
                let found = values(&text);
                if !found.contains(&value) {
                    failures.push(format!("{}: {text:?} gave {found:?}", rule.name));
                }
            }
            for text in rule.ignores {
                let found = values(&expand(text));
                if !found.is_empty() {
                    failures.push(format!("{}: {text:?} gave {found:?}", rule.name));
                }
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }
}
