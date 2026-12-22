//! Which parts of a text are already found, in the time of a search.

use std::ops::Range;

/// Ranges sorted by start, each with the furthest end so far.
pub(crate) struct Cover(Vec<(usize, usize)>);

impl Cover {
    pub(crate) fn new(ranges: impl Iterator<Item = Range<usize>>) -> Self {
        let mut ranges: Vec<(usize, usize)> = ranges.map(|r| (r.start, r.end)).collect();
        ranges.sort_unstable();
        let mut furthest = 0;
        for (_, end) in &mut ranges {
            furthest = furthest.max(*end);
            *end = furthest;
        }
        Self(ranges)
    }

    /// The furthest end of the ranges that start before `at`.
    fn end_before(&self, at: usize) -> usize {
        let after = self.0.partition_point(|(start, _)| *start < at);
        self.0[..after].last().map_or(0, |(_, end)| *end)
    }

    /// Whether one of the ranges holds all of `range`.
    pub(crate) fn holds(&self, range: &Range<usize>) -> bool {
        self.end_before(range.start + 1) >= range.end
    }

    /// Whether one of the ranges has a byte of `range`.
    pub(crate) fn touches(&self, range: &Range<usize>) -> bool {
        self.end_before(range.end) > range.start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_held_or_touched() {
        let cover = Cover::new([10..40, 12..14, 60..70].into_iter());
        assert!(cover.holds(&(10..40)) && cover.holds(&(20..30)));
        assert!(!cover.holds(&(39..41)) && !cover.holds(&(50..55)));
        assert!(cover.touches(&(39..41)) && cover.touches(&(0..11)));
        assert!(!cover.touches(&(40..60)) && !cover.touches(&(0..10)));
        assert!(!Cover::new(std::iter::empty()).touches(&(0..5)));
    }
}
