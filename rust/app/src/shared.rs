//! Variables that C and Rust both use.

use std::cell::UnsafeCell;

/// A variable that the C side reads and writes without a lock, as it always has.
/// Values are copied in and out, so no reference to one ever exists here.
#[repr(transparent)]
pub struct Shared<T>(UnsafeCell<T>);

// SAFETY: see above. The types are plain numbers, for which the worst case is a
// value that is one update old.
unsafe impl<T: Copy> Sync for Shared<T> {}

impl<T: Copy> Shared<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    pub fn get(&self) -> T {
        // SAFETY: always initialized and aligned.
        unsafe { self.0.get().read_volatile() }
    }

    pub fn set(&self, value: T) {
        // SAFETY: as above.
        unsafe { self.0.get().write_volatile(value) }
    }

    /// For the C side.
    pub fn as_ptr(&self) -> *mut T {
        self.0.get()
    }

    pub fn update(&self, change: impl FnOnce(&mut T)) {
        let mut value = self.get();
        change(&mut value);
        self.set(value);
    }
}
