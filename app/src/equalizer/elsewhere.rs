//! There is none on Linux.

use std::sync::Arc;

use anyhow::Result;

use crate::{process_group::ProcessGroup, sound::Sound, tone::Tone};

pub fn is_offered() -> bool {
    false
}

pub struct Equalizer;

impl Equalizer {
    pub fn start(_: u32, _: Arc<ProcessGroup>, _: &Sound, _: Tone) -> Result<Self> {
        Ok(Self)
    }

    pub fn set(&self, _: Tone) {}

    pub fn hears_nothing(&self) -> bool {
        false
    }
}
