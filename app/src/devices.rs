//! Where the account can play: this computer, a phone, a speaker.

/// What Spotify tells of a device, as far as it changes its picture. It
/// does not tell a Mac from another computer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Computer,
    /// Or a tablet.
    Phone,
    Speaker,
    /// Or what is plugged into one.
    Television,
    /// A Riddim, on this computer or on another.
    Riddim,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// What Spotify knows it by.
    pub id: String,
    pub name: String,
    pub kind: Kind,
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
