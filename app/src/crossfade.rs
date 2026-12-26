//! How long a song overlaps the next. Spotify keeps it with the account, where
//! Soloist and Spotify's own apps read it. The messages are those of Spotify's
//! apps, as librespot 0.8 does not know them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use prost::Message;

/// The longest that Spotify offers.
const LONGEST: u8 = 12;
/// Leaves time to flip or swap the record.
const LONG: u8 = 5;
const IS_ON: i32 = 10;
const DURATION_MS: i32 = 11;

/// In seconds, and 0 when it is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossfade(u8);

#[derive(Clone, PartialEq, Message)]
struct ReadRequest {
    /// Spotify refuses to answer without one.
    #[prost(message, repeated, tag = "1")]
    devices: Vec<Device>,
    #[prost(int32, repeated, tag = "4")]
    fields: Vec<i32>,
}

#[derive(Clone, PartialEq, Message)]
struct Device {
    #[prost(message, optional, tag = "1")]
    descriptor: Option<DeviceDescriptor>,
    #[prost(message, optional, tag = "2")]
    capabilities: Option<DeviceCapabilities>,
}

#[derive(Clone, PartialEq, Message)]
struct DeviceDescriptor {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "3")]
    client_id: String,
    #[prost(string, tag = "4")]
    model: String,
}

#[derive(Clone, PartialEq, Message)]
struct DeviceCapabilities {}

#[derive(Clone, PartialEq, Message)]
struct ReadResponse {
    #[prost(message, repeated, tag = "3")]
    of_account: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
struct WriteRequest {
    #[prost(message, repeated, tag = "1")]
    of_account: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
struct Field {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(message, optional, tag = "2")]
    value: Option<Value>,
    #[prost(int64, tag = "3")]
    changed_at_ms: i64,
}

/// Only one of them is there.
#[derive(Clone, PartialEq, Message)]
struct Value {
    #[prost(bool, optional, tag = "2")]
    switch: Option<bool>,
    #[prost(int32, optional, tag = "3")]
    number: Option<i32>,
}

impl Crossfade {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..=LONGEST).map(Self)
    }

    pub fn is_long(self) -> bool {
        self.0 >= LONG
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(self.0.into())
    }

    pub fn name(self) -> String {
        match self.0 {
            0 => "Off".to_owned(),
            seconds => format!("{seconds} s"),
        }
    }

    pub fn request(device_id: &str, client_id: &str) -> Vec<u8> {
        let descriptor = DeviceDescriptor {
            id: device_id.to_owned(),
            name: "Riddim".to_owned(),
            client_id: client_id.to_owned(),
            model: "PC".to_owned(),
        };
        let device = Device {
            descriptor: Some(descriptor),
            capabilities: Some(DeviceCapabilities {}),
        };
        let request = ReadRequest {
            devices: vec![device],
            fields: vec![IS_ON, DURATION_MS],
        };
        request.encode_to_vec()
    }

    pub fn read(answer: &[u8]) -> Result<Self> {
        let answer = ReadResponse::decode(answer).context("reading the crossfade")?;
        let value = |id: i32| {
            let field = answer.of_account.iter().find(|field| field.id == id);
            field.and_then(|field| field.value.as_ref())
        };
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
    pub fn change(self, now: SystemTime) -> Result<Vec<u8>> {
        let changed_at_ms = now.duration_since(UNIX_EPOCH)?.as_millis().try_into()?;
        let field = |id: i32, switch: Option<bool>, number: Option<i32>| Field {
            id,
            value: Some(Value { switch, number }),
            changed_at_ms,
        };
        let mut of_account = vec![field(IS_ON, Some(self.0 > 0), None)];
        if self.0 > 0 {
            let duration = i32::from(self.0) * 1000;
            of_account.push(field(DURATION_MS, None, Some(duration)));
        }
        Ok(WriteRequest { of_account }.encode_to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(switch: Option<bool>, number: Option<i32>) -> Vec<u8> {
        let field = |id, switch, number| Field {
            id,
            value: Some(Value { switch, number }),
            changed_at_ms: 0,
        };
        let mut of_account = Vec::new();
        of_account.extend(switch.map(|switch| field(IS_ON, Some(switch), None)));
        of_account.extend(number.map(|number| field(DURATION_MS, None, Some(number))));
        ReadResponse { of_account }.encode_to_vec()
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
    fn a_change_says_when_and_leaves_the_length_when_off() {
        let now = UNIX_EPOCH + Duration::from_millis(1234);
        let sent = |seconds: u8| {
            let sent = Crossfade(seconds).change(now).unwrap();
            let sent = WriteRequest::decode(sent.as_slice()).unwrap().of_account;
            assert!(sent.iter().all(|field| field.changed_at_ms == 1234));
            let values = sent.into_iter().map(|field| {
                let value = field.value.unwrap();
                (field.id, value.switch, value.number)
            });
            values.collect::<Vec<_>>()
        };
        assert_eq!(sent(0), [(IS_ON, Some(false), None)]);
        assert_eq!(
            sent(7),
            [(IS_ON, Some(true), None), (DURATION_MS, None, Some(7000))]
        );
    }

    #[test]
    fn it_can_be_turned_off_and_up_to_the_longest() {
        let names: Vec<String> = Crossfade::all().map(Crossfade::name).collect();
        assert_eq!(names.len(), 13);
        assert_eq!((names[0].as_str(), names[12].as_str()), ("Off", "12 s"));
    }
}
