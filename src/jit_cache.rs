//! Shared ownership of immutable executable mappings. Each calling convention
//! has its own cache. An executing statement keeps its mapping alive even if
//! another thread evicts the entry.
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

// Per-table batch binders discard these shape maps before execution.
pub(crate) const MAX_SHAPES: usize = 64;
pub(crate) const MAX_SYMBOLS: usize = 31;

// Four scalar/block ABIs share 3 MiB. Reserve the remaining MiB of
// retained code for statement sites, operator pipelines and row drivers.
pub(crate) const CACHE_BYTES: usize = 3 * 1024 * 1024 / 4;
static PAGE_SIZE: LazyLock<usize> = LazyLock::new(|| {
    // SAFETY: sysconf reads a process-independent system parameter.
    usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or_default()
});

pub(crate) struct Code {
    address: usize,
    size: usize,
    pub(crate) variables: Vec<String>,
}

impl Code {
    pub(crate) fn publish(bytes: &[u8], variables: Vec<String>) -> Option<Self> {
        let page = *PAGE_SIZE;
        if bytes.is_empty() || page == 0 {
            return None;
        }
        let size = bytes.len().checked_next_multiple_of(page)?;
        // SAFETY: the new private region is writable and at least bytes.len()
        // bytes long. Only publish it after switching from RW to RX.
        unsafe {
            let ptr = libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            if ptr == libc::MAP_FAILED {
                return None;
            }
            let code = Self {
                address: ptr as usize,
                size,
                variables,
            };
            if ptr.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
            if libc::mprotect(ptr, size, libc::PROT_READ | libc::PROT_EXEC) != 0 {
                return None; // Drop releases the mapping on failure as well.
            }
            Some(code)
        }
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }

    pub(crate) fn entry(&self) -> *const () {
        self.address as *const ()
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        // SAFETY: the last owner releases exactly the original mapping.
        unsafe {
            libc::munmap(self.address as *mut libc::c_void, self.size);
        }
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<Arc<[u8]>, Arc<Code>>,
    order: VecDeque<Arc<[u8]>>,
    used: usize,
}

impl Cache {
    pub(crate) fn shared() -> Mutex<Self> {
        Mutex::new(Self::default())
    }

    pub(crate) fn get_or_compile(
        &mut self,
        key: Vec<u8>,
        emit: impl FnOnce() -> (Vec<u8>, Vec<String>),
    ) -> Option<Arc<Code>> {
        if let Some(code) = self.entries.get(key.as_slice()) {
            return Some(Arc::clone(code));
        }
        let (bytes, variables) = emit();
        let code = Arc::new(Code::publish(&bytes, variables)?);
        if code.size > CACHE_BYTES {
            return Some(code);
        }
        while self.used > CACHE_BYTES - code.size {
            let oldest = self.order.pop_front()?;
            self.used -= self.entries.remove(&oldest)?.size;
        }
        let key: Arc<[u8]> = key.into();
        self.order.push_back(Arc::clone(&key));
        self.entries.insert(key, Arc::clone(&code));
        self.used += code.size;
        Some(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_releases_only_an_unreferenced_mapping() {
        let mut cache = Cache::default();
        let first = cache
            .get_or_compile("first".into(), || (vec![1], vec![]))
            .unwrap();
        let weak = Arc::downgrade(&first);
        let hit = cache
            .get_or_compile("first".into(), || unreachable!())
            .unwrap();
        assert!(Arc::ptr_eq(&first, &hit));
        drop(hit);
        let second = cache
            .get_or_compile("second".into(), || (vec![0; CACHE_BYTES], vec![]))
            .unwrap();
        assert_eq!(cache.used, CACHE_BYTES);
        assert!(!cache.entries.contains_key("first".as_bytes()));
        assert_ne!(first.entry(), second.entry());
        assert!(weak.upgrade().is_some());
        drop(first);
        assert!(weak.upgrade().is_none());
        assert!(cache
            .get_or_compile("empty".into(), || (vec![], vec![]))
            .is_none());
    }
}
