//! COM, the way into the Windows shell: the file dialog, the Recycle Bin and
//! the list of programs that open a file are all objects asked for through
//! it.
//!
//! A thread has to enter it before it asks for anything, and the shell's
//! objects want the kind of entry a thread with windows makes, a
//! single-threaded apartment. The event loop's thread has made it already,
//! winit having done so for drag and drop; any other has not. Entering twice
//! is counted rather than refused, so whatever needs COM enters and need not
//! know which thread it is on.

use std::marker::PhantomData;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

/// This thread's place in COM, held for as long as this is.
pub struct Apartment {
    entered: bool,
    /// It is left by the thread that entered.
    _here: PhantomData<*const ()>,
}

impl Apartment {
    pub fn enter() -> Self {
        // SAFETY: balanced by the call in `drop`, on this same thread. A
        // thread already in an apartment of the other kind is refused and
        // is left in that one, which answers more slowly and answers.
        let entered =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            entered: entered.is_ok(),
            _here: PhantomData,
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.entered {
            // SAFETY: the entry this balances was made on this thread.
            unsafe { CoUninitialize() };
        }
    }
}
