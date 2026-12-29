//! The clipboard on Windows: not spoken to yet. Nothing is ever on it, and
//! a copy says it cannot be made.

use std::path::Path;

use anyhow::{Result, bail};

use super::Offer;

pub fn copy(_content: &[u8], _mime_type: &str) -> Result<()> {
    bail!("copying is not supported on Windows yet")
}

pub fn offered_image() -> Result<Option<Offer>> {
    Ok(None)
}

pub fn receive(_kind: &str, _path: &Path) -> Result<u64> {
    bail!("pasting is not supported on Windows yet")
}
