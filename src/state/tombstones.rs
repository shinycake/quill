//! Bounded set of deleted message ids (tombstones) with O(1) FIFO eviction.
#![deny(clippy::indexing_slicing)]

use std::collections::{HashSet, VecDeque};

/// Maximum deleted message ids remembered per open chat or forum topic.
pub const TOMBSTONES_MAX: usize = 2048;

/// Bounded set of deleted message ids with FIFO eviction once full.
///
/// Re-inserting an id that is already present is a no-op (it neither
/// duplicates the queue entry nor evicts an older id). Inserting a new id
/// past the capacity evicts the oldest id in O(1).
#[derive(Debug, Clone)]
pub struct TombstoneSet {
    set: HashSet<i64>,
    order: VecDeque<i64>,
    cap: usize,
}

impl Default for TombstoneSet {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for TombstoneSet {
    fn eq(&self, other: &Self) -> bool {
        self.set == other.set
    }
}

impl Eq for TombstoneSet {}

impl TombstoneSet {
    /// Empty tombstone set capped at [`TOMBSTONES_MAX`].
    pub fn new() -> Self {
        Self::with_cap(TOMBSTONES_MAX)
    }

    /// Empty tombstone set capped at `cap` entries.
    pub fn with_cap(cap: usize) -> Self {
        Self {
            set: HashSet::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    /// Maximum number of ids this set will retain.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Remember `id` as deleted. Returns `true` if `id` was newly added,
    /// `false` if it was already present or the capacity is zero.
    pub fn insert(&mut self, id: i64) -> bool {
        if self.cap == 0 || !self.set.insert(id) {
            return false;
        }
        self.order.push_back(id);
        while self.order.len() > self.cap {
            if let Some(evicted) = self.order.pop_front() {
                self.set.remove(&evicted);
            }
        }
        true
    }

    pub fn contains(&self, id: &i64) -> bool {
        self.set.contains(id)
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    /// Stored ids in FIFO insertion order (oldest first).
    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, i64> {
        self.order.iter()
    }

    pub fn clear(&mut self) {
        self.set.clear();
        self.order.clear();
    }
}

impl Extend<i64> for TombstoneSet {
    fn extend<T: IntoIterator<Item = i64>>(&mut self, iter: T) {
        for id in iter {
            self.insert(id);
        }
    }
}

impl FromIterator<i64> for TombstoneSet {
    fn from_iter<T: IntoIterator<Item = i64>>(iter: T) -> Self {
        let mut set = Self::new();
        set.extend(iter);
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_eviction_keeps_the_newest_ids_up_to_cap() {
        let mut set = TombstoneSet::with_cap(4);
        for id in 1..=6 {
            assert!(set.insert(id));
        }
        assert_eq!(set.len(), 4);
        assert!(!set.contains(&1));
        assert!(!set.contains(&2));
        for id in 3..=6 {
            assert!(set.contains(&id));
        }
        let ordered: Vec<i64> = set.iter().copied().collect();
        assert_eq!(ordered, vec![3, 4, 5, 6]);
    }

    #[test]
    fn duplicate_insert_is_a_noop_and_evicts_nothing() {
        let mut set = TombstoneSet::with_cap(3);
        assert!(set.insert(10));
        assert!(set.insert(20));
        assert!(set.insert(30));
        assert!(!set.insert(10));
        assert_eq!(set.len(), 3);
        assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![10, 20, 30]);
        assert!(set.insert(40));
        assert!(!set.contains(&10));
        assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![20, 30, 40]);
    }

    #[test]
    fn default_cap_bounds_large_deletion_streams() {
        let mut set = TombstoneSet::default();
        assert_eq!(set.cap(), TOMBSTONES_MAX);
        let total = (TOMBSTONES_MAX as i64) * 2 + 100;
        for id in 1..=total {
            set.insert(id);
        }
        assert_eq!(set.len(), TOMBSTONES_MAX);
        let oldest_kept = total - TOMBSTONES_MAX as i64 + 1;
        assert!(!set.contains(&(oldest_kept - 1)));
        assert!(set.contains(&oldest_kept));
        assert!(set.contains(&total));
        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
    }

    #[test]
    fn zero_cap_stores_nothing_and_extend_respects_cap() {
        let mut zero = TombstoneSet::with_cap(0);
        assert!(!zero.insert(1));
        assert!(zero.is_empty());

        let mut set = TombstoneSet::with_cap(3);
        set.extend([1, 2, 3, 4, 5]);
        assert_eq!(set.iter().copied().collect::<Vec<_>>(), vec![3, 4, 5]);
    }
}
