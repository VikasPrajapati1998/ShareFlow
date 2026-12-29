//! Keeps the computer from going to sleep on its own during a transfer.

/// While this exists, an idle computer stays awake. The screen may still turn off, and the
/// user can still send the computer to sleep. Only implemented on Windows.
pub struct StayAwake {
    /// Dropping it ends the thread that made the request.
    #[cfg(windows)]
    _release: std::sync::mpsc::Sender<()>,
}

impl StayAwake {
    /// Asks the system to stay awake.
    #[cfg(windows)]
    pub fn new() -> Self {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

        let (release, released) = std::sync::mpsc::channel::<()>();
        // The request belongs to the thread that makes it, and async tasks change threads.
        std::thread::spawn(move || {
            // SAFETY: the function takes only flags.
            let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            if previous.0 == 0 {
                tracing::warn!("the computer could not be kept awake");
            }
            // Returns with an error once the sender is dropped, which is the signal to stop.
            let _ = released.recv();
            // SAFETY: as above.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        });
        Self { _release: release }
    }

    /// Does nothing on this system.
    #[cfg(not(windows))]
    pub fn new() -> Self {
        Self {}
    }
}
