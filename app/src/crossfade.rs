//! How long a song overlaps the next. Spotify keeps it with the account, where
//! Soloist and Spotify's own apps read it.

use anyhow::{Context, Result};
use prost::Message;

use crate::playback_settings::{
    AccountChange, DeviceDescriptor, Field, ReadRequest, ReadResponse, value,
};

/// The longest that Spotify offers.
const LONGEST: u8 = 12;
/// Leaves time to flip or swap the record.
const LONG: u8 = 5;
const IS_ON: i32 = 10;
const DURATION_MS: i32 = 11;

/// In seconds, and 0 when it is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossfade(u8);

impl Crossfade {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..=LONGEST).map(Self)
    }

    pub fn is_long(self) -> bool {
        self.0 >= LONG
    }

    #[cfg(test)]
    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(self.0.into())
    }

    pub fn name(self) -> String {
        match self.0 {
            0 => "Off".to_owned(),
            seconds => format!("{seconds} s"),
        }
    }

    pub fn request(device_id: &str, client_id: &str) -> Vec<u8> {
        let device = DeviceDescriptor::new(device_id, client_id);
        ReadRequest::new(device, &[IS_ON, DURATION_MS]).encode_to_vec()
    }

    pub fn read(answer: &[u8]) -> Result<Self> {
        let answer = ReadResponse::decode(answer).context("reading the crossfade")?;
        let value = |id: i32| value(&answer.of_account, id);
        let is_on = value(IS_ON).and_then(|value| value.switch);
        if !is_on.context("Spotify did not tell whether songs overlap")? {
            return Ok(Self(0));
        }
        let duration = value(DURATION_MS).and_then(|value| value.number);
        let duration = duration.context("Spotify did not tell how long songs overlap")?;
        let seconds = (f64::from(duration) / 1000.0).round();
        Ok(Self(seconds.clamp(0.0, f64::from(LONGEST)) as u8))
    }

    /// When it is turned off, Spotify keeps how long it was.
    pub fn change(self) -> Vec<u8> {
        let mut of_account = vec![Field::switch(IS_ON, self.0 > 0)];
        if self.0 > 0 {
            let duration = i32::from(self.0) * 1000;
            of_account.push(Field::number(DURATION_MS, duration));
        }
        AccountChange { of_account }.encode_to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(switch: Option<bool>, number: Option<i32>) -> Vec<u8> {
        let mut of_account = Vec::new();
        of_account.extend(switch.map(|switch| Field::switch(IS_ON, switch)));
        of_account.extend(number.map(|number| Field::number(DURATION_MS, number)));
        let answer = ReadResponse {
            of_devices: Vec::new(),
            of_account,
        };
        answer.encode_to_vec()
    }

    #[test]
    fn it_is_read_in_seconds() {
        for (is_on, duration, expected) in [
            (true, 5000, 5),
            (true, 5600, 6),
            (true, 0, 0),
            (true, -1000, 0),
            (true, 12_000, 12),
            (true, i32::MAX, 12),
            (false, 5000, 0),
        ] {
            let read = Crossfade::read(&answer(Some(is_on), Some(duration))).unwrap();
            assert_eq!(read, Crossfade(expected), "{is_on} {duration}");
        }
        assert_eq!(
            Crossfade::read(&answer(Some(false), None)).unwrap(),
            Crossfade(0)
        );
    }

    #[test]
    fn it_is_read_from_an_answer_that_says_when_it_was_changed() {
        // As Spotify answered on 27 December 2026, without the device.
        let stamp = [0x18, 0x99, 0xFC, 0xAC, 0xC8, 0xAB, 0x34];
        let answer = [
            [0x1A, 13, 0x08, 10, 0x12, 2, 0x10, 1].as_slice(),
            &stamp,
            &[0x1A, 14, 0x08, 11, 0x12, 3, 0x18, 0x88, 0x27],
            &stamp,
        ]
        .concat();
        assert_eq!(Crossfade::read(&answer).unwrap(), Crossfade(5));
    }

    #[test]
    fn an_answer_without_it_is_not_taken_for_off() {
        for odd in [
            answer(None, None),
            answer(None, Some(5000)),
            answer(Some(true), None),
            b"{\"userSettings\":[]}".to_vec(),
        ] {
            assert!(Crossfade::read(&odd).is_err());
        }
    }

    #[test]
    fn a_change_leaves_the_time_to_spotify_and_the_length_when_off() {
        assert_eq!(Crossfade(0).change(), [0x0A, 6, 0x08, 10, 0x12, 2, 0x10, 0]);
        // Each setting ends with its value: no time follows it.
        assert_eq!(
            Crossfade(7).change(),
            [
                [0x0A, 6, 0x08, 10, 0x12, 2, 0x10, 1].as_slice(),
                &[0x0A, 7, 0x08, 11, 0x12, 3, 0x18, 0xD8, 0x36],
            ]
            .concat()
        );
    }

    #[test]
    fn it_can_be_turned_off_and_up_to_the_longest() {
        let names: Vec<String> = Crossfade::all().map(Crossfade::name).collect();
        assert_eq!(names.len(), 13);
        assert_eq!((names[0].as_str(), names[12].as_str()), ("Off", "12 s"));
    }
}
