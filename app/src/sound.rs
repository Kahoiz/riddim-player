//! How Soloist is to make the sound. It only reads this when it starts.

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// Soloist decides until the user has chosen.
    pub normalization: Option<Normalization>,
    /// `None` follows the system.
    pub device: Option<Device>,
    /// No other app can use the device while music plays.
    pub exclusive: bool,
}

/// How loud all songs are made.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Normalization {
    Off,
    Quiet,
    Normal,
    Loud,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    /// Kept, to be shown while the device is not connected.
    pub name: String,
}

impl Sound {
    pub fn arguments(&self) -> Vec<&str> {
        let mut arguments = Vec::new();
        if let Some(normalization) = self.normalization {
            let level = match normalization {
                Normalization::Off => "off",
                Normalization::Quiet => "quiet",
                Normalization::Normal => "normal",
                Normalization::Loud => "loud",
            };
            arguments.extend(["--volume-normalization", level]);
        }
        if let Some(device) = &self.device {
            arguments.extend(["--audio-device", &device.id]);
        }
        if self.exclusive {
            arguments.push("--exclusive");
        }
        arguments
    }
}

/// Those that are connected, under the ids Soloist knows them by.
#[cfg(any(windows, target_os = "macos"))]
pub fn devices() -> Result<Vec<Device>> {
    use anyhow::Context;
    use cpal::traits::{DeviceTrait, HostTrait};

    let outputs = cpal::default_host()
        .output_devices()
        .context("listing the sound devices")?;
    let mut devices = Vec::new();
    for output in outputs {
        // One may be unplugged meanwhile.
        match (output.id(), output.description()) {
            (Ok(id), Ok(description)) => devices.push(Device {
                id: id.id().to_owned(),
                name: description.name().to_owned(),
            }),
            (Err(error), _) | (_, Err(error)) => log::warn!("a sound device: {error}"),
        }
    }
    Ok(devices)
}

/// Only the device of the system can be used here.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn devices() -> Result<Vec<Device>> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soloist_is_only_told_what_was_chosen() {
        assert!(Sound::default().arguments().is_empty());
        let sound = Sound {
            normalization: Some(Normalization::Quiet),
            device: Some(Device {
                id: "{0.0.0}.{a b}".into(),
                name: "Speakers".into(),
            }),
            exclusive: true,
        };
        let arguments = [
            "--volume-normalization",
            "quiet",
            "--audio-device",
            "{0.0.0}.{a b}",
            "--exclusive",
        ];
        assert_eq!(sound.arguments(), arguments);
    }

    #[test]
    fn settings_from_before_there_was_a_choice_are_read() {
        let sound: Sound = serde_json::from_str("{}").unwrap();
        assert_eq!(sound, Sound::default());
    }
}
