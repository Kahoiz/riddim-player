//! Where the account can play: this computer, a phone, a speaker.

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// What Spotify knows it by.
    pub id: String,
    pub name: String,
    /// The one that plays, or would go on playing.
    pub plays: bool,
    /// Riddim's own player on this computer.
    pub is_this: bool,
}

/// What is known of the devices since they were last asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Listed {
    Awaited,
    Failed,
    Known(Vec<Device>),
}

impl Device {
    pub fn shown_name(&self) -> &str {
        if self.is_this {
            "This computer"
        } else {
            &self.name
        }
    }
}
