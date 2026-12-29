//! The other programs that open a file on Windows: not asked after yet, so
//! none is offered.

use std::path::Path;

use anyhow::{Result, bail};

/// A program that opens images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opener {
    pub name: String,
}

pub fn for_file(_path: &Path) -> Vec<Opener> {
    Vec::new()
}

pub fn open(opener: &Opener, _path: &Path) -> Result<()> {
    bail!("starting {} is not supported on Windows yet", opener.name)
}

pub fn edit(_path: &Path) -> Result<()> {
    bail!("opening an editor is not supported on Windows yet")
}

pub fn browse(_url: &str) -> Result<()> {
    bail!("opening a browser is not supported on Windows yet")
}
