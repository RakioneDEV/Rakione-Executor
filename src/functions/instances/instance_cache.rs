// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct InstanceCache {
    by_addr: HashMap<usize, u64>,
    by_handle: HashMap<u64, usize>,
    next: u64,
}

impl InstanceCache {
    pub fn handle_for(&mut self, addr: usize) -> u64 {
        if let Some(&h) = self.by_addr.get(&addr) {
            return h;
        }
        self.next += 1;
        self.by_addr.insert(addr, self.next);
        self.by_handle.insert(self.next, addr);
        self.next
    }

    pub fn addr_of(&self, handle: u64) -> Option<usize> {
        self.by_handle.get(&handle).copied()
    }

    pub fn invalidate(&mut self, addr: usize) {
        if let Some(h) = self.by_addr.remove(&addr) {
            self.by_handle.remove(&h);
        }
    }

    pub fn clear(&mut self) {
        self.by_addr.clear();
        self.by_handle.clear();
    }

    pub fn len(&self) -> usize {
        self.by_addr.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_addr.is_empty()
    }
}

pub static CACHE: Mutex<Option<InstanceCache>> = Mutex::new(None);

pub fn with<R>(f: impl FnOnce(&mut InstanceCache) -> R) -> R {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(InstanceCache::default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_and_never_reused() {
        let mut c = InstanceCache::default();
        let a = c.handle_for(0x1000);
        assert_eq!(c.handle_for(0x1000), a);
        assert_eq!(c.addr_of(a), Some(0x1000));

        c.invalidate(0x1000);
        assert_eq!(c.addr_of(a), None);
        let b = c.handle_for(0x1000);
        assert_ne!(a, b);

        c.clear();
        assert!(c.is_empty());
        assert_eq!(c.addr_of(b), None);
        assert!(c.handle_for(0x2000) > b);
    }
}
