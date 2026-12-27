//! Playback queue rules: ordering, shuffle, repeat, and snapshot round-trip.

use crate::model::RepeatMode;
use crate::snapshot::{QUEUE_SNAPSHOT_VERSION, QueueItem, QueueSnapshot, SnapshotError};

/// Errors returned by queue operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueueError {
    /// An index is out of range for the current queue length.
    #[error("queue index {index} is out of range for {len} items")]
    IndexOutOfRange {
        /// Index that was requested.
        index: usize,
        /// Number of items in the queue.
        len: usize,
    },
    /// A queue snapshot cannot be restored.
    #[error("invalid queue snapshot: {0}")]
    InvalidSnapshot(#[from] SnapshotError),
}

/// Audible playback queue with a deterministic order, shuffle, and repeat mode.
///
/// Invariants: a non-empty queue always has a current index in bounds; an empty
/// queue has no current index; no item is lost or duplicated by queue
/// operations unless the caller adds the same item twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queue {
    items: Vec<QueueItem>,
    current: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
}

impl Queue {
    /// Creates an empty queue with shuffle off and repeat off.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            current: None,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    /// Returns the queue items in play order.
    #[must_use]
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    /// Returns the number of queued items.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns true when the queue has no items.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns the index of the current item, if any.
    #[must_use]
    pub const fn current_index(&self) -> Option<usize> {
        self.current
    }

    /// Returns the current item, if any.
    #[must_use]
    pub fn current(&self) -> Option<&QueueItem> {
        self.current.and_then(|index| self.items.get(index))
    }

    /// Returns true when shuffle is enabled.
    #[must_use]
    pub const fn shuffle_enabled(&self) -> bool {
        self.shuffle
    }

    /// Returns the repeat mode.
    #[must_use]
    pub const fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    /// Appends an item at the end of the queue.
    ///
    /// The first inserted item becomes current.
    pub fn add(&mut self, item: QueueItem) {
        self.items.push(item);
        if self.current.is_none() {
            self.current = Some(0);
        }
    }

    /// Selects an item as current.
    pub fn select(&mut self, index: usize) -> Result<(), QueueError> {
        self.check_index(index)?;
        self.current = Some(index);
        Ok(())
    }

    /// Removes the item at `index` and returns it.
    ///
    /// The current index follows the previously current item. Removing the
    /// current item selects the next item, or the new last item at the end,
    /// or no item when the queue becomes empty.
    pub fn remove(&mut self, index: usize) -> Result<QueueItem, QueueError> {
        self.check_index(index)?;
        let removed = self.items.remove(index);
        self.current = match self.current {
            None => None,
            Some(_) if self.items.is_empty() => None,
            Some(current) if index < current => Some(current - 1),
            Some(current) if index == current => Some(current.min(self.items.len() - 1)),
            Some(current) => Some(current),
        };
        Ok(removed)
    }

    /// Moves the item at `from` to position `to`.
    ///
    /// The current index continues to point at the same item.
    pub fn reorder(&mut self, from: usize, to: usize) -> Result<(), QueueError> {
        self.check_index(from)?;
        self.check_index(to)?;
        if from != to {
            let item = self.items.remove(from);
            self.items.insert(to, item);
            self.current = self.current.map(|current| moved_index(current, from, to));
        }
        Ok(())
    }

    /// Removes every item and clears the current index.
    ///
    /// Shuffle and repeat settings are kept.
    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    /// Sets the repeat mode.
    pub const fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    /// Enables or disables shuffle.
    ///
    /// Enabling shuffle reorders the queue with a Fisher-Yates shuffle driven
    /// by a `SplitMix64` generator seeded with `seed`; the current item stays
    /// current. Calling it while shuffle is already enabled is a no-op. When
    /// shuffle is disabled, `seed` is ignored.
    pub fn set_shuffle(&mut self, enabled: bool, seed: u64) {
        if enabled && !self.shuffle {
            let old_current = self.current;
            let order = shuffled_order(self.items.len(), seed);
            let new_current = old_current
                .and_then(|current| order.iter().position(|old_index| *old_index == current));
            let old_items = std::mem::take(&mut self.items);
            let mut slots: Vec<Option<QueueItem>> = old_items.into_iter().map(Some).collect();
            self.items = order
                .into_iter()
                .filter_map(|old_index| slots.get_mut(old_index).and_then(Option::take))
                .collect();
            self.current = new_current;
            if self.current.is_none() && !self.items.is_empty() {
                self.current = Some(0);
            }
        }
        self.shuffle = enabled;
    }

    /// Returns the index reached by an explicit "next track" action.
    ///
    /// At the end of the queue only repeat-all wraps to the first item.
    #[must_use]
    pub fn next_index(&self) -> Option<usize> {
        let current = self.current?;
        if current + 1 < self.items.len() {
            Some(current + 1)
        } else if self.repeat == RepeatMode::All && !self.items.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// Returns the index reached by an explicit "previous track" action.
    ///
    /// Going before the first item returns `None`.
    #[must_use]
    pub fn previous_index(&self) -> Option<usize> {
        self.current?.checked_sub(1)
    }

    /// Returns the index that should play when the current track ends.
    ///
    /// Repeat-one keeps the current index; repeat-all wraps at the end; repeat
    /// off stops at the end of the queue.
    #[must_use]
    pub fn advance_after_track_end(&self) -> Option<usize> {
        let current = self.current?;
        match self.repeat {
            RepeatMode::One => Some(current),
            RepeatMode::All => {
                if current + 1 < self.items.len() {
                    Some(current + 1)
                } else {
                    Some(0)
                }
            }
            RepeatMode::Off => {
                if current + 1 < self.items.len() {
                    Some(current + 1)
                } else {
                    None
                }
            }
        }
    }

    /// Advances to the next item for an explicit skip and updates current.
    pub fn skip_next(&mut self) -> Option<usize> {
        let next = self.next_index()?;
        self.current = Some(next);
        Some(next)
    }

    /// Moves to the previous item for an explicit skip and updates current.
    pub fn skip_previous(&mut self) -> Option<usize> {
        let previous = self.previous_index()?;
        self.current = Some(previous);
        Some(previous)
    }

    /// Advances when the current track ends and updates current.
    ///
    /// Returns `None` when playback stops at the end of the queue; the current
    /// item remains the last one.
    pub fn finish_current(&mut self) -> Option<usize> {
        let next = self.advance_after_track_end()?;
        self.current = Some(next);
        Some(next)
    }

    /// Captures the queue and playback position in a versioned snapshot.
    #[must_use]
    pub fn snapshot(&self, position_ms: u64) -> QueueSnapshot {
        QueueSnapshot {
            version: QUEUE_SNAPSHOT_VERSION,
            items: self.items.clone(),
            current_index: self.current,
            position_ms,
            shuffle: self.shuffle,
            repeat: self.repeat,
        }
    }

    /// Restores a queue from a snapshot, validating the document first.
    ///
    /// A non-empty snapshot without a current index gets index 0.
    pub fn from_snapshot(snapshot: QueueSnapshot) -> Result<Self, QueueError> {
        snapshot.validate()?;
        let current = if snapshot.items.is_empty() {
            None
        } else {
            Some(snapshot.current_index.unwrap_or(0))
        };
        Ok(Self {
            items: snapshot.items,
            current,
            shuffle: snapshot.shuffle,
            repeat: snapshot.repeat,
        })
    }

    const fn check_index(&self, index: usize) -> Result<(), QueueError> {
        if index < self.items.len() {
            Ok(())
        } else {
            Err(QueueError::IndexOutOfRange {
                index,
                len: self.items.len(),
            })
        }
    }
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

const fn moved_index(current: usize, from: usize, to: usize) -> usize {
    if current == from {
        to
    } else if from < current && current <= to {
        current - 1
    } else if to <= current && current < from {
        current + 1
    } else {
        current
    }
}

fn shuffled_order(len: usize, seed: u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    if len < 2 {
        return order;
    }
    let mut generator = SplitMix64::new(seed);
    for upper in (1..len).rev() {
        let bound = u64::try_from(upper + 1).unwrap_or(u64::MAX);
        let offset = usize::try_from(generator.next_u64() % bound).unwrap_or(0);
        order.swap(upper, offset);
    }
    order
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    const fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::TrackId;

    fn item(id: &str) -> QueueItem {
        QueueItem {
            provider_id: "fake".to_owned(),
            track_id: TrackId::new(id),
            title: format!("Title {id}"),
            artist: "Artist".to_owned(),
        }
    }

    fn queue_with(ids: &[&str]) -> Queue {
        let mut queue = Queue::new();
        for id in ids {
            queue.add(item(id));
        }
        queue
    }

    fn ids(queue: &Queue) -> Vec<String> {
        queue
            .items()
            .iter()
            .map(|entry| entry.track_id.as_str().to_owned())
            .collect()
    }

    #[test]
    fn add_sets_first_item_current_and_select_checks_bounds() {
        let mut queue = queue_with(&["a", "b"]);
        assert_eq!(queue.current_index(), Some(0));
        assert_eq!(
            queue.current().map(|entry| entry.track_id.as_str()),
            Some("a")
        );
        queue.select(1).unwrap();
        assert_eq!(queue.current_index(), Some(1));
        assert_eq!(
            queue.select(2),
            Err(QueueError::IndexOutOfRange { index: 2, len: 2 })
        );
    }

    #[test]
    fn remove_keeps_current_consistent() {
        let mut queue = queue_with(&["a", "b", "c"]);
        queue.select(1).unwrap();
        queue.remove(0).unwrap();
        assert_eq!(ids(&queue), ["b", "c"]);
        assert_eq!(queue.current_index(), Some(0));
        queue.select(1).unwrap();
        queue.remove(1).unwrap();
        assert_eq!(ids(&queue), ["b"]);
        assert_eq!(queue.current_index(), Some(0));
        queue.remove(0).unwrap();
        assert_eq!(queue.current_index(), None);
        assert_eq!(
            queue.remove(0),
            Err(QueueError::IndexOutOfRange { index: 0, len: 0 })
        );
    }

    #[test]
    fn reorder_keeps_current_on_the_same_item() {
        let mut queue = queue_with(&["a", "b", "c", "d"]);
        queue.select(1).unwrap();
        queue.reorder(1, 3).unwrap();
        assert_eq!(ids(&queue), ["a", "c", "d", "b"]);
        assert_eq!(queue.current_index(), Some(3));
        queue.reorder(0, 2).unwrap();
        assert_eq!(ids(&queue), ["c", "d", "a", "b"]);
        assert_eq!(queue.current_index(), Some(3));
        assert_eq!(
            queue.current().map(|entry| entry.track_id.as_str()),
            Some("b")
        );
        queue.reorder(1, 3).unwrap();
        assert_eq!(ids(&queue), ["c", "a", "b", "d"]);
        assert_eq!(queue.current_index(), Some(2));
        assert_eq!(
            queue.current().map(|entry| entry.track_id.as_str()),
            Some("b")
        );
    }

    #[test]
    fn clear_empties_items_and_keeps_modes() {
        let mut queue = queue_with(&["a", "b"]);
        queue.set_repeat(RepeatMode::All);
        queue.set_shuffle(true, 7);
        queue.clear();
        assert!(queue.is_empty());
        assert_eq!(queue.current_index(), None);
        assert_eq!(queue.repeat(), RepeatMode::All);
        assert!(queue.shuffle_enabled());
    }

    #[test]
    fn shuffle_is_deterministic_and_keeps_current_item() {
        let mut first = queue_with(&["a", "b", "c", "d", "e", "f"]);
        first.select(2).unwrap();
        let mut second = first.clone();
        first.set_shuffle(true, 42);
        second.set_shuffle(true, 42);
        assert_eq!(ids(&first), ids(&second));
        assert!(first.shuffle_enabled());
        assert_ne!(ids(&first), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(
            first.current().map(|entry| entry.track_id.as_str()),
            Some("c")
        );
        let before = ids(&first);
        first.set_shuffle(true, 99);
        assert_eq!(ids(&first), before);
        first.set_shuffle(false, 0);
        assert!(!first.shuffle_enabled());
        assert_eq!(ids(&first), before);
    }

    #[test]
    fn shuffle_handles_empty_and_single_item_queues() {
        let mut empty = Queue::new();
        empty.set_shuffle(true, 1);
        assert_eq!(empty.current_index(), None);
        let mut single = queue_with(&["a"]);
        single.set_shuffle(true, 1);
        assert_eq!(ids(&single), ["a"]);
        assert_eq!(single.current_index(), Some(0));
    }

    #[test]
    fn repeat_modes_drive_next_and_track_end() {
        let mut queue = queue_with(&["a", "b"]);
        queue.select(1).unwrap();
        assert_eq!(queue.next_index(), None);
        assert_eq!(queue.advance_after_track_end(), None);
        assert_eq!(queue.finish_current(), None);
        assert_eq!(queue.current_index(), Some(1));

        queue.set_repeat(RepeatMode::All);
        assert_eq!(queue.next_index(), Some(0));
        assert_eq!(queue.finish_current(), Some(0));
        assert_eq!(queue.current_index(), Some(0));

        queue.set_repeat(RepeatMode::One);
        assert_eq!(queue.next_index(), Some(1));
        assert_eq!(queue.advance_after_track_end(), Some(0));
        assert_eq!(queue.finish_current(), Some(0));
    }

    #[test]
    fn previous_does_not_wrap() {
        let mut queue = queue_with(&["a", "b"]);
        assert_eq!(queue.previous_index(), None);
        assert_eq!(queue.skip_previous(), None);
        queue.skip_next().unwrap();
        assert_eq!(queue.previous_index(), Some(0));
        assert_eq!(queue.skip_previous(), Some(0));
    }

    #[test]
    fn snapshot_round_trip_keeps_every_field() {
        let mut queue = queue_with(&["a", "b", "c"]);
        queue.select(2).unwrap();
        queue.set_repeat(RepeatMode::One);
        queue.set_shuffle(true, 5);
        let snapshot = queue.snapshot(1234);
        assert_eq!(snapshot.version, QUEUE_SNAPSHOT_VERSION);
        assert_eq!(snapshot.position_ms, 1234);
        let restored = Queue::from_snapshot(snapshot.clone()).unwrap();
        assert_eq!(restored, queue);
        assert_eq!(restored.snapshot(1234), snapshot);
    }

    #[test]
    fn snapshot_rejects_bad_version_and_index() {
        let queue = queue_with(&["a"]);
        let mut snapshot = queue.snapshot(0);
        snapshot.version = 99;
        assert!(matches!(
            Queue::from_snapshot(snapshot),
            Err(QueueError::InvalidSnapshot(
                SnapshotError::UnsupportedVersion { .. }
            ))
        ));
        snapshot = queue.snapshot(0);
        snapshot.current_index = Some(4);
        assert!(matches!(
            Queue::from_snapshot(snapshot),
            Err(QueueError::InvalidSnapshot(
                SnapshotError::CurrentIndexOutOfRange { .. }
            ))
        ));
        snapshot = queue.snapshot(0);
        snapshot.current_index = None;
        let restored = Queue::from_snapshot(snapshot).unwrap();
        assert_eq!(restored.current_index(), Some(0));
    }

    fn repeat_strategy() -> impl proptest::strategy::Strategy<Value = RepeatMode> {
        use proptest::prelude::*;
        prop_oneof![
            Just(RepeatMode::Off),
            Just(RepeatMode::All),
            Just(RepeatMode::One),
        ]
    }

    proptest::proptest! {
        #[test]
        fn operations_never_lose_or_duplicate_items(
            ops in proptest::collection::vec((0_u8..6, 0_u8..8, 0_u8..8, proptest::prelude::any::<u64>()), 0..40)
        ) {
            use proptest::prelude::*;
            let mut queue = Queue::new();
            let mut expected: Vec<String> = Vec::new();
            for (op, a, b, seed) in ops {
                let index_a = usize::from(a);
                let index_b = usize::from(b);
                match op {
                    0 => {
                        let track = format!("t{}", a % 6);
                        if !expected.contains(&track) {
                            queue.add(item(&track));
                            expected.push(track);
                        }
                    }
                    1 => {
                        if queue.remove(index_a).is_ok() {
                            expected.remove(index_a);
                        }
                    }
                    2 => {
                        if queue.reorder(index_a, index_b).is_ok() {
                            let moved = expected.remove(index_a);
                            expected.insert(index_b, moved);
                        }
                    }
                    3 => {
                        let was_shuffle = queue.shuffle_enabled();
                        let old_current = queue.current_index();
                        queue.set_shuffle(true, seed);
                        if !was_shuffle {
                            let order = shuffled_order(expected.len(), seed);
                            let old_expected = expected.clone();
                            expected = order
                                .iter()
                                .map(|old_index| old_expected[*old_index].clone())
                                .collect();
                            prop_assert_eq!(
                                queue.current_index(),
                                old_current.and_then(|current| {
                                    order.iter().position(|old_index| *old_index == current)
                                })
                            );
                        }
                    }
                    4 => queue.set_shuffle(false, 0),
                    _ => {
                        let _ = queue.select(index_a);
                    }
                }
                let mut actual = ids(&queue);
                actual.sort();
                let mut sorted_expected = expected.clone();
                sorted_expected.sort();
                prop_assert_eq!(actual, sorted_expected);
                if queue.is_empty() {
                    prop_assert_eq!(queue.current_index(), None);
                } else {
                    let current = queue.current_index().unwrap();
                    prop_assert!(current < queue.len());
                    prop_assert_eq!(
                        queue.current().map(|entry| entry.track_id.as_str().to_owned()),
                        expected.get(current).cloned()
                    );
                }
            }
        }

        #[test]
        fn shuffle_is_a_permutation_and_keeps_current(
            len in 1_usize..=20,
            current in proptest::prelude::any::<proptest::sample::Index>(),
            seed in proptest::prelude::any::<u64>(),
        ) {
            use proptest::prelude::*;
            let mut queue = Queue::new();
            let mut expected: Vec<String> = Vec::new();
            for index in 0..len {
                let track = format!("t{index}");
                queue.add(item(&track));
                expected.push(track);
            }
            queue.select(current.index(len)).unwrap();
            let playing = queue.current().unwrap().clone();
            queue.set_shuffle(true, seed);
            let mut actual = ids(&queue);
            actual.sort();
            expected.sort();
            prop_assert_eq!(actual, expected);
            prop_assert_eq!(queue.current().unwrap(), &playing);
            prop_assert!(queue.shuffle_enabled());
        }

        #[test]
        fn reorder_preserves_items_and_moves_one(
            len in 1_usize..=12,
            from in proptest::prelude::any::<proptest::sample::Index>(),
            to in proptest::prelude::any::<proptest::sample::Index>(),
        ) {
            use proptest::prelude::*;
            let mut queue = Queue::new();
            for index in 0..len {
                queue.add(item(&format!("t{index}")));
            }
            let from = from.index(len);
            let to = to.index(len);
            let mut expected = ids(&queue);
            let moved = expected.remove(from);
            expected.insert(to, moved);
            queue.reorder(from, to).unwrap();
            prop_assert_eq!(ids(&queue), expected.clone());
            let current = queue.current_index().unwrap();
            prop_assert_eq!(
                queue.current().map(|entry| entry.track_id.as_str().to_owned()),
                expected.get(current).cloned()
            );
        }

        #[test]
        fn snapshot_round_trip_keeps_queue(
            len in 0_usize..=10,
            current in proptest::prelude::any::<proptest::sample::Index>(),
            seed in proptest::prelude::any::<u64>(),
            shuffle in proptest::prelude::any::<bool>(),
            repeat in repeat_strategy(),
            position in proptest::prelude::any::<u64>(),
        ) {
            use proptest::prelude::*;
            let mut queue = Queue::new();
            for index in 0..len {
                queue.add(item(&format!("t{index}")));
            }
            if len > 0 {
                queue.select(current.index(len)).unwrap();
            }
            queue.set_repeat(repeat);
            if shuffle {
                queue.set_shuffle(true, seed);
            }
            let snapshot = queue.snapshot(position);
            let json = serde_json::to_string(&snapshot).unwrap();
            let decoded: QueueSnapshot = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, &snapshot);
            let restored = Queue::from_snapshot(decoded).unwrap();
            prop_assert_eq!(&restored, &queue);
            prop_assert_eq!(restored.snapshot(position), snapshot);
        }
    }
}
