//! The desktop's trash on Windows: the Recycle Bin, not spoken to yet. There
//! is no trash to move anything to, which the program says when asked.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::Refused;

/// Where files thrown away go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trash;

/// One file in a trash, as it was put there: enough to take it out again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Where it came from, absolute: where a restore puts it back.
    pub original: PathBuf,
}

impl Trash {
    pub fn detect() -> Option<Self> {
        None
    }

    /// A trash whose home directory is `home`, for the tests.
    #[cfg(test)]
    pub fn under(_home: PathBuf) -> Self {
        Self
    }

    pub fn put(&self, _path: &Path) -> Result<Entry> {
        bail!("the Recycle Bin is not supported on Windows yet")
    }
}

pub fn restore(_entry: &Entry) -> Result<(), Refused> {
    Err(Refused::Gone)
}
