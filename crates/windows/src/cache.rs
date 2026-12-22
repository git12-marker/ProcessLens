//! Pure-std bounded LRU cache with O(1) lookup, insert, remove, and eviction.

use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

struct Node<K, V> {
    key: K,
    value: V,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Fixed-capacity least-recently-used cache implemented with an index-linked
/// list and `HashMap` (zero `unsafe`, zero external dependencies).
pub struct BoundedLru<K, V> {
    capacity: usize,
    map: HashMap<K, usize>,
    nodes: Vec<Option<Node<K, V>>>,
    free: Vec<usize>,
    head: Option<usize>, // Most recently used
    tail: Option<usize>, // Least recently used
}

impl<K: Eq + Hash + Clone, V: Clone> BoundedLru<K, V> {
    /// Create a new bounded LRU cache holding at most `capacity` entries.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            map: HashMap::with_capacity(capacity.min(256)),
            nodes: Vec::with_capacity(capacity.min(256)),
            free: Vec::new(),
            head: None,
            tail: None,
        }
    }

    /// Number of live entries currently stored.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` when the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Look up `key`, marking it as most recently used if present.
    pub fn get(&mut self, key: &K) -> Option<V> {
        let idx = *self.map.get(key)?;
        self.move_to_front(idx);
        self.nodes[idx].as_ref().map(|n| n.value.clone())
    }

    /// Insert or update `(key, value)`, evicting the least recently used entry
    /// when full.
    pub fn insert(&mut self, key: K, value: V) {
        if self.capacity == 0 {
            return;
        }
        if let Some(&idx) = self.map.get(&key) {
            if let Some(node) = self.nodes[idx].as_mut() {
                node.value = value;
            }
            self.move_to_front(idx);
            return;
        }
        if self.map.len() >= self.capacity
            && let Some(lru_idx) = self.tail
        {
            self.evict_index(lru_idx);
        }
        let idx = self.alloc_slot(Node {
            key: key.clone(),
            value,
            prev: None,
            next: self.head,
        });
        if let Some(old_head) = self.head {
            if let Some(node) = self.nodes[old_head].as_mut() {
                node.prev = Some(idx);
            }
        } else {
            self.tail = Some(idx);
        }
        self.head = Some(idx);
        self.map.insert(key, idx);
    }

    /// Remove `key` if present, returning its cached value.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let idx = self.map.remove(key)?;
        self.unlink(idx);
        let node = self.nodes[idx].take()?;
        self.free.push(idx);
        Some(node.value)
    }

    /// Drop all entries whose keys are not in `active`.
    pub fn retain_keys(&mut self, active: &BTreeSet<K>)
    where
        K: Ord,
    {
        let stale: Vec<K> = self
            .map
            .keys()
            .filter(|k| !active.contains(*k))
            .cloned()
            .collect();
        for key in stale {
            let _ = self.remove(&key);
        }
    }

    /// Remove all entries from the cache.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = None;
        self.tail = None;
    }

    fn alloc_slot(&mut self, node: Node<K, V>) -> usize {
        if let Some(idx) = self.free.pop() {
            self.nodes[idx] = Some(node);
            idx
        } else {
            let idx = self.nodes.len();
            self.nodes.push(Some(node));
            idx
        }
    }

    fn evict_index(&mut self, idx: usize) {
        self.unlink(idx);
        if let Some(node) = self.nodes[idx].take() {
            self.map.remove(&node.key);
            self.free.push(idx);
        }
    }

    fn unlink(&mut self, idx: usize) {
        let (prev, next) = match self.nodes[idx].as_ref() {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(nn) = self.nodes[n].as_mut() {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(node) = self.nodes[idx].as_mut() {
            node.prev = None;
            node.next = None;
        }
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.unlink(idx);
        if let Some(old_head) = self.head
            && let Some(oh) = self.nodes[old_head].as_mut()
        {
            oh.prev = Some(idx);
        }
        if let Some(node) = self.nodes[idx].as_mut() {
            node.prev = None;
            node.next = self.head;
        }
        self.head = Some(idx);
        if self.tail.is_none() {
            self.tail = Some(idx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used() {
        let mut lru = BoundedLru::new(2);
        lru.insert(1, "a");
        lru.insert(2, "b");
        assert_eq!(lru.get(&1), Some("a")); // 1 becomes MRU, 2 is LRU
        lru.insert(3, "c"); // evicts 2
        assert_eq!(lru.get(&2), None);
        assert_eq!(lru.get(&1), Some("a"));
        assert_eq!(lru.get(&3), Some("c"));
    }

    #[test]
    fn remove_and_retain_keys_work() {
        let mut lru = BoundedLru::new(4);
        lru.insert(10, "x");
        lru.insert(20, "y");
        lru.insert(30, "z");
        assert_eq!(lru.remove(&20), Some("y"));
        assert_eq!(lru.len(), 2);

        let keep: BTreeSet<i32> = [30].into_iter().collect();
        lru.retain_keys(&keep);
        assert_eq!(lru.get(&10), None);
        assert_eq!(lru.get(&30), Some("z"));
        lru.clear();
        assert!(lru.is_empty());
    }
}
