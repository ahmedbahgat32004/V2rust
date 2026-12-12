//! A value built once per key and kept, in a cell a `&self` method can write.
//!
//! The log page and the server list both keep something expensive that only
//! changes when their inputs do, and both are drawn from `&self` methods, so the
//! cache has to sit behind a `RefCell`. That is where this went wrong once: the
//! first version matched on `cell.borrow()` and then wrote the rebuilt value from
//! inside the same match, so the cell was still borrowed and the write panicked -
//! on the main thread, which takes the whole window down.
//!
//! The rule this type enforces is in the shape of the code: the cache is looked
//! at in one short borrow that ends before anything is built, and the build runs
//! with the cell free. A build that touches the same cache - a page that reads
//! its own rows while building them - therefore cannot meet a borrow that is
//! still held, which is the case the test below drives.

use std::cell::RefCell;
use std::sync::Arc;

/// A cached vector, rebuilt when the key changes.
pub struct RefCache<T> {
    cell: RefCell<Option<(u64, Arc<Vec<T>>)>>,
}

impl<T> Default for RefCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> RefCache<T> {
    pub const fn new() -> Self {
        Self {
            cell: RefCell::new(None),
        }
    }

    /// The rows for this key, built if the ones already here are for another
    /// key. The build runs with the cell not borrowed.
    pub fn get(&self, key: u64, build: impl FnOnce() -> Vec<T>) -> Arc<Vec<T>> {
        let hit = {
            let held = self.cell.borrow();
            match held.as_ref() {
                Some((k, v)) if *k == key => Some(v.clone()),
                _ => None,
            }
        };
        if let Some(v) = hit {
            return v;
        }
        let built = Arc::new(build());
        *self.cell.borrow_mut() = Some((key, built.clone()));
        built
    }

    /// Forget what is kept, so the next `get` builds again.
    pub fn clear(&self) {
        *self.cell.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// The same key is built once: that is the whole point of the cache.
    #[test]
    fn the_same_key_builds_once() {
        let c: RefCache<u32> = RefCache::new();
        let builds = Cell::new(0);
        for _ in 0..5 {
            let v = c.get(7, || {
                builds.set(builds.get() + 1);
                vec![1, 2, 3]
            });
            assert_eq!(*v, vec![1, 2, 3]);
        }
        assert_eq!(builds.get(), 1);
    }

    /// A new key builds again, and the old rows are not served.
    #[test]
    fn a_new_key_builds_again() {
        let c: RefCache<u32> = RefCache::new();
        let builds = Cell::new(0);
        let a = c.get(1, || {
            builds.set(builds.get() + 1);
            vec![1]
        });
        let b = c.get(2, || {
            builds.set(builds.get() + 1);
            vec![2]
        });
        assert_eq!(*a, vec![1]);
        assert_eq!(*b, vec![2]);
        assert_eq!(builds.get(), 2);
    }

    /// The crash this type exists to prevent: a build that touches the cache it
    /// is filling must not meet a borrow that is still held. The first version
    /// of the log page did exactly this and panicked on the main thread.
    #[test]
    fn a_build_may_touch_the_cache_it_is_filling() {
        let c: RefCache<u32> = RefCache::new();
        let v = c.get(1, || {
            // what a page reading its own rows does: clear, and look
            c.clear();
            assert!(c.get(9, || vec![9]).len() == 1);
            vec![4, 5]
        });
        assert_eq!(*v, vec![4, 5]);
    }

    /// A build that reads the cache sees nothing kept for its key yet, rather
    /// than the row it is in the middle of building.
    #[test]
    fn a_build_does_not_see_its_own_half_built_row() {
        let c: RefCache<u32> = RefCache::new();
        let seen = Cell::new(false);
        let _ = c.get(3, || {
            let inner = c.get(3, || vec![0]);
            seen.set(*inner == vec![0]);
            vec![1]
        });
        assert!(seen.get(), "the inner call did not get its own rows");
    }
}
