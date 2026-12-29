//! The console a Windows program is started with.
//!
//! This is a program of the command line as well as one with a window: it has
//! a `--help` to print, and says on standard error what the window has no
//! room for. Windows makes a program one or the other. One marked as having a
//! window gets no terminal to write to, and a shell does not wait for it; one
//! marked as a console's is opened a console of its own when it is started
//! from the desktop. It is marked a console's, and the manifest `build.rs`
//! gives it asks for none to be opened, which Windows 11 honors from 24H2.
//! An older Windows opens one all the same, and it is closed from here.

use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};

/// Closes the console this program was started with where nothing else is in
/// it: one a shell is in is the terminal the program was typed at.
pub fn close_own() {
    let mut processes = [0; 2];
    // SAFETY: the list is as long as the call is told, being a slice, and
    // letting go of a console leaves the standard streams with nothing to
    // write to, which the standard library takes for a success.
    unsafe {
        if GetConsoleProcessList(&mut processes) == 1 {
            let _ = FreeConsole();
        }
    }
}
