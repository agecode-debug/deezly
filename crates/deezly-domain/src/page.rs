//! Cursor pagination values (ADR 0006).

use serde::{Deserialize, Serialize};

/// Opaque, provider-scoped, serialisable pagination cursor.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cursor(String);

impl Cursor {
    /// Creates a cursor from its opaque representation.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the opaque cursor text.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// One page of items with an optional cursor to the next page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    /// Items on this page.
    pub items: Vec<T>,
    /// Cursor for the next page; `None` when this is the last page.
    pub next: Option<Cursor>,
}

impl<T> Page<T> {
    /// Creates a page.
    #[must_use]
    pub const fn new(items: Vec<T>, next: Option<Cursor>) -> Self {
        Self { items, next }
    }

    /// Creates a last page with no items.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            items: Vec::new(),
            next: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TrackId;

    #[test]
    fn cursor_and_page_round_trip_through_json() {
        let page = Page::new(vec![1_u8, 2, 3], Some(Cursor::new("offset:3")));
        let json = serde_json::to_string(&page).unwrap();
        let back: Page<u8> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, page);
    }

    #[test]
    fn empty_page_has_no_items_and_no_next_cursor() {
        let page: Page<TrackId> = Page::empty();
        assert_eq!(page.items.len(), 0);
        assert!(page.next.is_none());
    }
}
