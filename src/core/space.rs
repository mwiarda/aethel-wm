use smithay::desktop::{Space, Window};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub struct CanvasSpace {
    pub inner: Arc<Mutex<Space<Window>>>,
}

impl CanvasSpace {
    pub fn new() -> Self {
        Self {
            // Fix: Wrap the default Space in Arc and Mutex
            inner: Arc::new(Mutex::new(Space::default())),
        }
    }

    // Fix: Return a MutexGuard instead of a direct reference. 
    // This allows the caller to use the space while holding the lock.
    pub fn inner(&self) -> MutexGuard<'_, Space<Window>> {
        self.inner.lock().expect("Space mutex was poisoned")
    }

    // Fix: Guard handles both shared and mutable access in this context.
    pub fn inner_mut(&self) -> MutexGuard<'_, Space<Window>> {
        self.inner.lock().expect("Space mutex was poisoned")
    }
}