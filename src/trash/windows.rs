//! The desktop's trash on Windows: the Recycle Bin, through the shell's
//! `IFileOperation`, which moves a file into the bin of the volume it is on
//! and says where it went. A file put there shows up in the Recycle Bin
//! beside everything else, and its Restore works on it as on anything else
//! thrown away.
//!
//! Taking it back out is a rename from where it went to where it came from,
//! refusing to replace anything, as on Linux.
//!
//! Not every volume has a bin — a share on another machine has none — and
//! asked to recycle a file there, the shell deletes it outright. So the
//! operation is watched, and stopped before it does: a file that could not
//! be brought back is not thrown away.
//!
//! A trash can also be a directory laid out as the freedesktop specification
//! lays one out, which is what the tests put files in, so that no test ever
//! touches the user's own.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result, anyhow, bail};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, implement};

use super::{Refused, freedesktop};
use crate::com::Apartment;
use crate::no_replace::rename_no_replace;

/// Where files thrown away go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trash {
    /// The Recycle Bin.
    Bin,
    /// A directory laid out as a freedesktop trash, for the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    Directory(freedesktop::Trash),
}

/// One file in a trash, as it was put there: enough to take it out again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Where it came from, absolute: where a restore puts it back.
    pub original: PathBuf,
    held: Held,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    /// Where the Recycle Bin put it.
    Bin(PathBuf),
    Directory(freedesktop::Entry),
}

impl Trash {
    /// The Recycle Bin, which is always there to move things to.
    pub fn detect() -> Option<Self> {
        Some(Self::Bin)
    }

    /// A trash whose home directory is `home`, for the tests.
    #[cfg(test)]
    pub fn under(home: PathBuf) -> Self {
        Self::Directory(freedesktop::Trash::under(home))
    }

    /// Moves the file at `path` into the trash, and says exactly where it
    /// went.
    pub fn put(&self, path: &Path) -> Result<Entry> {
        match self {
            Self::Directory(trash) => {
                let entry = trash.put(path)?;
                Ok(Entry {
                    original: entry.original.clone(),
                    held: Held::Directory(entry),
                })
            }
            Self::Bin => {
                let original = std::path::absolute(path)
                    .with_context(|| format!("locating {}", crate::shown_path(path)))?;
                // The file has to be there to be thrown away; asked up front
                // so that the answer is the plain one rather than the
                // shell's.
                fs::symlink_metadata(&original)
                    .with_context(|| format!("reading {}", crate::shown_path(&original)))?;
                let held = recycle(&original).with_context(|| {
                    format!("moving {} to the Recycle Bin", crate::shown_path(&original))
                })?;
                Ok(Entry {
                    original,
                    held: Held::Bin(held),
                })
            }
        }
    }
}

/// Moves the file at `path` into the Recycle Bin, and says where in it the
/// file is.
fn recycle(path: &Path) -> Result<PathBuf> {
    let _com = Apartment::enter();
    let went = Rc::new(Went::default());
    // SAFETY: calls on objects held here, the name outliving its call.
    let done = unsafe {
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        operation.SetOperationFlags(FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let sink: IFileOperationProgressSink = Sink(Rc::clone(&went)).into();
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations()
    };
    if went.no_bin.get() {
        bail!("there is no Recycle Bin where it is");
    }
    if let Some(refused) = went.refused.get() {
        refused.ok()?;
    }
    done?;
    went.to
        .take()
        .context("the Recycle Bin did not say where the file went")
}

/// What became of the file.
#[derive(Default)]
struct Went {
    /// The shell was about to delete it outright, and was stopped.
    no_bin: Cell<bool>,
    /// What the shell said against moving it.
    refused: Cell<Option<HRESULT>>,
    /// Where it is now.
    to: RefCell<Option<PathBuf>>,
}

/// What the shell tells as it goes. Only the two moments on either side of
/// the deletion mean anything here.
#[implement(IFileOperationProgressSink)]
struct Sink(Rc<Went>);

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.no_bin.set(true);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        said: HRESULT,
        now: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        if said.is_err() {
            self.0.refused.set(Some(said));
        } else if let Some(item) = now.as_ref() {
            // SAFETY: the name is the shell's, ended with a zero, read
            // before it is given back and given back once.
            unsafe {
                let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = PathBuf::from(HSTRING::from_wide(name.as_wide()).to_os_string());
                CoTaskMemFree(Some(name.as_ptr().cast()));
                self.0.to.replace(Some(path));
            }
        }
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Takes `entry` back out of its trash, to exactly where it came from,
/// refusing to replace anything that has arrived there since.
pub fn restore(entry: &Entry) -> Result<(), Refused> {
    let held = match &entry.held {
        Held::Directory(entry) => return freedesktop::restore(entry),
        Held::Bin(held) => held,
    };
    match fs::symlink_metadata(held) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(Refused::Gone),
        Err(error) => {
            return Err(Refused::Failed(anyhow!(error).context(format!(
                "looking in the Recycle Bin for {}",
                crate::shown_path(&entry.original)
            ))));
        }
    }
    if let Some(parent) = entry.original.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        return Err(Refused::Failed(
            anyhow!(error).context(format!("making {}", crate::shown_path(parent))),
        ));
    }
    match rename_no_replace(held, &entry.original) {
        Ok(()) => {
            // Best effort: the bin lists by the record, and passes over one
            // whose file is gone.
            if let Some(record) = record_of(held) {
                let _ = fs::remove_file(record);
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(Refused::Taken),
        // A file on another volume went to that volume's own bin, so the
        // way back is a rename too; anything else is reported as it is.
        Err(error) => Err(Refused::Failed(anyhow!(error).context(format!(
            "moving {} back to {}",
            held.display(),
            crate::shown_path(&entry.original)
        )))),
    }
}

/// Where the bin wrote down what the file it holds at `held` was called: a
/// file `$RXXXXXX.png` has a `$IXXXXXX.png` beside it. `None` for a name not
/// of that shape, which is then left alone.
fn record_of(held: &Path) -> Option<PathBuf> {
    let rest = held.file_name()?.to_str()?.strip_prefix("$R")?;
    Some(held.with_file_name(format!("$I{rest}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_the_bin_has_its_record_beside_it() {
        assert_eq!(
            record_of(Path::new(r"C:\$Recycle.Bin\S-1\$RAB12CD.png")),
            Some(PathBuf::from(r"C:\$Recycle.Bin\S-1\$IAB12CD.png"))
        );
        assert_eq!(record_of(Path::new(r"C:\photos\a.png")), None);
    }
}
