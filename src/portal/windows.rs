//! The desktop's own file dialog on Windows: `IFileOpenDialog`, the dialog
//! every Windows program opens files with, its sidebar and recent places
//! included.
//!
//! It runs on a thread of its own, as on Linux, and hands its answer back
//! through the event loop, so the picture behind it goes on being drawn. The
//! window owns it all the same: it stays in front, and the window takes no
//! press until it is answered, which is how a dialog behaves here.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS,
    FileOpenDialog, IFileDialogCustomize, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface as _, PCWSTR, w};

use super::{Deliver, Pick, Picked};
use crate::com::Apartment;

/// The number the folder dialog's box for subfolders is known to it by.
const SUBFOLDERS_BOX: u32 = 1;

/// Puts up the dialog on a thread of its own and hands the answer to
/// `deliver`: what the user chose, or `None` for a dialog dismissed without
/// choosing. Not joined: a dialog left up is up for as long as the user
/// leaves it, and the window has nothing to wait on it for.
///
/// `folder` is where the dialog starts, where there is somewhere to start,
/// and `subfolders` how a folder dialog's box for subfolders is put up.
pub fn choose_on_thread(pick: Pick, folder: Option<PathBuf>, subfolders: bool, deliver: Deliver) {
    // The window's handle, as a number, which a thread can be handed. Asked
    // here since each thread has an active window of its own.
    // SAFETY: a call that takes nothing and reads no memory.
    let window = unsafe { GetActiveWindow() }.0 as usize;
    std::thread::Builder::new()
        .name("file dialog".into())
        .spawn(move || {
            let (outcome, ticked) = match choose(window, pick, folder.as_deref(), subfolders) {
                Ok((chosen, ticked)) => (Ok(chosen), ticked),
                Err(error) => (Err(error), None),
            };
            deliver(Picked {
                outcome,
                subfolders: ticked,
            });
        })
        .expect("a thread can be spawned");
}

/// The dialog, run; and for a folder, how its box for subfolders was left.
fn choose(
    window: usize,
    pick: Pick,
    folder: Option<&Path>,
    subfolders: bool,
) -> Result<(Option<Vec<PathBuf>>, Option<bool>)> {
    let _com = Apartment::enter();
    let files = pick == Pick::Files;
    // SAFETY: calls on objects held here, each string and each structure
    // outliving the call it is handed to.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .context("asking Windows for its file dialog")?;
        dialog.SetTitle(&HSTRING::from(pick.title()))?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FORCEFILESYSTEM
                // The dialog otherwise leaves the program in the directory
                // it was last looking at.
                | FOS_NOCHANGEDIR
                | match files {
                    true => FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST,
                    false => FOS_PICKFOLDERS,
                },
        )?;
        if files {
            // The formats this program reads, and everything, for a file
            // named without its extension, which the decoders sniff for what
            // it holds.
            let images = HSTRING::from(patterns());
            dialog.SetFileTypes(&[
                COMDLG_FILTERSPEC {
                    pszName: w!("Images"),
                    pszSpec: PCWSTR(images.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: w!("All files"),
                    pszSpec: w!("*.*"),
                },
            ])?;
        }
        // Best effort: a folder the shell will not name is no reason to
        // have no dialog.
        if let Some(folder) = folder
            && let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder), None)
        {
            let _ = dialog.SetFolder(&item);
        }
        let customize = match files {
            true => None,
            false => {
                let customize: IFileDialogCustomize = dialog.cast()?;
                customize.AddCheckButton(
                    SUBFOLDERS_BOX,
                    &HSTRING::from(super::SUBFOLDERS),
                    subfolders,
                )?;
                Some(customize)
            }
        };
        match dialog.Show(Some(HWND(window as *mut _))) {
            Ok(()) => {}
            // How the box was left is said only for a folder chosen: a
            // dialog dismissed says nothing of it, and leaves it as it was.
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok((None, None)),
            Err(error) => return Err(error).context("the file dialog failed"),
        }
        let ticked = customize
            .map(|customize| customize.GetCheckButtonState(SUBFOLDERS_BOX))
            .transpose()?
            .map(|state| state.as_bool());
        let chosen = dialog.GetResults()?;
        let paths = (0..chosen.GetCount()?)
            .map(|index| path_of(&chosen.GetItemAt(index)?))
            .collect::<Result<Vec<_>>>()?;
        Ok(((!paths.is_empty()).then_some(paths), ticked))
    }
}

/// Where in the filesystem `item` is.
fn path_of(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: the name is the shell's, ended with a zero, read before it is
    // given back and given back once.
    unsafe {
        let name = item
            .GetDisplayName(SIGDN_FILESYSPATH)
            .context("something chosen that is not a file")?;
        let path = PathBuf::from(HSTRING::from_wide(name.as_wide()).to_os_string());
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(path)
    }
}

/// The formats this program reads as the dialog spells a filter: one pattern
/// per extension, whose case it does not mind.
fn patterns() -> String {
    crate::image::decode::supported_extensions()
        .iter()
        .map(|extension| format!("*.{extension}"))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_is_a_pattern_to_an_extension() {
        let patterns = patterns();
        assert!(patterns.split(';').any(|pattern| pattern == "*.png"));
        assert!(
            patterns
                .split(';')
                .all(|pattern| pattern.starts_with("*.") && !pattern.contains(' '))
        );
    }
}
