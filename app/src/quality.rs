//! The quality songs are streamed in. Spotify keeps it for each device, where
//! Soloist reads it.

use anyhow::{Context, Result};
use prost::Message;

use crate::playback_settings::{
    DeviceChange, DeviceDescriptor, Field, ReadRequest, ReadResponse, value,
};

const AUDIO_QUALITY: i32 = 1;

/// Numbered as Spotify does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quality {
    Low = 1,
    Normal,
    High,
    VeryHigh,
    Lossless,
    Lossless24Bit,
}

impl Quality {
    pub const ALL: [Self; 6] = [
        Self::Low,
        Self::Normal,
        Self::High,
        Self::VeryHigh,
        Self::Lossless,
        Self::Lossless24Bit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
            Self::VeryHigh => "Very high",
            Self::Lossless => "Lossless",
            Self::Lossless24Bit => "Lossless 24-bit",
        }
    }

    pub fn request(device: DeviceDescriptor) -> Vec<u8> {
        ReadRequest::new(device, &[AUDIO_QUALITY]).encode_to_vec()
    }

    pub fn read(answer: &[u8]) -> Result<Self> {
        let answer = ReadResponse::decode(answer).context("reading the quality")?;
        let of_device = answer.of_devices.first();
        let number = of_device
            .and_then(|device| value(&device.fields, AUDIO_QUALITY))
            .and_then(|value| value.number)
            .context("Spotify did not tell the quality")?;
        let known = Self::ALL.into_iter().find(|&known| known as i32 == number);
        known.with_context(|| format!("Spotify told an unknown quality: {number}"))
    }

    pub fn change(self, device: DeviceDescriptor) -> Vec<u8> {
        let change = DeviceChange {
            descriptor: Some(device),
            fields: vec![Field::number(AUDIO_QUALITY, self as i32)],
        };
        change.encode_to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback_settings::OfDevice;

    fn answer(fields: Vec<Field>) -> Vec<u8> {
        let answer = ReadResponse {
            of_devices: vec![OfDevice { fields }],
            of_account: Vec::new(),
        };
        answer.encode_to_vec()
    }

    #[test]
    fn it_is_read_as_spotify_numbers_it() {
        for (number, expected) in [
            (1, Quality::Low),
            (4, Quality::VeryHigh),
            (6, Quality::Lossless24Bit),
        ] {
            let told = answer(vec![Field::number(AUDIO_QUALITY, number)]);
            assert_eq!(Quality::read(&told).unwrap(), expected);
        }
    }

    #[test]
    fn it_is_read_from_an_answer_that_names_the_device_and_the_time() {
        // As Spotify answered on 27 December 2026, with a shorter device.
        let told = [
            [0x0A, 25, 0x0A, 8, 0x0A, 4, 0x0A, 2, b'i', b'd', 0x12, 0].as_slice(),
            &[0x12, 13, 0x08, 1, 0x12, 2, 0x18, 6],
            &[0x18, 0x8C, 0xE4, 0xC2, 0xC8, 0xAB, 0x34],
        ]
        .concat();
        assert_eq!(Quality::read(&told).unwrap(), Quality::Lossless24Bit);
    }

    #[test]
    fn an_answer_without_a_known_quality_is_refused() {
        for odd in [
            Vec::new(),
            answer(Vec::new()),
            answer(vec![Field::switch(AUDIO_QUALITY, true)]),
            answer(vec![Field::number(AUDIO_QUALITY + 1, 3)]),
            answer(vec![Field::number(AUDIO_QUALITY, 0)]),
            answer(vec![Field::number(AUDIO_QUALITY, 7)]),
            answer(vec![Field::number(AUDIO_QUALITY, -1)]),
            answer(vec![Field::number(AUDIO_QUALITY, i32::MAX)]),
            b"{\"deviceSettings\":[]}".to_vec(),
        ] {
            assert!(Quality::read(&odd).is_err(), "{odd:?}");
        }
    }

    #[test]
    fn a_change_names_the_device_and_leaves_the_time_to_spotify() {
        let device = DeviceDescriptor::new("id", "client");
        let sent = Quality::Normal.change(device);
        let descriptor = [
            [0x0A, 2, b'i', b'd'].as_slice(),
            &[0x12, 6, b'R', b'i', b'd', b'd', b'i', b'm'],
            &[0x1A, 6, b'c', b'l', b'i', b'e', b'n', b't'],
            &[0x22, 2, b'P', b'C'],
        ]
        .concat();
        let expected = [
            [0x0A, descriptor.len() as u8].as_slice(),
            &descriptor,
            // The setting ends with its value: no time follows it.
            &[0x12, 6, 0x08, 1, 0x12, 2, 0x18, 2],
        ]
        .concat();
        assert_eq!(sent, expected);
    }

    #[test]
    fn every_quality_has_a_name_of_its_own() {
        let names: Vec<&str> = Quality::ALL.into_iter().map(Quality::name).collect();
        assert_eq!(names.len(), 6);
        assert!(names.iter().all(|name| !name.is_empty()));
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(unique, names);
    }
}
