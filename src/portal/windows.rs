//! The file dialog on Windows: not put up yet. Asking for one says so.

use std::path::PathBuf;

use anyhow::anyhow;

use super::{Deliver, Pick, Picked};

pub fn choose_on_thread(
    _pick: Pick,
    _folder: Option<PathBuf>,
    _subfolders: bool,
    deliver: Deliver,
) {
    deliver(Picked {
        outcome: Err(anyhow!("the file dialog is not supported on Windows yet")),
        subfolders: None,
    });
}
