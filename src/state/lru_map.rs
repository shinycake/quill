//! Bounded map with O(1) amortized least-recently-used eviction.
#![deny(clippy::indexing_slicing)]

use std::borrow::Borrow;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

fn always_evict<V>(_value: &V) -> bool {
    true
}

/// Bounded key-value cache that evicts the least recently used entries once
/// `len > cap`.
///
/// Each entry carries a monotonic access stamp alongside a lazy `(stamp, K)`
/// queue (`VecDeque`): evicting the oldest entry is O(1) amortized, stale
/// queue entries left by touches or removals are skipped on pop, and the
/// queue compacts in place once stale entries outnumber live entries.
/// An optional value predicate (`with_evict_guard`) protects in-flight entries
/// (such as `Loading`/`Asking`) from eviction across every `.insert()` and
/// `.entry()` path. No `unsafe`, no `RefCell`, and `Send + Sync` whenever `K`
/// and `V` are.
#[derive(Debug, Clone)]
pub struct LruMap<K, V> {
    entries: HashMap<K, (u64, V)>,
    queue: VecDeque<(u64, K)>,
    clock: u64,
    cap: usize,
    can_evict_value: fn(&V) -> bool,
}

impl<K, V> LruMap<K, V> {
    /// Empty map capped at `cap` entries.
    pub fn new(cap: usize) -> Self {
        Self::with_evict_guard(cap, always_evict)
    }

    /// Empty map capped at `cap` entries whose eviction never drops values for
    /// which `can_evict_value` returns `false` (for example in-flight fetches).
    pub fn with_evict_guard(cap: usize, can_evict_value: fn(&V) -> bool) -> Self {
        Self {
            entries: HashMap::new(),
            queue: VecDeque::new(),
            clock: 0,
            cap,
            can_evict_value,
        }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub(crate) fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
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

    pub fn keys(&self) -> std::collections::hash_map::Keys<'_, K, (u64, V)> {
        self.entries.keys()
    }

    pub fn values(&self) -> Values<'_, K, V> {
        Values(self.entries.values())
    }

    pub fn values_mut(&mut self) -> ValuesMut<'_, K, V> {
        ValuesMut(self.entries.values_mut())
    }

    pub fn iter(&self) -> Iter<'_, K, V> {
        Iter(self.entries.iter())
    }

    pub fn iter_mut(&mut self) -> IterMut<'_, K, V> {
        IterMut(self.entries.iter_mut())
    }
}

/// Concrete no-Drop iterator over values in an [`LruMap`].
/// Returning a concrete struct (rather than `impl Iterator`) matches
/// `HashMap::values()` temporary-drop behavior in `if let` expressions.
pub struct Values<'a, K, V>(std::collections::hash_map::Values<'a, K, (u64, V)>);

impl<K, V> Clone for Values<'_, K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<'a, K, V> Iterator for Values<'a, K, V> {
    type Item = &'a V;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(_, v)| v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> ExactSizeIterator for Values<'_, K, V> {}

/// Concrete no-Drop iterator over mutable values in an [`LruMap`].
pub struct ValuesMut<'a, K, V>(std::collections::hash_map::ValuesMut<'a, K, (u64, V)>);

impl<'a, K, V> Iterator for ValuesMut<'a, K, V> {
    type Item = &'a mut V;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(_, v)| v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> ExactSizeIterator for ValuesMut<'_, K, V> {}

/// Concrete no-Drop iterator over `(&K, &V)` entries in an [`LruMap`].
pub struct Iter<'a, K, V>(std::collections::hash_map::Iter<'a, K, (u64, V)>);

impl<K, V> Clone for Iter<'_, K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<'a, K, V> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(k, (_, v))| (k, v))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> ExactSizeIterator for Iter<'_, K, V> {}

/// Concrete no-Drop iterator over `(&K, &mut V)` entries in an [`LruMap`].
pub struct IterMut<'a, K, V>(std::collections::hash_map::IterMut<'a, K, (u64, V)>);

impl<'a, K, V> Iterator for IterMut<'a, K, V> {
    type Item = (&'a K, &'a mut V);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(k, (_, v))| (k, v))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<K, V> ExactSizeIterator for IterMut<'_, K, V> {}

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

    /// Returns `true` when inserting `key` would trigger eviction (the map is
    /// at or above `cap` and `key` is not already present).
    pub fn needs_eviction_for<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.cap > 0 && self.entries.len() >= self.cap && !self.entries.contains_key(key)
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

    /// Drop the least recently used entries for which both the map's value
    /// guard and `can_evict` return `true` until `len <= cap` (or no evictable
    /// entry remains). Protected entries stay in their relative queue order.
    pub fn evict_excess(&mut self, can_evict: impl FnMut(&K, &V) -> bool) -> usize {
        self.evict_to_target(self.cap, None, can_evict)
    }

    fn evict_to_target(
        &mut self,
        target: usize,
        keep_stamp: Option<u64>,
        mut can_evict: impl FnMut(&K, &V) -> bool,
    ) -> usize {
        if self.entries.len() <= target {
            self.maybe_compact_queue();
            return 0;
        }
        let value_guard = self.can_evict_value;
        let mut evicted = 0;
        let mut skipped: Vec<(u64, K)> = Vec::new();
        while self.entries.len() > target {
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
                    .is_some_and(|(_, value)| !value_guard(value) || !can_evict(&key, value));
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

    /// Look up or insert `key` with automatic recency tracking and bounded
    /// eviction (respecting the map's value guard).
    pub fn entry(&mut self, key: K) -> LruEntry<'_, K, V> {
        LruEntry { map: self, key }
    }

    /// Insert `key -> value`, marking it most recently used and evicting the
    /// oldest evictable entries if the map exceeds `cap`.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.insert_keeping(key, value, |_, _| true)
    }

    /// Insert `key -> value` and evict the oldest entries where both the value
    /// guard and `can_evict` return `true` until `len <= cap`. The entry just
    /// inserted is never immediately evicted by this call.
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
        self.evict_to_target(self.cap, Some(stamp), can_evict);
        prev
    }

    /// Insert `key -> value`, calling `build_protected` lazily ONLY when
    /// inserting `key` will actually trigger eviction (`len >= cap` and `key`
    /// is not already present). Never evicts the newly inserted entry or any
    /// entry for which the returned predicate returns `true` (allowing
    /// temporary overflow when all entries are protected).
    pub fn insert_protecting_with<F>(
        &mut self,
        key: K,
        value: V,
        build_protected: impl FnOnce() -> F,
    ) -> Option<V>
    where
        F: Fn(&K) -> bool,
    {
        if self.cap == 0 {
            return None;
        }
        let will_evict = self.needs_eviction_for(&key);
        let stamp = self.next_stamp();
        let prev = self
            .entries
            .insert(key.clone(), (stamp, value))
            .map(|(_, v)| v);
        self.queue.push_back((stamp, key));
        if will_evict {
            let is_protected = build_protected();
            self.evict_to_target(self.cap, Some(stamp), |k, _| !is_protected(k));
        } else {
            self.maybe_compact_queue();
        }
        prev
    }
}

/// Entry view returned by [`LruMap::entry`].
pub struct LruEntry<'a, K, V> {
    map: &'a mut LruMap<K, V>,
    key: K,
}

impl<'a, K: Eq + Hash + Clone, V> LruEntry<'a, K, V> {
    /// Return the value for `key`, inserting `V::default()` if absent while
    /// updating recency and enforcing the map's cap.
    pub fn or_default(self) -> &'a mut V
    where
        V: Default,
    {
        self.or_insert_with(V::default)
    }

    /// Return the value for `key`, inserting `default` if absent while updating
    /// recency and enforcing the map's cap.
    pub fn or_insert(self, default: V) -> &'a mut V {
        self.or_insert_with(|| default)
    }

    /// Return the value for `key`, inserting `default()` if absent while
    /// updating recency and enforcing the map's cap. Evicts oldest evictable
    /// entries before inserting so no panic-prone lookup is needed afterward.
    pub fn or_insert_with(self, default: impl FnOnce() -> V) -> &'a mut V {
        let missing = !self.map.entries.contains_key(&self.key);
        if missing && self.map.cap > 0 {
            self.map
                .evict_to_target(self.map.cap.saturating_sub(1), None, |_, _| true);
        } else {
            self.map.maybe_compact_queue();
        }
        let stamp = self.map.next_stamp();
        self.map.queue.push_back((stamp, self.key.clone()));
        let entry = self.map.entries.entry(self.key);
        let (cur_stamp, value) = entry.or_insert_with(|| (stamp, default()));
        *cur_stamp = stamp;
        value
    }
}

#[cfg(test)]
impl<K: Eq + Hash, V> std::ops::Index<&K> for LruMap<K, V> {
    type Output = V;

    fn index(&self, key: &K) -> &Self::Output {
        self.get(key).expect("no entry found for key")
    }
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
        map.insert_keeping(1, true, |_, loading| !*loading);
        map.insert_keeping(2, false, |_, loading| !*loading);
        map.insert_keeping(3, false, |_, loading| !*loading);
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&1), "protected loading entry kept");
        assert!(!map.contains_key(&2), "oldest non-loading entry evicted");
        assert!(map.contains_key(&3), "newly inserted entry kept");

        // When every entry is protected, nothing is evicted and no loop hangs.
        map.insert_keeping(4, true, |_, _| false);
        assert_eq!(map.len(), 3);
    }

    #[test]
    fn entry_updates_recency_and_respects_value_guard() {
        let mut map = LruMap::with_evict_guard(2, |loading: &bool| !*loading);
        *map.entry(1).or_default() = true; // protected loading
        *map.entry(2).or_default() = false;
        // Touching key 2 via entry keeps it newer than key 3? Insert 3 now evicts 2.
        *map.entry(3).or_default() = false;
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&1), "value-guarded entry survives entry()");
        assert!(!map.contains_key(&2), "oldest evictable entry evicted");
        assert!(map.contains_key(&3));
        assert!(map[&1]);
        assert!(!map[&3]);

        // Repeated entry() updates compact the lazy queue without losing live keys.
        for _ in 0..100 {
            *map.entry(3).or_default() = false;
        }
        *map.entry(4).or_default() = false;
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&1));
        assert!(!map.contains_key(&3));
        assert!(map.contains_key(&4));
    }

    #[test]
    fn insert_protecting_with_runs_closure_only_when_evicting() {
        let mut map = LruMap::new(2);
        let mut calls = 0usize;

        // Below cap: closure must NOT be called.
        map.insert_protecting_with(1, "a", || {
            calls += 1;
            |_: &i32| false
        });
        map.insert_protecting_with(2, "b", || {
            calls += 1;
            |_: &i32| false
        });
        assert_eq!(calls, 0, "below cap never invokes build_protected");

        // Updating an already-present key at cap: closure must NOT be called.
        map.insert_protecting_with(1, "a2", || {
            calls += 1;
            |_: &i32| false
        });
        assert_eq!(
            calls, 0,
            "updating existing key never invokes build_protected"
        );

        // Inserting a new key at cap: closure IS called once, protecting key 2.
        map.insert_protecting_with(3, "c", || {
            calls += 1;
            |id: &i32| *id == 2
        });
        assert_eq!(calls, 1, "new key at cap invokes build_protected once");
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&2), "protected key survives");
        assert!(map.contains_key(&3), "newly inserted key survives");
        assert!(!map.contains_key(&1), "unprotected key evicted");

        // When all entries are protected, newly inserted entry still stays (temporary overflow).
        map.insert_protecting_with(4, "d", || {
            calls += 1;
            |_: &i32| true
        });
        assert_eq!(calls, 2);
        assert_eq!(map.len(), 3);
        assert!(map.contains_key(&2));
        assert!(map.contains_key(&3));
        assert!(map.contains_key(&4));
    }

    #[test]
    fn repeated_touches_compact_lazy_queue() {
        let mut map = LruMap::new(4);
        for k in 1..=4 {
            map.insert(k, k);
        }
        for _ in 0..500 {
            map.touch(&1);
            map.touch(&2);
        }
        assert!(
            map.queue.len() <= 32,
            "lazy queue must stay bounded after repeated touches"
        );
        map.insert(5, 5);
        assert!(!map.contains_key(&3), "oldest untouched key evicted");
        assert!(map.contains_key(&1));
        assert!(map.contains_key(&2));
        assert!(map.contains_key(&4));
        assert!(map.contains_key(&5));
    }

    #[test]
    fn evict_excess_and_retain_drop_entries_cleanly() {
        let mut map = LruMap::new(2);
        map.insert_keeping(1, "p1", |_, _| false);
        map.insert_keeping(2, "p2", |_, _| false);
        map.insert_keeping(3, "p3", |_, _| false);
        assert_eq!(map.len(), 3);
        let dropped = map.evict_excess(|k, _| *k != 1);
        assert_eq!(dropped, 1);
        assert_eq!(map.len(), 2);
        assert!(map.contains_key(&1));
        assert!(!map.contains_key(&2));
        assert!(map.contains_key(&3));

        map.retain(|k, _| *k == 3);
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&3));
    }
}
