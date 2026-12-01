//! Events from the server that the tray turns into notifications.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone)]
pub enum Event {
    FileReceived(PathBuf),
    ClipboardReceived { chars: usize },
}

static QUEUE: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Called by the tray once: `wake` must make the UI thread call [`drain`] soon.
pub fn set_listener(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

pub fn emit(event: Event) {
    let Some(wake) = WAKE.get() else { return }; // headless: nobody listens
    QUEUE.lock().unwrap().push(event);
    wake();
}

pub fn drain() -> Vec<Event> {
    std::mem::take(&mut *QUEUE.lock().unwrap())
}
