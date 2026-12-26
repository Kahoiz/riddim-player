//! Starting takes far more memory than playing does: pictures are decoded, and
//! the graphics driver prepares what it needs. Windows leaves all of it with the
//! app until other programs run short.

use std::{io, thread, time::Duration};

use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

/// By then the first page and its covers are there.
const STARTED_AFTER: Duration = Duration::from_secs(10);
/// Tells Windows to take back all it can. What is still in use returns at once.
const AS_LITTLE_AS_POSSIBLE: usize = usize::MAX;

pub fn give_back_after_start() {
    thread::spawn(|| {
        thread::sleep(STARTED_AFTER);
        // SAFETY: the handle of the current process is always valid.
        let is_done = unsafe {
            SetProcessWorkingSetSize(
                GetCurrentProcess(),
                AS_LITTLE_AS_POSSIBLE,
                AS_LITTLE_AS_POSSIBLE,
            )
        };
        if is_done == 0 {
            log::warn!("giving back memory: {}", io::Error::last_os_error());
        }
    });
}
