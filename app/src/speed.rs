//! How fast podcasts play. Spotify keeps one speed for the whole account, in
//! the service that keeps the crossfade and the quality, and Soloist follows
//! it for episodes only. Its messages are those of Spotify's apps.

use anyhow::{Context as _, Result};
use prost::Message;

pub const NORMAL: f32 = 1.0;
pub const CHOICES: [f32; 9] = [0.5, 0.75, NORMAL, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// What the speed is kept under, as it belongs to no one show.
const EVERYTHING: &str = "GLOBAL";
const SPEED: i32 = 3;
/// More than Spotify keeps.
const ALL: u32 = 500;

#[derive(Clone, PartialEq, Message)]
struct Change {
    #[prost(string, tag = "1")]
    content: String,
    #[prost(message, repeated, tag = "2")]
    fields: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
struct Field {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(message, optional, tag = "2")]
    value: Option<Value>,
}

#[derive(Clone, PartialEq, Message)]
struct Value {
    #[prost(float, optional, tag = "4")]
    fraction: Option<f32>,
}

#[derive(Clone, PartialEq, Message)]
struct StoredRequest {
    #[prost(uint32, tag = "1")]
    limit: u32,
}

/// What is stored for the content at the same place in the other list.
#[derive(Clone, PartialEq, Message)]
struct Stored {
    #[prost(string, repeated, tag = "1")]
    content: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    fields: Vec<Fields>,
}

#[derive(Clone, PartialEq, Message)]
struct Fields {
    #[prost(int32, repeated, tag = "1")]
    ids: Vec<i32>,
    #[prost(message, repeated, tag = "2")]
    values: Vec<Value>,
}

/// "1.5×"
pub fn name(speed: f32) -> String {
    format!("{speed}×")
}

pub fn request() -> Vec<u8> {
    StoredRequest { limit: ALL }.encode_to_vec()
}

/// Normal for an account that never chose one.
pub fn read(answer: &[u8]) -> Result<f32> {
    let stored = Stored::decode(answer).context("reading the speed")?;
    let of_everything = stored.content.iter().zip(&stored.fields);
    let speed = of_everything
        .filter(|(content, _)| *content == EVERYTHING)
        .flat_map(|(_, fields)| fields.ids.iter().zip(&fields.values))
        .find(|(id, _)| **id == SPEED)
        .and_then(|(_, value)| value.fraction)
        .filter(|speed| speed.is_finite() && *speed > 0.0);
    Ok(speed.unwrap_or(NORMAL))
}

pub fn change(speed: f32) -> Vec<u8> {
    let value = Value {
        fraction: Some(speed),
    };
    let field = Field {
        id: SPEED,
        value: Some(value),
    };
    Change {
        content: EVERYTHING.to_owned(),
        fields: vec![field],
    }
    .encode_to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(content: &str, id: i32, fraction: Option<f32>) -> Vec<u8> {
        Stored {
            content: vec!["spotify:track:a".to_owned(), content.to_owned()],
            fields: vec![
                Fields {
                    ids: vec![4, 5],
                    values: vec![Value { fraction: None }, Value { fraction: None }],
                },
                Fields {
                    ids: vec![id],
                    values: vec![Value { fraction }],
                },
            ],
        }
        .encode_to_vec()
    }

    #[test]
    fn the_speed_of_the_account_is_read() {
        assert_eq!(read(&stored(EVERYTHING, SPEED, Some(1.5))).unwrap(), 1.5);
    }

    #[test]
    fn it_is_normal_unless_a_speed_that_can_be_played_is_stored() {
        assert_eq!(read(&[]).unwrap(), NORMAL);
        assert_eq!(
            read(&stored("spotify:show:a", SPEED, Some(2.0))).unwrap(),
            NORMAL
        );
        assert_eq!(read(&stored(EVERYTHING, 4, Some(2.0))).unwrap(), NORMAL);
        for unplayable in [
            None,
            Some(0.0),
            Some(-1.0),
            Some(f32::NAN),
            Some(f32::INFINITY),
        ] {
            assert_eq!(
                read(&stored(EVERYTHING, SPEED, unplayable)).unwrap(),
                NORMAL
            );
        }
        assert!(read(&[0xff, 0xff, 0xff]).is_err(), "not an answer");
    }

    #[test]
    fn a_change_names_the_speed_for_everything() {
        let change = Change::decode(change(1.25).as_slice()).unwrap();
        assert_eq!(change.content, EVERYTHING);
        assert_eq!(change.fields.len(), 1);
        assert_eq!(change.fields[0].id, SPEED);
        assert_eq!(change.fields[0].value.clone().unwrap().fraction, Some(1.25));
    }

    #[test]
    fn speeds_are_named_without_needless_digits() {
        let names: Vec<String> = CHOICES.iter().map(|speed| name(*speed)).collect();
        assert_eq!(names[..4], ["0.5×", "0.75×", "1×", "1.25×"]);
    }
}
