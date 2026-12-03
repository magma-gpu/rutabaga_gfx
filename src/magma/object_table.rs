// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::RwLock;

/// Concurrent `K -> Arc<V>` object table that never exposes lock guards to callers.
///
/// Lookups clone the `Arc<V>` and release the read lock immediately, and mutations
/// drop any displaced or removed `Arc<V>` after releasing the write lock so object
/// destructors never run while holding the table lock.
pub struct ObjectTable<K, V> {
    inner: RwLock<BTreeMap<K, Arc<V>>>,
}

impl<K, V> Default for ObjectTable<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> ObjectTable<K, V> {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(BTreeMap::new()),
        }
    }

    pub fn get<Q>(&self, key: &Q) -> Option<Arc<V>>
    where
        K: Borrow<Q> + Ord,
        Q: Ord + ?Sized,
    {
        self.inner.read().unwrap().get(key).cloned()
    }

    /// Resolves multiple keys under a single read lock acquisition.
    pub fn get_many<'a, Q, I>(&self, keys: I) -> Vec<Option<Arc<V>>>
    where
        K: Borrow<Q> + Ord,
        Q: Ord + ?Sized + 'a,
        I: IntoIterator<Item = &'a Q>,
    {
        let map = self.inner.read().unwrap();
        keys.into_iter().map(|key| map.get(key).cloned()).collect()
    }

    pub fn insert(&self, key: K, value: V)
    where
        K: Ord,
    {
        let replaced = self.inner.write().unwrap().insert(key, Arc::new(value));
        drop(replaced);
    }

    pub fn remove<Q>(&self, key: &Q) -> Option<Arc<V>>
    where
        K: Borrow<Q> + Ord,
        Q: Ord + ?Sized,
    {
        self.inner.write().unwrap().remove(key)
    }
}
