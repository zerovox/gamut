//! The desktop's faces on Windows: not asked for yet, which leaves them to
//! fontdb's reading of the font directory.

use super::{Face, Want};

pub(super) struct Desktop;

impl Desktop {
    pub(super) fn new() -> Self {
        Self
    }

    pub(super) fn find(&self, _want: Want) -> Option<Face> {
        None
    }
}
