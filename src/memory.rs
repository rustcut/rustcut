//! A limit for the memory of the program that is the same on every system: it asks the system for memory through here, and
//! counts only while there is a limit.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};

struct Counted;
#[global_allocator]
static ALL: Counted = Counted;
static COUNTS: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicIsize = AtomicIsize::new(0);
static SAYS: OnceLock<&'static str> = OnceLock::new();

/// While `f` runs the program can take this many bytes more. If it wants to have more it says `why` as an error and ends.
pub fn limited<T>(bytes: usize, why: &'static str, f: impl FnOnce() -> T) -> T {
    SAYS.get_or_init(|| why);
    LEFT.store(bytes as isize, Relaxed);
    COUNTS.store(true, Relaxed);
    let r = f();
    COUNTS.store(false, Relaxed);
    r
}

fn count(old: usize, new: usize) {
    if COUNTS.load(Relaxed) && LEFT.fetch_sub(new as isize - old as isize, Relaxed) < new as isize - old as isize {
        // saying it needs memory too
        COUNTS.store(false, Relaxed);
        eprintln!("error: {}", SAYS.get().unwrap_or(&""));
        std::process::exit(1);
    }
}

// SAFETY: the system does all of it, with exactly what the caller has given. Counting does not unwind.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(0, l.size());
        // SAFETY: as the caller of this has promised
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(0, l.size());
        // SAFETY: as the caller of this has promised
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        count(l.size(), new);
        // SAFETY: as the caller of this has promised
        unsafe { System.realloc(p, l, new) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count(l.size(), 0);
        // SAFETY: as the caller of this has promised
        unsafe { System.dealloc(p, l) }
    }
}
