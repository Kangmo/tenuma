use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[global_allocator]
static METER: Meter = Meter;
struct Meter;
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static REALLOC: AtomicUsize = AtomicUsize::new(0);
static FREE: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);

// SAFETY: pass each pointer and layout unchanged to System. Only relaxed
// atomics are used in the callbacks, with no allocating or panicking code.
// Sample boundaries occur outside worker scopes, after joining all threads.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        System.alloc_zeroed(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        FREE.fetch_add(1, Relaxed);
        System.dealloc(pointer, layout);
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        REALLOC.fetch_add(1, Relaxed);
        BYTES.fetch_add(size, Relaxed);
        System.realloc(pointer, layout, size)
    }
}

pub struct Counts {
    alloc: usize,
    realloc: usize,
    free: usize,
    bytes: usize,
}

pub fn snapshot() -> Counts {
    Counts {
        alloc: ALLOC.load(Relaxed),
        realloc: REALLOC.load(Relaxed),
        free: FREE.load(Relaxed),
        bytes: BYTES.load(Relaxed),
    }
}

impl Counts {
    pub fn report(self, before: Self) {
        eprintln!(
            " meter=on alloc={} realloc={} free={} bytes={}",
            self.alloc - before.alloc,
            self.realloc - before.realloc,
            self.free - before.free,
            self.bytes - before.bytes
        );
    }
}
