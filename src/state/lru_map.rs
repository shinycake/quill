//! Bounded map with O(1) amortized least-recently-used eviction.
#![deny(clippy::indexing_slicing)]

use std::borrow::Borrow;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Bounded key-value cache that evicts the least recently used entries once
/// `len > cap`.
///
/// Each entry carries a monotonic access stamp alongside a lazy `(stamp, K)`
/// queue (`VecDeque`): evicting the oldest entry is O(1) amortized, stale
/// queue entries left by touches or removals are skipped on pop, and the
/// queue compacts in place once stale entries outnumber live entries.
/// No `unsafe`, no `RefCell`, and `Send + Sync` whenever `K` and `V` are.
#[derive(Debug, Clone)]
pub struct LruMap<K, V> {
    entries: HashMap<K, (u64, V)>,
    queue: VecDeque<(u64, K)>,
    clock: u64,
    cap: usize,
}

impl<K, V> LruMap<K, V> {
    /// Empty map capped at `cap` entries.
    pub fn new(cap: usize) -> Self {
        Self {
            entries: HashMap::new(),
            queue: VecDeque::new(),
            clock: 0,
            cap,
        }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.queue.clear();
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.entries.keys()
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.values().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.entries.values_mut().map(|(_, v)| v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, (_, v))| (k, v))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.entries.iter_mut().map(|(k, (_, v))| (k, v))
    }
}

impl<K: Eq + Hash, V> LruMap<K, V> {
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.contains_key(key)
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.get(key).map(|(_, v)| v)
    }

    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.get_mut(key).map(|(_, v)| v)
    }

    /// Last-use stamp of `key`, when present (larger = more recent).
    pub fn stamp_of<Q>(&self, key: &Q) -> Option<u64>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.entries.get(key).map(|(stamp, _)| *stamp)
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let removed = self.entries.remove(key).map(|(_, v)| v);
        if removed.is_some() {
            self.maybe_compact_queue();
        }
        removed
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        self.entries.retain(|k, (_, v)| keep(k, v));
        self.maybe_compact_queue();
    }

    /// Drop the least recently used entries for which `can_evict` returns
    /// `true` until `len <= cap` (or no evictable entry remains). Protected
    /// entries stay in their relative queue order.
    pub fn evict_excess(&mut self, can_evict: impl FnMut(&K, &V) -> bool) -> usize {
        self.evict_excess_except(None, can_evict)
    }

    fn evict_excess_except(
        &mut self,
        keep_stamp: Option<u64>,
        mut can_evict: impl FnMut(&K, &V) -> bool,
    ) -> usize {
        if self.entries.len() <= self.cap {
            self.maybe_compact_queue();
            return 0;
        }
        let mut evicted = 0;
        let mut skipped: Vec<(u64, K)> = Vec::new();
        while self.entries.len() > self.cap {
            let Some((stamp, key)) = self.queue.pop_front() else {
                break;
            };
            let matches_current = self
                .entries
                .get(&key)
                .is_some_and(|(cur_stamp, _)| *cur_stamp == stamp);
            if !matches_current {
                continue;
            }
            let protected = keep_stamp == Some(stamp)
                || self
                    .entries
                    .get(&key)
                    .is_some_and(|(_, value)| !can_evict(&key, value));
            if protected {
                skipped.push((stamp, key));
            } else {
                self.entries.remove(&key);
                evicted += 1;
            }
        }
        for item in skipped.into_iter().rev() {
            self.queue.push_front(item);
        }
        self.maybe_compact_queue();
        evicted
    }

    fn maybe_compact_queue(&mut self) {
        let limit = self.entries.len().max(self.cap).saturating_mul(2).max(32);
        if self.queue.len() <= limit {
            return;
        }
        self.queue.retain(|(stamp, key)| {
            self.entries
                .get(key)
                .is_some_and(|(cur_stamp, _)| *cur_stamp == *stamp)
        });
    }
}

impl<K: Eq + Hash + Clone, V> LruMap<K, V> {
    fn next_stamp(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    /// Mark `key` as most recently used if present.
    pub fn touch(&mut self, key: &K) -> bool {
        if !self.entries.contains_key(key) {
            return false;
        }
        let stamp = self.next_stamp();
        if let Some((cur_stamp, _)) = self.entries.get_mut(key) {
            *cur_stamp = stamp;
        }
        self.queue.push_back((stamp, key.clone()));
        self.maybe_compact_queue();
        true
    }

    /// Insert `key -> value`, marking it most recently used and evicting the
    /// oldest entry if the map exceeds `cap`.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.insert_keeping(key, value, |_, _| true)
    }

    /// Insert `key -> value` and evict the oldest entries where `can_evict`
    /// returns `true` until `len <= cap`. The entry just inserted is never
    /// immediately evicted by this call.
    pub fn insert_keeping(
        &mut self,
        key: K,
        value: V,
        can_evict: impl FnMut(&K, &V) -> bool,
    ) -> Option<V> {
        if self.cap == 0 {
            return None;
        }
        let stamp = self.next_stamp();
        let prev = self
            .entries
            .insert(key.clone(), (stamp, value))
            .map(|(_, v)| v);
        self.queue.push_back((stamp, key));
        self.evict_excess_except(Some(stamp), can_evict);
        prev
    }

    /// Record `key -> value` as most recently used without running eviction.
    /// Used by order trackers whose companion `HashMap` enforces the cap.
    pub(crate) fn record_unbounded(&mut self, key: K, value: V) {
        let stamp = self.next_stamp();
        self.entries.insert(key.clone(), (stamp, value));
        self.queue.push_back((stamp, key));
        self.maybe_compact_queue();
    }
}

/// Trim `map` down to at most `cap` entries, evicting the least recently
/// tracked entries in `order` first and breaking ties deterministically by
/// ascending key.
///
/// Keys written directly into `map` without touching `order` are treated as
/// newer than previously tracked keys during the pass, and surviving untracked
/// keys are recorded in `order` so subsequent prunes rank them in LRU order.
pub fn prune_hash_map_lru<K, V>(
    map: &mut HashMap<K, V>,
    order: &mut LruMap<K, ()>,
    cap: usize,
    mut can_evict: impl FnMut(&K, &V) -> bool,
) -> usize
where
    K: Eq + Hash + Ord + Copy,
{
    if map.len() <= cap {
        if order.len() != map.len() {
            order.retain(|key, _| map.contains_key(key));
            let mut untracked: Vec<K> = map
                .keys()
                .filter(|key| !order.contains_key(*key))
                .copied()
                .collect();
            untracked.sort_unstable();
            for key in untracked {
                order.record_unbounded(key, ());
            }
        }
        return 0;
    }
    let excess = map.len().saturating_sub(cap);
    let mut candidates: Vec<(u64, K)> = map
        .iter()
        .filter(|(key, value)| can_evict(key, value))
        .map(|(key, _)| (order.stamp_of(key).unwrap_or(u64::MAX), *key))
        .collect();
    candidates.sort_unstable();
    let mut removed = 0;
    for (_, key) in candidates.into_iter().take(excess) {
        if map.remove(&key).is_some() {
            order.remove(&key);
            removed += 1;
        }
    }
    order.retain(|key, _| map.contains_key(key));
    let mut untracked: Vec<K> = map
        .keys()
        .filter(|key| !order.contains_key(*key))
        .copied()
        .collect();
    untracked.sort_unstable();
    for key in untracked {
        order.record_unbounded(key, ());
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used_and_respects_touch() {
        let mut map = LruMap::new(3);
        map.insert(1, "a");
        map.insert(2, "b");
        map.insert(3, "c");
        assert!(map.touch(&1));
        map.insert(4, "d");
        assert_eq!(map.len(), 3);
        assert!(map.contains_key(&1), "touched entry survives");
        assert!(!map.contains_key(&2), "oldest untouched entry evicted");
        assert!(map.contains_key(&3));
        assert!(map.contains_key(&4));
    }

    #[test]
    fn insert_keeping_skips_protected_entries_without_looping() {
        let mut map = LruMap::new(2);
        map.insert_keeping(1, true, |_, pinned| !*pinned);
        map.insert_keeping(2, false, |_, pinned| !*pinned);
        map.insert_keeping(3, false, |_, pinned| !*pinned);
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&1), "pinned entry survives");
        assert!(!map.contains_key(&2), "oldest unpinned entry evicted");
        assert!(map.contains_key(&3));

        // When every entry is protected, eviction stops cleanly without looping.
        map.insert_keeping(4, true, |_, pinned| !*pinned);
        map.insert_keeping(5, true, |_, pinned| !*pinned);
        assert!(map.contains_key(&1));
        assert!(map.contains_key(&4));
        assert!(map.contains_key(&5));
        assert!(!map.contains_key(&3));
    }

    #[test]
    fn queue_compacts_under_heavy_churn() {
        let mut map = LruMap::new(8);
        for k in 0..8 {
            map.insert(k, k);
        }
        for _ in 0..500 {
            map.touch(&0);
            map.insert(1, 99);
        }
        assert_eq!(map.len(), 8);
        assert!(map.queue.len() <= 32, "queue stayed compacted");
    }

    #[test]
    fn zero_cap_and_remove_retain_work_cleanly() {
        let mut zero: LruMap<i32, i32> = LruMap::new(0);
        assert_eq!(zero.insert(1, 10), None);
        assert!(zero.is_empty());

        let mut map = LruMap::new(4);
        for k in 1..=4 {
            map.insert(k, k * 10);
        }
        assert_eq!(map.remove(&2), Some(20));
        map.retain(|k, _| *k % 2 == 1);
        assert_eq!(map.len(), 2);
        assert_eq!(map.get(&1), Some(&10));
        assert_eq!(map.get(&3), Some(&30));
    }

    #[test]
    fn prune_hash_map_lru_respects_order_and_protection() {
        let mut map: HashMap<i64, bool> = HashMap::new();
        let mut order: LruMap<i64, ()> = LruMap::new(4);
        for id in 1..=6 {
            map.insert(id, id == 1);
            order.record_unbounded(id, ());
        }
        // Touch 2 so 3 becomes the oldest evictable entry.
        assert!(order.touch(&2));
        let removed = prune_hash_map_lru(&mut map, &mut order, 4, |_, pinned| !*pinned);
        assert_eq!(removed, 2);
        assert_eq!(map.len(), 4);
        assert!(map.contains_key(&1), "protected key survives");
        assert!(map.contains_key(&2), "touched key survives");
        assert!(!map.contains_key(&3), "oldest unpinned key evicted");
        assert!(!map.contains_key(&4), "second oldest unpinned key evicted");
        assert!(map.contains_key(&5));
        assert!(map.contains_key(&6));
        assert_eq!(order.len(), 4);
    }
}
