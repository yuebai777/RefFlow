//! Bounded in-memory caches for decoded thumbnails and active playback frames.
//!
//! Pure `std` implementation with zero `unsafe`, zero panicking unwraps, and
//! hard upper bounds on retained memory.

use std::collections::HashMap;
use std::hash::Hash;

/// Default thumbnail LRU cache byte ceiling (32 MiB).
pub const DEFAULT_THUMB_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Default thumbnail LRU cache entry count ceiling.
pub const DEFAULT_THUMB_CACHE_MAX_ENTRIES: usize = 150;

/// Snapshot of occupancy and cumulative access counters for [`BoundedLruCache`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LruStats {
    pub entries: usize,
    pub bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

struct Node<K, V> {
    key: K,
    value: V,
    byte_size: usize,
    /// Link toward the most-recently-used (`head`) side.
    prev: Option<usize>,
    /// Link toward the least-recently-used (`tail`) side.
    next: Option<usize>,
}

/// Strictly bounded LRU cache enforced by both total byte size and entry count.
///
/// Backed by an index-based doubly-linked list inside a `Vec` with a free list
/// and a `HashMap<K, usize>`, giving O(1) lookup, promotion, insertion, and
/// eviction without `unsafe`.
pub struct BoundedLruCache<K, V> {
    map: HashMap<K, usize>,
    nodes: Vec<Option<Node<K, V>>>,
    free: Vec<usize>,
    /// Most-recently-used entry index.
    head: Option<usize>,
    /// Least-recently-used entry index.
    tail: Option<usize>,
    used_bytes: usize,
    max_bytes: usize,
    max_entries: usize,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl<K: Eq + Hash + Clone, V> BoundedLruCache<K, V> {
    /// Creates a new cache capped at `max_bytes` total payload bytes and
    /// `max_entries` resident items.
    #[must_use]
    pub fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: None,
            tail: None,
            used_bytes: 0,
            max_bytes,
            max_entries,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    /// Looks up `key`, promoting it to most-recently-used on a hit.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let Some(&idx) = self.map.get(key) else {
            self.misses = self.misses.saturating_add(1);
            return None;
        };
        self.move_to_front(idx);
        let value = self
            .nodes
            .get(idx)
            .and_then(Option::as_ref)
            .map(|node| &node.value);
        if value.is_some() {
            self.hits = self.hits.saturating_add(1);
        } else {
            self.misses = self.misses.saturating_add(1);
        }
        value
    }

    /// Returns whether `key` is currently cached without updating recency or
    /// hit/miss counters.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }

    /// Inserts `value` accounting for `byte_size` bytes, returning `true` if
    /// stored.
    ///
    /// Returns `false` without mutating the cache if `byte_size > max_bytes`
    /// or `max_entries == 0`. Replacing an existing key drops the previous
    /// value and adjusts `used_bytes` accurately before checking eviction.
    pub fn insert(&mut self, key: K, value: V, byte_size: usize) -> bool {
        if byte_size > self.max_bytes || self.max_entries == 0 {
            return false;
        }

        if let Some(&existing_idx) = self.map.get(&key) {
            // Free the old entry first so its bytes and slot count toward the
            // replacement without falsely evicting unrelated LRU entries.
            let _ = self.take_node(existing_idx);
        }

        // Safe subtraction: `byte_size <= self.max_bytes` was verified above.
        let byte_limit_before_insert = self.max_bytes - byte_size;
        while (self.used_bytes > byte_limit_before_insert || self.map.len() >= self.max_entries)
            && self.pop_lru()
        {}

        let node = Node {
            key: key.clone(),
            value,
            byte_size,
            prev: None,
            next: None,
        };
        let idx = match self.free.pop() {
            Some(reused) => {
                if let Some(slot) = self.nodes.get_mut(reused) {
                    *slot = Some(node);
                    reused
                } else {
                    let pushed = self.nodes.len();
                    self.nodes.push(Some(node));
                    pushed
                }
            }
            None => {
                let pushed = self.nodes.len();
                self.nodes.push(Some(node));
                pushed
            }
        };

        self.map.insert(key, idx);
        self.used_bytes = self.used_bytes.saturating_add(byte_size);
        self.push_front(idx);
        true
    }

    /// Removes and returns the value associated with `key`, if present.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let idx = self.map.get(key).copied()?;
        self.take_node(idx).map(|node| node.value)
    }

    /// Drops all cached entries immediately and resets `used_bytes` to `0`.
    ///
    /// Cumulative `hits`, `misses`, and `evictions` counters are preserved.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = None;
        self.tail = None;
        self.used_bytes = 0;
    }

    /// Temporarily evicts least-recently-used entries until occupancy satisfies
    /// `used_bytes <= max_bytes` and `len <= max_entries`, without lowering
    /// the cache's configured ceiling.
    pub fn shrink_to_limits(&mut self, max_bytes: usize, max_entries: usize) {
        while (self.used_bytes > max_bytes || self.map.len() > max_entries) && self.pop_lru() {}
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[must_use]
    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    #[must_use]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    #[must_use]
    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    #[must_use]
    pub fn stats(&self) -> LruStats {
        LruStats {
            entries: self.map.len(),
            bytes: self.used_bytes,
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
        }
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.detach(idx);
        self.push_front(idx);
    }

    fn detach(&mut self, idx: usize) {
        let (prev, next) = match self.nodes.get_mut(idx).and_then(Option::as_mut) {
            Some(node) => {
                let links = (node.prev, node.next);
                node.prev = None;
                node.next = None;
                links
            }
            None => return,
        };

        match prev {
            Some(prev_idx) => {
                if let Some(prev_node) = self.nodes.get_mut(prev_idx).and_then(Option::as_mut) {
                    prev_node.next = next;
                }
            }
            None => self.head = next,
        }

        match next {
            Some(next_idx) => {
                if let Some(next_node) = self.nodes.get_mut(next_idx).and_then(Option::as_mut) {
                    next_node.prev = prev;
                }
            }
            None => self.tail = prev,
        }
    }

    fn push_front(&mut self, idx: usize) {
        let old_head = self.head;
        if let Some(node) = self.nodes.get_mut(idx).and_then(Option::as_mut) {
            node.prev = None;
            node.next = old_head;
        } else {
            return;
        }

        match old_head {
            Some(head_idx) => {
                if let Some(head_node) = self.nodes.get_mut(head_idx).and_then(Option::as_mut) {
                    head_node.prev = Some(idx);
                }
            }
            None => self.tail = Some(idx),
        }

        self.head = Some(idx);
    }

    fn take_node(&mut self, idx: usize) -> Option<Node<K, V>> {
        self.detach(idx);
        let node = self.nodes.get_mut(idx).and_then(Option::take)?;
        self.free.push(idx);
        self.used_bytes = self.used_bytes.saturating_sub(node.byte_size);
        self.map.remove(&node.key);
        Some(node)
    }

    fn pop_lru(&mut self) -> bool {
        let Some(tail_idx) = self.tail else {
            return false;
        };
        if self.take_node(tail_idx).is_some() {
            self.evictions = self.evictions.saturating_add(1);
            true
        } else {
            false
        }
    }
}

/// Strictly bounded two-slot cache holding at most the current playback frame
/// and one prefetched next frame.
///
/// Old frames are dropped synchronously as soon as they are replaced or
/// superseded by navigation.
pub struct FrameSlotCache<K, V> {
    current: Option<(K, V)>,
    prefetch: Option<(K, V)>,
}

impl<K: Eq + Clone, V> Default for FrameSlotCache<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Clone, V> FrameSlotCache<K, V> {
    /// Creates an empty two-slot frame cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            current: None,
            prefetch: None,
        }
    }

    /// Returns the currently displayed frame slot, if populated.
    #[must_use]
    pub fn current(&self) -> Option<(&K, &V)> {
        self.current.as_ref().map(|(key, value)| (key, value))
    }

    /// Returns the prefetched next frame slot, if populated.
    #[must_use]
    pub fn prefetch(&self) -> Option<(&K, &V)> {
        self.prefetch.as_ref().map(|(key, value)| (key, value))
    }

    /// Looks up `key`, checking `current` first and then `prefetch`.
    #[must_use]
    pub fn get(&self, key: &K) -> Option<&V> {
        if let Some((current_key, value)) = &self.current
            && current_key == key
        {
            return Some(value);
        }
        if let Some((prefetch_key, value)) = &self.prefetch
            && prefetch_key == key
        {
            return Some(value);
        }
        None
    }

    /// Replaces the current frame slot, immediately dropping the previous
    /// current frame (and clearing `prefetch` if it held the same key).
    pub fn set_current(&mut self, key: K, value: V) {
        if let Some((prefetch_key, _)) = &self.prefetch
            && prefetch_key == &key
        {
            self.prefetch = None;
        }
        self.current = Some((key, value));
    }

    /// Stores a prefetched next frame, dropping any previous prefetched frame.
    ///
    /// Ignored when `key` already occupies `current` to avoid duplicate frame
    /// storage.
    pub fn set_prefetch(&mut self, key: K, value: V) {
        if let Some((current_key, _)) = &self.current
            && current_key == &key
        {
            return;
        }
        self.prefetch = Some((key, value));
    }

    /// Advances playback to `key`.
    ///
    /// - Returns `true` if `current` already matches `key`.
    /// - Promotes `prefetch` into `current` (immediately dropping the old
    ///   `current` frame) and returns `true` if `prefetch` matches `key`.
    /// - Otherwise drops both `current` and `prefetch` immediately so no stale
    ///   frame lingers, and returns `false`.
    pub fn advance_to(&mut self, key: &K) -> bool {
        if let Some((current_key, _)) = &self.current
            && current_key == key
        {
            return true;
        }
        if let Some((prefetch_key, _)) = &self.prefetch
            && prefetch_key == key
        {
            let promoted = self.prefetch.take();
            self.current = promoted;
            return true;
        }
        self.current = None;
        self.prefetch = None;
        false
    }

    /// Immediately drops both `current` and `prefetch` frames.
    pub fn clear(&mut self) {
        self.current = None;
        self.prefetch = None;
    }

    /// Returns the number of resident frames (always `0`, `1`, or `2`).
    #[must_use]
    pub fn resident_count(&self) -> usize {
        usize::from(self.current.is_some()) + usize::from(self.prefetch.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct DropTracker {
        id: usize,
        drops: Arc<AtomicUsize>,
    }

    impl DropTracker {
        fn new(id: usize, drops: &Arc<AtomicUsize>) -> Self {
            Self {
                id,
                drops: Arc::clone(drops),
            }
        }
    }

    impl Drop for DropTracker {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn default_constants_match_spec() {
        assert_eq!(DEFAULT_THUMB_CACHE_MAX_BYTES, 32 * 1024 * 1024);
        assert_eq!(DEFAULT_THUMB_CACHE_MAX_ENTRIES, 150);
    }

    #[test]
    fn lru_eviction_order_respects_hits() {
        let mut cache = BoundedLruCache::new(30, 10);
        assert!(cache.insert("A", 1, 10));
        assert!(cache.insert("B", 2, 10));
        assert!(cache.insert("C", 3, 10));

        // Promote A to MRU; order (MRU -> LRU) becomes A, C, B.
        assert_eq!(cache.get(&"A"), Some(&1));

        // Inserting D must evict B, the least recently used entry.
        assert!(cache.insert("D", 4, 10));
        assert_eq!(cache.get(&"B"), None);
        assert_eq!(cache.get(&"A"), Some(&1));
        assert_eq!(cache.get(&"C"), Some(&3));
        assert_eq!(cache.get(&"D"), Some(&4));

        assert_eq!(
            cache.stats(),
            LruStats {
                entries: 3,
                bytes: 30,
                hits: 4,
                misses: 1,
                evictions: 1,
            }
        );
    }

    #[test]
    fn lru_byte_cap_and_oversized_rejection() {
        let mut cache = BoundedLruCache::new(100, 10);
        assert!(!cache.insert("huge", 0, 101));
        assert!(cache.is_empty());
        assert_eq!(cache.used_bytes(), 0);

        assert!(cache.insert("A", 1, 60));
        assert!(cache.insert("B", 2, 40));
        assert_eq!(cache.used_bytes(), 100);
        assert_eq!(cache.len(), 2);

        // Oversized replacement must be rejected without exceeding cap or dropping existing key.
        assert!(!cache.insert("A", 99, 101));
        assert_eq!(cache.get(&"A"), Some(&1));
        assert_eq!(cache.used_bytes(), 100);

        // `get(&"A")` promoted A, so B(40) is evicted first, then A(60) because 60 + 50 > 100.
        assert!(cache.insert("C", 3, 50));
        assert!(!cache.contains(&"B"));
        assert!(!cache.contains(&"A"));
        assert!(cache.contains(&"C"));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 50);

        let mut zero_entries = BoundedLruCache::new(1024, 0);
        assert!(!zero_entries.insert("X", 1, 0));
        assert!(zero_entries.is_empty());

        let mut zero_bytes = BoundedLruCache::new(0, 2);
        assert!(!zero_bytes.insert("X", 1, 1));
        assert!(zero_bytes.insert("Z", 2, 0));
        assert_eq!(zero_bytes.len(), 1);
        assert_eq!(zero_bytes.used_bytes(), 0);
    }

    #[test]
    fn lru_byte_cap_evicts_minimum_entries_needed() {
        let mut cache = BoundedLruCache::new(100, 10);
        assert!(cache.insert("A", 1, 60));
        assert!(cache.insert("B", 2, 40));
        // Inserting C(50) only needs to evict A(60); B(40) + C(50) = 90 <= 100.
        assert!(cache.insert("C", 3, 50));
        assert!(!cache.contains(&"A"));
        assert!(cache.contains(&"B"));
        assert!(cache.contains(&"C"));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.used_bytes(), 90);
        assert_eq!(cache.stats().evictions, 1);

        // Inserting D(60) must evict both B(40) and C(50).
        assert!(cache.insert("D", 4, 60));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 60);
        assert!(cache.contains(&"D"));
        assert_eq!(cache.stats().evictions, 3);
    }

    #[test]
    fn lru_entry_cap_enforced_and_contains_does_not_promote() {
        let mut cache = BoundedLruCache::new(1024, 3);
        assert!(cache.insert(1, "one", 10));
        assert!(cache.insert(2, "two", 10));
        assert!(cache.insert(3, "three", 10));
        assert!(cache.insert(4, "four", 10));

        assert_eq!(cache.len(), 3);
        assert_eq!(cache.used_bytes(), 30);
        assert!(!cache.contains(&1));
        // `contains` must not refresh recency, so key 2 stays LRU.
        assert!(cache.contains(&2));
        assert!(cache.insert(5, "five", 10));
        assert!(!cache.contains(&2));
        assert!(cache.contains(&3));
        assert!(cache.contains(&4));
        assert!(cache.contains(&5));
        assert_eq!(cache.stats().evictions, 2);
    }

    #[test]
    fn lru_overwrite_updates_bytes_and_drops_old_value() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut cache = BoundedLruCache::new(100, 2);

        assert!(cache.insert("A", DropTracker::new(1, &drops), 60));
        assert!(cache.insert("B", DropTracker::new(2, &drops), 40));
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert_eq!(cache.used_bytes(), 100);

        // Replacing A with a smaller value drops old A immediately without evicting B.
        assert!(cache.insert("A", DropTracker::new(3, &drops), 50));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.used_bytes(), 90);
        assert_eq!(cache.stats().evictions, 0);
        assert_eq!(cache.get(&"A").map(|v| v.id), Some(3));
        assert!(cache.contains(&"B"));

        // Replacing A with 80 bytes drops old A and evicts B (80 + 40 > 100).
        assert!(cache.insert("A", DropTracker::new(4, &drops), 80));
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 80);
        assert_eq!(cache.stats().evictions, 1);

        // Removing A returns ownership without dropping until caller drops it.
        assert!(cache.remove(&"missing").is_none());
        let removed = cache.remove(&"A");
        assert_eq!(removed.as_ref().map(|v| v.id), Some(4));
        assert_eq!(cache.used_bytes(), 0);
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        drop(removed);
        assert_eq!(drops.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn lru_shrink_to_limits_and_clear_drop_values() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut cache = BoundedLruCache::new(100, 4);

        for i in 0..4 {
            assert!(cache.insert(i, DropTracker::new(i, &drops), 25));
        }
        let _ = cache.get(&0); // Promote 0; order (MRU -> LRU): 0, 3, 2, 1.
        let _ = cache.get(&99); // Miss.

        cache.shrink_to_limits(50, 10);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.used_bytes(), 50);
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert!(!cache.contains(&1));
        assert!(!cache.contains(&2));
        assert_eq!(cache.max_bytes(), 100);
        assert_eq!(cache.max_entries(), 4);

        cache.shrink_to_limits(100, 1);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.used_bytes(), 25);
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        assert!(cache.contains(&0));

        // Original ceilings remain intact after temporary shrink.
        assert!(cache.insert(10, DropTracker::new(10, &drops), 25));
        assert!(cache.insert(11, DropTracker::new(11, &drops), 25));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.used_bytes(), 75);

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.used_bytes(), 0);
        assert_eq!(drops.load(Ordering::SeqCst), 6);
        assert_eq!(
            cache.stats(),
            LruStats {
                entries: 0,
                bytes: 0,
                hits: 1,
                misses: 1,
                evictions: 3,
            }
        );
    }

    #[test]
    fn lru_remove_head_middle_tail_and_reuse_slots() {
        let mut cache = BoundedLruCache::new(100, 3);
        assert!(cache.insert("A", 1, 10));
        assert!(cache.insert("B", 2, 10));
        assert!(cache.insert("C", 3, 10));

        // Remove middle (B), head (C), and tail (A).
        assert_eq!(cache.remove(&"B"), Some(2));
        assert_eq!(cache.remove(&"C"), Some(3));
        assert_eq!(cache.remove(&"A"), Some(1));
        assert!(cache.is_empty());
        assert_eq!(cache.used_bytes(), 0);

        // Reuse freed slots cleanly.
        assert!(cache.insert("D", 4, 20));
        assert!(cache.insert("E", 5, 30));
        assert!(cache.insert("F", 6, 40));
        assert!(cache.insert("G", 7, 10));
        assert!(!cache.contains(&"D"));
        assert_eq!(cache.used_bytes(), 80);
        assert_eq!(cache.len(), 3);
    }

    #[test]
    fn frame_slot_cache_drop_on_advance_and_bounded_slots() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut slots = FrameSlotCache::default();
        assert_eq!(slots.resident_count(), 0);
        assert!(slots.current().is_none());
        assert!(slots.prefetch().is_none());

        let token = Arc::new(());
        slots.set_current("f1", (DropTracker::new(1, &drops), Arc::clone(&token)));
        assert_eq!(slots.resident_count(), 1);
        assert_eq!(Arc::strong_count(&token), 2);

        // Prefetching the current key is ignored to avoid duplicate storage.
        slots.set_prefetch("f1", (DropTracker::new(10, &drops), Arc::clone(&token)));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(slots.resident_count(), 1);
        assert!(slots.prefetch().is_none());
        assert_eq!(
            slots.current().map(|(k, (t, _))| (*k, t.id)),
            Some(("f1", 1))
        );

        slots.set_prefetch("f2", (DropTracker::new(2, &drops), Arc::clone(&token)));
        assert_eq!(slots.resident_count(), 2);
        assert!(slots.get(&"f1").is_some());
        assert!(slots.get(&"f2").is_some());

        // Replacing prefetch immediately drops the previous prefetched frame.
        slots.set_prefetch("f3", (DropTracker::new(3, &drops), Arc::clone(&token)));
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert_eq!(slots.resident_count(), 2);
        assert!(slots.get(&"f2").is_none());
        assert!(slots.get(&"f3").is_some());

        // Advancing to current is a no-op returning true.
        assert!(slots.advance_to(&"f1"));
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert_eq!(slots.resident_count(), 2);

        // Advancing to prefetch promotes it and drops old current immediately.
        assert!(slots.advance_to(&"f3"));
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        assert_eq!(slots.resident_count(), 1);
        assert!(slots.prefetch().is_none());
        assert_eq!(
            slots.current().map(|(k, (t, _))| (*k, t.id)),
            Some(("f3", 3))
        );

        slots.set_prefetch("f4", (DropTracker::new(4, &drops), Arc::clone(&token)));
        assert_eq!(slots.resident_count(), 2);

        // Advancing to an uncached frame drops both current and prefetch.
        assert!(!slots.advance_to(&"f99"));
        assert_eq!(drops.load(Ordering::SeqCst), 5);
        assert_eq!(slots.resident_count(), 0);
        assert_eq!(Arc::strong_count(&token), 1);

        // Setting current to the prefetched key clears duplicate prefetch slot.
        slots.set_current("f5", (DropTracker::new(5, &drops), Arc::clone(&token)));
        slots.set_prefetch("f6", (DropTracker::new(6, &drops), Arc::clone(&token)));
        slots.set_current("f6", (DropTracker::new(60, &drops), Arc::clone(&token)));
        assert_eq!(drops.load(Ordering::SeqCst), 7);
        assert_eq!(slots.resident_count(), 1);
        assert!(slots.prefetch().is_none());
        assert_eq!(
            slots.current().map(|(k, (t, _))| (*k, t.id)),
            Some(("f6", 60))
        );

        slots.clear();
        assert_eq!(drops.load(Ordering::SeqCst), 8);
        assert_eq!(slots.resident_count(), 0);
        assert_eq!(Arc::strong_count(&token), 1);
    }
}
