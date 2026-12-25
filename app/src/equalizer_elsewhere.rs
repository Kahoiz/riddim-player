//! Only Windows has an equalizer so far.

use std::sync::Arc;

use anyhow::Result;

use crate::{process_group::ProcessGroup, sound::Sound, tone::Tone};

pub struct Equalizer;

impl Equalizer {
    pub fn start(_: u32, _: Arc<ProcessGroup>, _: &Sound, _: Tone) -> Result<Self> {
        Ok(Self)
    }

    pub fn set(&self, _: Tone) {}
}
