//! Search state: query lifecycle, de-duplicated pages, and bounded cursor walks.

use std::collections::HashSet;

use crate::error::ProviderErrorKind;
use crate::model::SearchItem;
use crate::page::{Cursor, Page};

/// Default maximum number of pages applied for one search query.
pub const MAX_SEARCH_PAGES: usize = 100;

/// Lifecycle status of a search query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchStatus {
    /// No query has been started.
    Idle,
    /// A query is active and accepts pages.
    Loading,
    /// The walk finished, either at the last page or after a bounded stop.
    Complete,
    /// The last page request failed with a provider error kind.
    Failed(ProviderErrorKind),
}

/// Errors returned by search state transitions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// The trimmed query text is empty.
    #[error("search query is empty")]
    EmptyQuery,
    /// A page was applied or requested while no query is loading.
    #[error("search is not loading a page")]
    NotLoading,
    /// The provider returned a cursor that was already seen in this walk.
    #[error("provider returned a cursor that was already seen")]
    CursorLoop,
    /// The walk reached the configured page bound while a next cursor remained.
    #[error("search exceeded the maximum of {max} pages")]
    PageLimitExceeded {
        /// Maximum number of pages allowed for one query.
        max: usize,
    },
}

/// Provider-agnostic search state with page accumulation and loop protection.
///
/// A walk starts with [`SearchState::begin`], then repeats: read the cursor
/// with [`SearchState::request_next`], fetch the page, and feed it with
/// [`SearchState::apply_page`] or [`SearchState::apply_error`]. Cursors
/// already seen or equal to the current request cursor terminate the walk with
/// `CursorLoop`; reaching the page bound terminates it with
/// `PageLimitExceeded`. In both bounded-stop cases the status becomes
/// `Complete` and collected items stay available. Items with the same
/// [`SearchItem::key`] are kept once, in first-seen order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchState {
    query: String,
    items: Vec<SearchItem>,
    seen_items: HashSet<String>,
    seen_cursors: HashSet<String>,
    next_cursor: Option<Cursor>,
    pages_applied: usize,
    max_pages: usize,
    status: SearchStatus,
}

impl SearchState {
    /// Creates an idle search state with the default page bound.
    #[must_use]
    pub fn new() -> Self {
        Self {
            query: String::new(),
            items: Vec::new(),
            seen_items: HashSet::new(),
            seen_cursors: HashSet::new(),
            next_cursor: None,
            pages_applied: 0,
            max_pages: MAX_SEARCH_PAGES,
            status: SearchStatus::Idle,
        }
    }

    /// Creates an idle search state with a custom page bound (at least one).
    #[must_use]
    pub fn with_max_pages(max_pages: usize) -> Self {
        Self {
            max_pages: max_pages.max(1),
            ..Self::new()
        }
    }

    /// Starts a new query, clearing previous results and cursors.
    ///
    /// The query is trimmed; an empty trimmed query returns `EmptyQuery`
    /// without changing the state.
    pub fn begin(&mut self, query: &str) -> Result<(), SearchError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(SearchError::EmptyQuery);
        }
        trimmed.clone_into(&mut self.query);
        self.items.clear();
        self.seen_items.clear();
        self.seen_cursors.clear();
        self.next_cursor = None;
        self.pages_applied = 0;
        self.status = SearchStatus::Loading;
        Ok(())
    }

    /// Returns the cursor to pass to the provider for the next page.
    ///
    /// `None` means the first page. Returns `NotLoading` unless a query is
    /// loading.
    pub fn request_next(&self) -> Result<Option<Cursor>, SearchError> {
        if self.status != SearchStatus::Loading {
            return Err(SearchError::NotLoading);
        }
        Ok(self.next_cursor.clone())
    }

    /// Applies a fetched page to the current walk.
    ///
    /// Unreadable or invalid pages are reported by the provider before this
    /// call. A page whose next cursor is already seen (or equal to the cursor
    /// just requested) stops the walk with `CursorLoop`. The walk also stops
    /// with `PageLimitExceeded` when the page bound is reached while a next
    /// cursor remains.
    pub fn apply_page(&mut self, page: Page<SearchItem>) -> Result<(), SearchError> {
        if self.status != SearchStatus::Loading {
            return Err(SearchError::NotLoading);
        }
        self.pages_applied += 1;
        for item in page.items {
            let key = item.key();
            if self.seen_items.insert(key) {
                self.items.push(item);
            }
        }
        let Some(cursor) = page.next else {
            self.next_cursor = None;
            self.status = SearchStatus::Complete;
            return Ok(());
        };
        let is_loop = self.seen_cursors.contains(cursor.as_str())
            || self.next_cursor.as_ref() == Some(&cursor);
        let limit_reached = self.pages_applied >= self.max_pages;
        self.next_cursor = None;
        if is_loop {
            self.status = SearchStatus::Complete;
            return Err(SearchError::CursorLoop);
        }
        self.seen_cursors.insert(cursor.as_str().to_owned());
        if limit_reached {
            self.status = SearchStatus::Complete;
            return Err(SearchError::PageLimitExceeded {
                max: self.max_pages,
            });
        }
        self.next_cursor = Some(cursor);
        Ok(())
    }

    /// Records a failed page request and ends the walk as failed.
    pub fn apply_error(&mut self, kind: ProviderErrorKind) -> Result<(), SearchError> {
        if self.status != SearchStatus::Loading {
            return Err(SearchError::NotLoading);
        }
        self.next_cursor = None;
        self.status = SearchStatus::Failed(kind);
        Ok(())
    }

    /// Returns the trimmed active query.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Returns the accumulated, de-duplicated items.
    #[must_use]
    pub fn items(&self) -> &[SearchItem] {
        &self.items
    }

    /// Returns the walk status.
    #[must_use]
    pub const fn status(&self) -> SearchStatus {
        self.status
    }

    /// Returns the cursor for the next page, when one is pending.
    #[must_use]
    pub const fn next_cursor(&self) -> Option<&Cursor> {
        self.next_cursor.as_ref()
    }

    /// Returns true when no item has been collected.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl Default for SearchState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TrackId;
    use crate::model::Track;
    use proptest::prelude::*;

    fn track(id: &str) -> SearchItem {
        SearchItem::Track(Track {
            id: TrackId::new(id),
            title: format!("Title {id}"),
            artist: "Artist".to_owned(),
            album: None,
            duration_ms: None,
        })
    }

    fn keys(state: &SearchState) -> Vec<String> {
        state.items().iter().map(SearchItem::key).collect()
    }

    #[test]
    fn empty_query_is_rejected_and_state_is_unchanged() {
        let mut state = SearchState::new();
        assert_eq!(state.begin("   "), Err(SearchError::EmptyQuery));
        assert_eq!(state.status(), SearchStatus::Idle);
        assert_eq!(state.query(), "");
        assert_eq!(state.request_next(), Err(SearchError::NotLoading));
    }

    #[test]
    fn full_walk_dedupes_items_and_terminates() {
        let mut state = SearchState::new();
        state.begin("  night  ").unwrap();
        assert_eq!(state.query(), "night");
        assert_eq!(state.request_next().unwrap(), None);
        state
            .apply_page(Page::new(
                vec![track("a"), track("b"), track("a")],
                Some(Cursor::new("c1")),
            ))
            .unwrap();
        assert_eq!(state.next_cursor().map(Cursor::as_str), Some("c1"));
        let cursor = state.request_next().unwrap();
        assert_eq!(cursor.as_ref().map(Cursor::as_str), Some("c1"));
        state
            .apply_page(Page::new(vec![track("b"), track("c")], None))
            .unwrap();
        assert_eq!(state.status(), SearchStatus::Complete);
        assert!(state.next_cursor().is_none());
        assert_eq!(keys(&state), ["track:a", "track:b", "track:c"]);
        assert_eq!(state.request_next(), Err(SearchError::NotLoading));
        assert_eq!(
            state.apply_page(Page::empty()),
            Err(SearchError::NotLoading)
        );
    }

    #[test]
    fn empty_result_completes_with_no_items() {
        let mut state = SearchState::new();
        state.begin("zzz").unwrap();
        state.apply_page(Page::empty()).unwrap();
        assert_eq!(state.status(), SearchStatus::Complete);
        assert!(state.is_empty());
    }

    #[test]
    fn provider_error_is_recorded() {
        let mut state = SearchState::new();
        state.begin("q").unwrap();
        state.apply_error(ProviderErrorKind::Network).unwrap();
        assert_eq!(
            state.status(),
            SearchStatus::Failed(ProviderErrorKind::Network)
        );
        assert_eq!(
            state.apply_error(ProviderErrorKind::Network),
            Err(SearchError::NotLoading)
        );
    }

    #[test]
    fn self_loop_cursor_and_repeated_cursor_stop_the_walk() {
        let mut state = SearchState::new();
        state.begin("q").unwrap();
        let error = state.apply_page(Page::new(vec![track("a")], Some(Cursor::new("c1"))));
        assert!(error.is_ok());
        let error = state.apply_page(Page::new(vec![track("b")], Some(Cursor::new("c1"))));
        assert_eq!(error, Err(SearchError::CursorLoop));
        assert_eq!(state.status(), SearchStatus::Complete);
        assert_eq!(keys(&state), ["track:a", "track:b"]);

        let mut state = SearchState::new();
        state.begin("q").unwrap();
        state
            .apply_page(Page::new(vec![], Some(Cursor::new("c1"))))
            .unwrap();
        state
            .apply_page(Page::new(vec![], Some(Cursor::new("c2"))))
            .unwrap();
        let error = state.apply_page(Page::new(vec![track("c")], Some(Cursor::new("c1"))));
        assert_eq!(error, Err(SearchError::CursorLoop));
        assert_eq!(keys(&state), ["track:c"]);
    }

    #[test]
    fn page_bound_stops_a_long_walk() {
        let mut state = SearchState::with_max_pages(2);
        state.begin("q").unwrap();
        state
            .apply_page(Page::new(vec![track("a")], Some(Cursor::new("c1"))))
            .unwrap();
        let error = state.apply_page(Page::new(vec![track("b")], Some(Cursor::new("c2"))));
        assert_eq!(error, Err(SearchError::PageLimitExceeded { max: 2 }));
        assert_eq!(state.status(), SearchStatus::Complete);
        assert_eq!(keys(&state), ["track:a", "track:b"]);
    }

    #[test]
    fn begin_resets_previous_walk() {
        let mut state = SearchState::new();
        state.begin("first").unwrap();
        state.apply_page(Page::new(vec![track("a")], None)).unwrap();
        state.begin("second").unwrap();
        assert_eq!(state.query(), "second");
        assert_eq!(state.status(), SearchStatus::Loading);
        assert!(state.is_empty());
        assert_eq!(state.request_next().unwrap(), None);
    }

    proptest! {
        #[test]
        fn acyclic_walk_visits_each_item_once(page_count in 1_usize..=8) {
            let mut state = SearchState::new();
            state.begin("q").unwrap();
            let mut expected = Vec::new();
            for page_index in 0..page_count {
                let mut items = Vec::new();
                for item_index in 0..2 {
                    items.push(track(&format!("p{page_index}-i{item_index}")));
                    expected.push(format!("track:p{page_index}-i{item_index}"));
                }
                if page_index > 0 {
                    items.push(track("p0-i0"));
                }
                let next = if page_index + 1 < page_count {
                    Some(Cursor::new(format!("c{}", page_index + 1)))
                } else {
                    None
                };
                state.apply_page(Page::new(items, next)).unwrap();
                if page_index + 1 < page_count {
                    prop_assert_eq!(state.status(), SearchStatus::Loading);
                } else {
                    prop_assert_eq!(state.status(), SearchStatus::Complete);
                }
            }
            prop_assert!(state.status() == SearchStatus::Complete);
            expected.sort();
            let mut actual = keys(&state);
            actual.sort();
            prop_assert_eq!(actual, expected);
        }

        #[test]
        fn cyclic_walk_always_terminates_with_cursor_loop(
            page_count in 2_usize..=8,
            loop_target in any::<prop::sample::Index>(),
        ) {
            let mut state = SearchState::with_max_pages(100);
            state.begin("q").unwrap();
            let target = loop_target.index(page_count - 1);
            for page_index in 0..page_count {
                let next = if page_index + 1 < page_count {
                    Cursor::new(format!("c{page_index}"))
                } else {
                    Cursor::new(format!("c{target}"))
                };
                let result = state.apply_page(Page::new(
                    vec![track(&format!("item-{page_index}"))],
                    Some(next),
                ));
                if page_index + 1 == page_count {
                    prop_assert_eq!(result, Err(SearchError::CursorLoop));
                } else {
                    prop_assert!(result.is_ok());
                }
            }
            prop_assert_eq!(state.status(), SearchStatus::Complete);
            let mut actual = keys(&state);
            actual.sort();
            let mut expected: Vec<String> = (0..page_count)
                .map(|index| format!("track:item-{index}"))
                .collect();
            expected.sort();
            prop_assert_eq!(actual, expected);
        }
    }
}
