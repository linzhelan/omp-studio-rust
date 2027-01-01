//! A bounded transcript viewport. Paging changes presentation only: indexes
//! always refer to the original message vector; neither RPC history nor export is edited.
use std::ops::Range;

pub const PAGE_SIZE: usize = 40;
pub const PREVIEW_BYTES: usize = 24 * 1024;
const FOLLOW_DISTANCE: f32 = 48.;
const POSITION_EPSILON: f32 = 1.;

#[derive(Clone, Copy, Debug, Default)]
pub struct Position {
    pub offset: f32,
    pub maximum: f32,
}
impl Position {
    pub fn at_bottom(self) -> bool {
        (self.maximum - self.offset).abs() <= FOLLOW_DISTANCE
    }
    fn same(self, other: Self) -> bool {
        (self.offset - other.offset).abs() <= POSITION_EPSILON
            && (self.maximum - other.maximum).abs() <= POSITION_EPSILON
    }
}

/// The live tail follows only if the reader is actually near the end. If the
/// reader scrolls away and another completed message arrives, freeze exactly
/// the previously mounted interval. Explicit pages never move on append.
#[derive(Debug)]
pub struct Pager {
    fixed: Option<Range<usize>>,
    rendered: Option<Range<usize>>,
    position: Option<Position>,
    follow: bool,
}
impl Default for Pager {
    fn default() -> Self {
        Self {
            fixed: None,
            rendered: None,
            position: None,
            follow: true,
        }
    }
}
impl Pager {
    pub fn is_tail(&self) -> bool {
        self.fixed.is_none()
    }
    pub fn should_follow(&mut self, position: Position) -> bool {
        if !self.is_tail() {
            return false;
        }
        let prior = self.position.replace(position);
        // Repeated observations during one layout frame do not cancel a pending
        // follow correction. If Markdown grew without a user scroll, keep following.
        self.follow = if prior.is_none() || position.at_bottom() {
            true
        } else if let Some(previous) = prior {
            if position.same(previous) {
                self.follow
            } else {
                self.follow
                    && position.maximum > previous.maximum + POSITION_EPSILON
                    && (position.offset - previous.offset).abs() <= POSITION_EPSILON
            }
        } else {
            false
        };
        self.follow
    }
    pub fn range(&mut self, total: usize, position: Position) -> Range<usize> {
        let follow = self.should_follow(position);
        if self.fixed.is_none()
            && !follow
            && let Some(before) = self.rendered.as_ref()
            && total > before.end
        {
            self.fixed = Some(before.clone());
        }
        let result = if let Some(fixed) = self.fixed.as_ref() {
            // The transcript may be cleared/replaced (or a search result may
            // disappear); never leave indexes outside the available items.
            if fixed.start >= total && total > 0 {
                let end = total;
                let range = end.saturating_sub(PAGE_SIZE)..end;
                self.fixed = Some(range.clone());
                range
            } else {
                fixed.start.min(total)..fixed.end.min(total)
            }
        } else {
            total.saturating_sub(PAGE_SIZE)..total
        };
        self.rendered = Some(result.clone());
        result
    }
    pub fn previous(&mut self) {
        if let Some(range) = self.rendered.as_ref()
            && range.start > 0
        {
            let end = range.start;
            self.fixed = Some(end.saturating_sub(PAGE_SIZE)..end);
            self.follow = false;
            self.position = None;
        }
    }
    pub fn next(&mut self, total: usize) {
        if let Some(range) = self.rendered.as_ref()
            && range.end < total
        {
            let start = range.end;
            self.fixed = Some(start..start.saturating_add(PAGE_SIZE).min(total));
            self.follow = false;
            self.position = None;
        }
    }
    pub fn latest(&mut self) {
        *self = Self::default();
    }
    /// Locate an original item while keeping useful context mounted around it.
    pub fn reveal(&mut self, item: usize, total: usize) -> Option<usize> {
        if item >= total {
            return None;
        }
        let start = item
            .saturating_sub(PAGE_SIZE / 3)
            .min(total.saturating_sub(PAGE_SIZE));
        let range = start..start.saturating_add(PAGE_SIZE).min(total);
        self.fixed = Some(range.clone());
        self.rendered = Some(range);
        self.follow = false;
        self.position = None;
        Some(item - start)
    }
    pub fn following(&self) -> bool {
        self.is_tail() && self.follow
    }
}

/// Incremental result indexes avoid rescanning an entire history on every
/// streamed token. Appends are scanned once; explicit in-place message edits
/// invalidate their suffix before the next query render.
#[derive(Default, Debug)]
pub struct SearchIndex {
    query: String,
    matches: Vec<usize>,
    scanned: usize,
}
impl SearchIndex {
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn invalidate_from(&mut self, index: usize) {
        if index < self.scanned {
            self.matches
                .truncate(self.matches.partition_point(|hit| *hit < index));
            self.scanned = index;
        }
    }
    pub fn refresh(
        &mut self,
        query: &str,
        total: usize,
        mut matches: impl FnMut(usize) -> bool,
    ) -> &[usize] {
        if total < self.scanned {
            self.invalidate_from(total);
        }
        if self.query != query {
            // Extending a nonempty substring query can only remove previous
            // matches. This avoids scanning large unmatched message contents
            // again for each character typed.
            if !self.query.is_empty() && query.starts_with(&self.query) {
                self.matches.retain(|index| matches(*index));
            } else {
                self.matches.clear();
                self.scanned = 0;
            }
            self.query = query.to_owned();
        }
        for index in self.scanned..total {
            if matches(index) {
                self.matches.push(index);
            }
        }
        self.scanned = total;
        &self.matches
    }
}

pub fn preview(text: &str, full: bool) -> (&str, bool) {
    if full || text.len() <= PREVIEW_BYTES {
        (text, false)
    } else {
        (&text[..text.floor_char_boundary(PREVIEW_BYTES)], true)
    }
}
pub fn live_preview(text: &str, full: bool) -> (&str, bool) {
    if full || text.len() <= PREVIEW_BYTES {
        (text, false)
    } else {
        (
            &text[text.ceil_char_boundary(text.len() - PREVIEW_BYTES)..],
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bottom() -> Position {
        Position {
            offset: 500.,
            maximum: 500.,
        }
    }
    fn reading() -> Position {
        Position {
            offset: 120.,
            maximum: 500.,
        }
    }
    #[test]
    fn history_pages_are_bounded_and_cover_every_message() {
        let mut pager = Pager::default();
        let total = 100_003;
        let mut range = pager.range(total, bottom());
        assert_eq!(range, 99963..100003);
        let mut checked = range.len();
        while range.start > 0 {
            let end = range.start;
            pager.previous();
            range = pager.range(total, reading());
            assert_eq!(range.end, end);
            assert!(range.len() <= PAGE_SIZE);
            checked += range.len();
        }
        assert_eq!(checked, total);
        pager.next(total);
        assert_eq!(pager.range(total, reading()), 3..43);
        pager.latest();
        assert_eq!(pager.range(total, bottom()), 99963..100003);
    }
    #[test]
    fn append_freezes_reader_and_does_not_move_old_page() {
        let mut pager = Pager::default();
        assert_eq!(pager.range(100, bottom()), 60..100);
        assert_eq!(pager.range(100, reading()), 60..100);
        assert_eq!(pager.range(101, reading()), 60..100);
        assert!(!pager.is_tail());
        assert_eq!(pager.range(600, reading()), 60..100);
        pager.next(600);
        assert_eq!(pager.range(600, reading()), 100..140);
        pager.latest();
        assert_eq!(pager.range(600, bottom()), 560..600);
        assert_eq!(pager.range(601, bottom()), 561..601);
    }
    #[test]
    fn layout_growth_preserves_follow_but_actual_scroll_does_not() {
        let mut pager = Pager::default();
        pager.range(100, bottom());
        let grown = Position {
            offset: 500.,
            maximum: 900.,
        };
        assert!(pager.should_follow(grown));
        assert!(pager.should_follow(grown));
        assert!(!pager.should_follow(Position {
            offset: 250.,
            maximum: 900.
        }));
        assert!(!pager.should_follow(Position {
            offset: 250.,
            maximum: 1200.
        }));
        assert!(pager.should_follow(Position {
            offset: 1200.,
            maximum: 1200.
        }));
    }
    #[test]
    fn locating_search_hit_keeps_original_index_and_bounds() {
        let mut pager = Pager::default();
        let offset = pager.reveal(923, 2000).unwrap();
        let range = pager.range(2000, reading());
        assert_eq!(range.start + offset, 923);
        assert!(range.len() <= PAGE_SIZE);
        assert_eq!(pager.range(3000, reading()), range);
        assert_eq!(pager.reveal(3000, 3000), None);
        assert!(pager.range(5, reading()).end <= 5);
    }
    #[test]
    fn search_index_scans_appends_only_and_honors_in_place_edits() {
        let mut index = SearchIndex::default();
        let mut scanned = 0;
        let total = 100_000;
        let hits = index.refresh("test", total, |j| {
            scanned += 1;
            j % 100 == 0
        });
        assert_eq!(hits.len(), 1000);
        assert_eq!(scanned, total);
        let hits = index.refresh("test", total, |_| panic!("unchanged history was rescanned"));
        assert_eq!(hits.len(), 1000);
        let hits = index.refresh("test", total + 1, |j| {
            scanned += 1;
            j == total
        });
        assert_eq!(hits.last(), Some(&total));
        assert_eq!(scanned, total + 1);
        index.invalidate_from(total - 2);
        let hits = index.refresh("test", total + 1, |j| j == total - 1);
        assert_eq!(hits.last(), Some(&(total - 1)));
        let mut narrowed = 0;
        let hits = index.refresh("testing", total + 1, |j| {
            narrowed += 1;
            j == 0
        });
        assert_eq!(hits, &[0]);
        assert_eq!(narrowed, 1001);
        let mut widened = 0;
        let hits = index.refresh("tes", total + 1, |j| {
            widened += 1;
            j == 42
        });
        assert_eq!(hits, &[42]);
        assert_eq!(widened, total + 1);
    }

    #[test]
    fn previews_preserve_unicode_and_full_original() {
        let source = "你好🚀".repeat(PREVIEW_BYTES);
        let (head, shortened) = preview(&source, false);
        assert!(shortened && head.len() <= PREVIEW_BYTES && source.starts_with(head));
        let (tail, shortened) = live_preview(&source, false);
        assert!(shortened && tail.len() <= PREVIEW_BYTES && source.ends_with(tail));
        assert_eq!(preview(&source, true), (&source[..], false));
    }
}
