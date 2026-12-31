//! Systems that can't be recorded yet.

use crate::{Shot, Source, Target};

const NOT_HERE: &str = "SCORMCraft can only record the screen on a Mac for now.";

pub fn allowed() -> bool {
    false
}

pub fn ask() -> bool {
    false
}

pub fn sources() -> Result<Vec<Source>, String> {
    Err(NOT_HERE.into())
}

pub struct Recording(());

impl Recording {
    pub fn start(_: Target) -> Result<Self, String> {
        Err(NOT_HERE.into())
    }

    pub fn clicks(&self) -> usize {
        0
    }

    pub fn ended(&self) -> bool {
        true
    }

    pub fn stop(self, _: bool) -> Result<Vec<Shot>, String> {
        Err(NOT_HERE.into())
    }
}
