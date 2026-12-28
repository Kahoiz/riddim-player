//! Only one Riddim runs at a time, as two would fight over Soloist. Starting it
//! again asks the one that runs to show its window, which may be hidden in the
//! tray.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    },
    core::w,
};

/// Set for the Riddim that another one starts in its place, which is still
/// there for a moment.
pub const TAKES_OVER: &str = "RIDDIM_TAKES_OVER";
const TRIES_TO_TAKE_OVER: usize = 100;
const BETWEEN_TRIES: Duration = Duration::from_millis(100);

static IS_ASKED_TO_OPEN: AtomicBool = AtomicBool::new(false);

/// The Riddim that runs. It holds the event the others ask it with for as
/// long as it lives.
pub struct First {
    event: usize,
}

/// `None` when another Riddim runs already, which was asked to show itself.
pub fn claim() -> Result<Option<First>> {
    let takes_over = std::env::var_os(TAKES_OVER).is_some();
    let tries = if takes_over { TRIES_TO_TAKE_OVER } else { 1 };
    for _ in 0..tries {
        // SAFETY: the name is a constant, and the handle is closed below or
        // kept for as long as Riddim runs.
        let (event, is_taken) = unsafe {
            let event = CreateEventW(None, false, false, w!("Local\\Riddim.Open"));
            let event = event.context("telling other Riddims that this one runs")?;
            (event, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if !is_taken {
            return Ok(Some(First {
                event: event.0 as usize,
            }));
        }
        // SAFETY: the handle was just made and is used nowhere else.
        unsafe {
            if !takes_over {
                SetEvent(event).context("asking the Riddim that runs to open")?;
            }
            CloseHandle(event).context("letting go of the other Riddim")?;
        }
        if takes_over {
            thread::sleep(BETWEEN_TRIES);
        }
    }
    Ok(None)
}

impl First {
    /// `wake` is called each time another Riddim was started.
    pub fn listen(self, wake: impl Fn() + Send + 'static) {
        thread::spawn(move || {
            loop {
                // SAFETY: the event is never closed while Riddim runs.
                let waited = unsafe { WaitForSingleObject(HANDLE(self.event as _), INFINITE) };
                if waited != WAIT_OBJECT_0 {
                    // Waiting again would fail again, at once and for ever.
                    log::warn!("no longer hearing other Riddims: {waited:?}");
                    return;
                }
                IS_ASKED_TO_OPEN.store(true, Ordering::Relaxed);
                wake();
            }
        });
    }
}

/// Whether another Riddim was started since this was last asked.
pub fn is_asked_to_open() -> bool {
    IS_ASKED_TO_OPEN.swap(false, Ordering::Relaxed)
}
