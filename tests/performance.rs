use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingAllocator;
static TRACK: AtomicBool = AtomicBool::new(false);
static BYTES: AtomicUsize = AtomicUsize::new(0);

fn record(size: usize) {
    if TRACK.load(Ordering::Relaxed) {
        BYTES.fetch_add(size, Ordering::Relaxed);
    }
}

// SAFETY: Every allocation is forwarded unchanged to the system allocator.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn single_line_statements_do_not_allocate_a_span_per_character() {
    let source = format!(
        "programa prueba\nvar\nx: numerico\ninicio\n{}x=1\nfin",
        " ".repeat(200_000)
    );
    TRACK.store(true, Ordering::Relaxed);
    let program = potoo_sl_interpreter::parse(&source);
    TRACK.store(false, Ordering::Relaxed);
    assert!(program.is_ok());
    let bytes = BYTES.load(Ordering::Relaxed);
    assert!(bytes < source.len() * 4, "allocated {bytes} bytes");
}
