//! Terms declared by the organisation and by its people.
//!
//! A company may declare tens of thousands of them, and detection options are
//! copied for each text: the terms are shared between copies, and what
//! somebody adds goes in a small layer above the terms of everyone.

use std::collections::btree_map::{self, BTreeMap};
use std::fmt;
use std::iter::Peekable;
use std::sync::{Arc, OnceLock};

use sha2::{Digest, Sha256};

use crate::EntityType;

/// A shared layer up to this size is copied when a term is added to it. A
/// larger one is kept, and the term goes in a new layer.
const COPIED: usize = 64;
/// Layers above this number are joined: each one costs a search.
const LAYERS: usize = 4;

/// Terms that are always sensitive, with the category of each one. Cheap to
/// copy. Iterates in the order of the terms.
#[derive(Clone, Default)]
pub struct CustomTerms {
    /// A term of a layer wins over the same one in the layers before it.
    layers: Vec<Arc<TermLayer>>,
}

/// Terms added together, shared by every copy of the options that hold them.
#[derive(Default)]
pub struct TermLayer {
    terms: BTreeMap<String, EntityType>,
    digest: OnceLock<[u8; 32]>,
}

/// A copy is made to be changed: it has no digest yet.
impl Clone for TermLayer {
    fn clone(&self) -> Self {
        Self {
            terms: self.terms.clone(),
            digest: OnceLock::new(),
        }
    }
}

impl TermLayer {
    /// Identifies the terms and their categories. Computed once.
    pub fn digest(&self) -> &[u8; 32] {
        self.digest.get_or_init(|| {
            let mut hasher = Sha256::new();
            for (term, entity) in &self.terms {
                for part in [term.as_str(), entity.as_str()] {
                    hasher.update((part.len() as u64).to_le_bytes());
                    hasher.update(part);
                }
            }
            hasher.finalize().into()
        })
    }

    pub fn contains(&self, term: &str) -> bool {
        self.terms.contains_key(term)
    }

    pub fn iter(&self) -> btree_map::Iter<'_, String, EntityType> {
        self.terms.iter()
    }

    pub fn len(&self) -> usize {
        self.terms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

impl CustomTerms {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(|layer| layer.is_empty())
    }

    pub fn len(&self) -> usize {
        match self.layers.as_slice() {
            [] => 0,
            [only] => only.len(),
            _ => self.iter().count(),
        }
    }

    pub fn get(&self, term: &str) -> Option<&EntityType> {
        let mut above = self.layers.iter().rev();
        above.find_map(|layer| layer.terms.get(term))
    }

    /// Gives a term its category, whatever it had before.
    pub fn insert(&mut self, term: String, entity: EntityType) {
        self.top().insert(term, entity);
    }

    /// The place of a term, to fill it only when nothing is there.
    pub fn entry(&mut self, term: String) -> TermEntry<'_> {
        TermEntry { terms: self, term }
    }

    /// The layers, from the terms of everyone to those added last.
    pub fn layers(&self) -> &[Arc<TermLayer>] {
        &self.layers
    }

    pub fn iter(&self) -> TermsIter<'_> {
        let layers = self.layers.iter().map(|layer| layer.iter().peekable());
        TermsIter {
            layers: layers.collect(),
        }
    }

    /// The layer that takes new terms: the last one when nobody else has it.
    fn top(&mut self) -> &mut BTreeMap<String, EntityType> {
        if self.layers.len() > LAYERS {
            let terms = self.iter().map(|(t, e)| (t.clone(), e.clone())).collect();
            self.layers = vec![Arc::new(TermLayer {
                terms,
                digest: OnceLock::new(),
            })];
        }
        // No weak reference is ever made.
        let kept = |layer: &Arc<TermLayer>| Arc::strong_count(layer) > 1 && layer.len() > COPIED;
        if self.layers.last().is_none_or(kept) {
            self.layers.push(Arc::default());
        }
        let last = self.layers.len() - 1;
        let layer = Arc::make_mut(&mut self.layers[last]);
        layer.digest.take();
        &mut layer.terms
    }
}

/// Shows no term: options end up in logs, and in the keys of caches, where
/// the digest changes with any term.
impl fmt::Debug for CustomTerms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CustomTerms(")?;
        for layer in self.layers.iter().filter(|layer| !layer.is_empty()) {
            write!(f, "{}:", layer.len())?;
            for byte in layer.digest() {
                write!(f, "{byte:02x}")?;
            }
            f.write_str(" ")?;
        }
        f.write_str(")")
    }
}

pub struct TermEntry<'a> {
    terms: &'a mut CustomTerms,
    term: String,
}

impl TermEntry<'_> {
    pub fn or_insert_with(self, entity: impl FnOnce() -> EntityType) {
        if self.terms.get(&self.term).is_none() {
            self.terms.insert(self.term, entity());
        }
    }
}

impl Extend<(String, EntityType)> for CustomTerms {
    fn extend<I: IntoIterator<Item = (String, EntityType)>>(&mut self, terms: I) {
        let mut terms = terms.into_iter().peekable();
        if terms.peek().is_some() {
            self.top().extend(terms);
        }
    }
}

impl FromIterator<(String, EntityType)> for CustomTerms {
    fn from_iter<I: IntoIterator<Item = (String, EntityType)>>(terms: I) -> Self {
        let mut all = Self::default();
        all.extend(terms);
        all
    }
}

impl<'a> IntoIterator for &'a CustomTerms {
    type Item = (&'a String, &'a EntityType);
    type IntoIter = TermsIter<'a>;
    fn into_iter(self) -> TermsIter<'a> {
        self.iter()
    }
}

/// Every term once, in order.
pub struct TermsIter<'a> {
    layers: Vec<Peekable<btree_map::Iter<'a, String, EntityType>>>,
}

impl<'a> Iterator for TermsIter<'a> {
    type Item = (&'a String, &'a EntityType);

    fn next(&mut self) -> Option<Self::Item> {
        let next = self.layers.iter_mut().filter_map(|layer| layer.peek());
        let term = next.map(|(term, _)| *term).min()?;
        let mut found = None;
        for layer in &mut self.layers {
            found = layer.next_if(|(other, _)| *other == term).or(found);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(name: &str) -> EntityType {
        EntityType::new(name).unwrap()
    }

    fn many() -> CustomTerms {
        (0..1000)
            .map(|i| (format!("term{i:04}"), entity("CLIENT")))
            .collect()
    }

    #[test]
    fn what_somebody_adds_leaves_the_terms_of_everyone_shared() {
        let common = many();
        let mut own = common.clone();
        own.insert("term0003".to_owned(), entity("MINE"));
        own.insert("alone".to_owned(), entity("MINE"));
        own.entry("term0004".to_owned())
            .or_insert_with(|| entity("OTHER"));
        own.entry("new".to_owned())
            .or_insert_with(|| entity("OTHER"));
        assert!(Arc::ptr_eq(&common.layers[0], &own.layers[0]));
        assert_eq!((common.layers.len(), own.layers.len()), (1, 2));
        assert_eq!((common.len(), own.len()), (1000, 1002));
        assert_eq!(own.get("term0003"), Some(&entity("MINE")));
        assert_eq!(own.get("term0004"), Some(&entity("CLIENT")));
        assert_eq!(common.get("term0003"), Some(&entity("CLIENT")));
        assert_eq!(own.iter().next().unwrap().0, "alone");
        assert!(own.iter().map(|(term, _)| term).is_sorted());
        let third = own.iter().find(|(term, _)| *term == "term0003").unwrap();
        assert_eq!(third.1, &entity("MINE"));
    }

    #[test]
    fn many_changes_do_not_pile_up_layers() {
        let mut terms = many();
        for i in 0..20 {
            let before = terms.clone();
            terms.extend((0..100).map(|j| (format!("more{i}-{j}"), entity("CLIENT"))));
            assert_eq!(before.len() + 100, terms.len());
            assert!(terms.layers.len() <= LAYERS + 1);
        }
    }

    #[test]
    fn the_written_options_change_with_the_terms_and_show_none() {
        let terms = many();
        let written = format!("{terms:?}");
        assert!(!written.contains("term0"));
        assert_eq!(written, format!("{:?}", many()));
        let mut other = terms.clone();
        other.insert("term0001".to_owned(), entity("SECRET"));
        assert_ne!(written, format!("{other:?}"));
        assert_eq!(written, format!("{terms:?}"));
    }
}
