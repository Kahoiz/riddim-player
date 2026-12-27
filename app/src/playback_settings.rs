//! The messages of the service where Spotify keeps the settings of an account
//! and of its devices. They are those of Spotify's apps, as librespot 0.8 does
//! not know them.

use prost::Message;

#[derive(Clone, PartialEq, Message)]
pub struct ReadRequest {
    /// Spotify refuses to answer without one.
    #[prost(message, repeated, tag = "1")]
    pub devices: Vec<Device>,
    #[prost(int32, repeated, tag = "4")]
    pub fields: Vec<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Device {
    #[prost(message, optional, tag = "1")]
    pub descriptor: Option<DeviceDescriptor>,
    #[prost(message, optional, tag = "2")]
    pub capabilities: Option<DeviceCapabilities>,
}

#[derive(Clone, PartialEq, Message)]
pub struct DeviceDescriptor {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(string, tag = "3")]
    pub client_id: String,
    #[prost(string, tag = "4")]
    pub model: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct DeviceCapabilities {}

#[derive(Clone, PartialEq, Message)]
pub struct ReadResponse {
    /// One for each device that was asked about.
    #[prost(message, repeated, tag = "1")]
    pub of_devices: Vec<OfDevice>,
    #[prost(message, repeated, tag = "3")]
    pub of_account: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
pub struct OfDevice {
    #[prost(message, repeated, tag = "2")]
    pub fields: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
pub struct AccountChange {
    #[prost(message, repeated, tag = "1")]
    pub of_account: Vec<Field>,
}

#[derive(Clone, PartialEq, Message)]
pub struct DeviceChange {
    #[prost(message, optional, tag = "1")]
    pub descriptor: Option<DeviceDescriptor>,
    #[prost(message, repeated, tag = "2")]
    pub fields: Vec<Field>,
}

/// Without the time of the change, which Spotify then sets itself: it refuses
/// one that is ahead of its own clock, as that of a computer can be.
#[derive(Clone, PartialEq, Message)]
pub struct Field {
    #[prost(int32, tag = "1")]
    pub id: i32,
    #[prost(message, optional, tag = "2")]
    pub value: Option<Value>,
}

/// Only one of them is there.
#[derive(Clone, PartialEq, Message)]
pub struct Value {
    #[prost(bool, optional, tag = "2")]
    pub switch: Option<bool>,
    #[prost(int32, optional, tag = "3")]
    pub number: Option<i32>,
}

impl DeviceDescriptor {
    pub fn new(id: &str, client_id: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: "Riddim".to_owned(),
            client_id: client_id.to_owned(),
            model: "PC".to_owned(),
        }
    }
}

impl ReadRequest {
    pub fn new(device: DeviceDescriptor, fields: &[i32]) -> Self {
        let device = Device {
            descriptor: Some(device),
            capabilities: Some(DeviceCapabilities {}),
        };
        Self {
            devices: vec![device],
            fields: fields.to_vec(),
        }
    }
}

impl Field {
    pub fn switch(id: i32, is_on: bool) -> Self {
        let value = Value {
            switch: Some(is_on),
            number: None,
        };
        Self {
            id,
            value: Some(value),
        }
    }

    pub fn number(id: i32, number: i32) -> Self {
        let value = Value {
            switch: None,
            number: Some(number),
        };
        Self {
            id,
            value: Some(value),
        }
    }
}

/// The value of the setting `id` among `fields`.
pub fn value(fields: &[Field], id: i32) -> Option<&Value> {
    let field = fields.iter().find(|field| field.id == id);
    field.and_then(|field| field.value.as_ref())
}
