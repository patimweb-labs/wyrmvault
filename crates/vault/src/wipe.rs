//! Overwrites all memory that is given back, no matter who used it. Libraries
//! and the window keep copies of text in places nobody can list.
use std::alloc::{GlobalAlloc, Layout, System};

pub struct Wiping;
// Everything goes to the system's allocator. Growing uses the default of the
// trait, which gets a new block, copies, and gives the old one back through here.
unsafe impl GlobalAlloc for Wiping {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe {
            std::ptr::write_bytes(p, 0, l.size());
            // Or the compiler would see that nobody reads it any more.
            std::hint::black_box(p);
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
            System.dealloc(p, l)
        }
    }
}
