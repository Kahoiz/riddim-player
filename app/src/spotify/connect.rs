//! The devices of the account, from the service that Spotify's apps keep
//! each other informed through. The Web API refuses to list them for the
//! session Riddim has.

use std::time::Duration;

use anyhow::{Context as _, Result};
use futures_util::{FutureExt, StreamExt};
use librespot_core::{Session, dealer::Subscription};
use librespot_protocol::connect::{
    Capabilities, Cluster, Device as Told, DeviceInfo, PutStateReason, PutStateRequest,
};
use librespot_protocol::devices::DeviceType;
use protobuf::Message as _;
use tokio::{sync::Mutex, time::timeout};

use crate::{
    devices::{Device, Kind},
    soloist::is_riddim,
};

const CONNECTIONS: &str = "hm://pusher/v1/connections/";
const CONNECTION_ID: &str = "Spotify-Connection-Id";
/// Never shown: it does not play and is hidden.
const NAME: &str = "Riddim";
const LONGEST_WAIT: Duration = Duration::from_secs(10);

/// Where Spotify tells which connection it answers on. Only one asks at a
/// time: a session can be connected just once, and Riddim is one device.
#[derive(Default)]
pub struct Connection(Mutex<Option<Subscription>>);

/// Spotify only tells a device about the others, so Riddim is one for as long
/// as it asks: a hidden one that cannot play. `this` is the id of Riddim's
/// own player.
pub async fn devices(
    session: &Session,
    connection: &Connection,
    this: Option<&str>,
) -> Result<Vec<Device>> {
    let mut told = connection.0.lock().await;
    if let Err(error) = connect(session, &mut told).await {
        // It cannot be connected a second time, so the next try gets a new one.
        session.shutdown();
        *told = None;
        return Err(error);
    }
    let hello = hello(session);
    let told = session.spclient().put_connect_state_request(&hello).await;
    let told = told.context("asking Spotify for the devices");
    // Whether or not it answered, Riddim is no device any more.
    if let Err(error) = session.spclient().delete_connect_state_request().await {
        log::warn!("leaving the devices: {error:#}");
    }
    let cluster = Cluster::parse_from_bytes(&told?).context("reading the devices")?;
    Ok(known(&cluster, session.device_id(), this))
}

/// Moves what plays to `device`, from whichever device plays it.
pub async fn play_on(session: &Session, device: &str) -> Result<()> {
    let moved = session.spclient().transfer(device, device, None).await;
    moved.context("moving the music to another device")?;
    Ok(())
}

/// Once for a session: the service asks for the connection it may answer on.
/// Spotify names a new one whenever the session had to connect again.
async fn connect(session: &Session, told: &mut Option<Subscription>) -> Result<()> {
    if let Some(connections) = told
        .as_mut()
        .filter(|_| !session.connection_id().is_empty())
    {
        while let Some(Some(connection)) = connections.next().now_or_never() {
            if let Some(id) = connection.headers.get(CONNECTION_ID) {
                session.set_connection_id(id);
            }
        }
        return Ok(());
    }
    let mut connections = session.dealer().add_listen_for(CONNECTIONS)?;
    session.dealer().start().await?;
    let connection = timeout(LONGEST_WAIT, connections.next()).await;
    let connection = connection.context("Spotify named no connection in time")?;
    let connection = connection.context("Spotify hung up")?;
    let id = connection.headers.get(CONNECTION_ID);
    session.set_connection_id(id.context("Spotify named no connection")?);
    *told = Some(connections);
    Ok(())
}

fn hello(session: &Session) -> PutStateRequest {
    let capabilities = Capabilities {
        hidden: true,
        is_observable: true,
        ..Capabilities::default()
    };
    let info = DeviceInfo {
        name: NAME.to_owned(),
        device_id: session.device_id().to_owned(),
        capabilities: Some(capabilities).into(),
        ..DeviceInfo::default()
    };
    let device = Told {
        device_info: Some(info).into(),
        ..Told::default()
    };
    PutStateRequest {
        put_state_reason: PutStateReason::NEW_DEVICE.into(),
        device: Some(device).into(),
        ..PutStateRequest::default()
    }
}

/// Those that can play, this computer first and then by name.
fn known(cluster: &Cluster, asker: &str, this: Option<&str>) -> Vec<Device> {
    let mut devices: Vec<Device> = cluster
        .device
        .iter()
        .filter(|(id, told)| id.as_str() != asker && !told.capabilities.hidden)
        .map(|(id, told)| Device {
            id: id.clone(),
            name: told.name.clone(),
            kind: kind(told),
            // Without one that plays, Spotify names an empty id.
            plays: !id.is_empty() && *id == cluster.active_device_id,
            is_this: this == Some(id.as_str()),
        })
        .collect();
    devices.sort_by_key(|device| (!device.is_this, device.name.to_lowercase()));
    devices
}

/// Every Riddim plays through a Soloist of that name, which Spotify takes
/// for a speaker.
fn kind(told: &DeviceInfo) -> Kind {
    if is_riddim(&told.name) {
        return Kind::Riddim;
    }
    match told.device_type.enum_value_or_default() {
        DeviceType::COMPUTER | DeviceType::CHROMEBOOK => Kind::Computer,
        DeviceType::SMARTPHONE | DeviceType::TABLET => Kind::Phone,
        DeviceType::SPEAKER
        | DeviceType::AVR
        | DeviceType::AUDIO_DONGLE
        | DeviceType::CAST_AUDIO
        | DeviceType::HOME_THING => Kind::Speaker,
        DeviceType::TV | DeviceType::STB | DeviceType::CAST_VIDEO | DeviceType::GAME_CONSOLE => {
            Kind::Television
        }
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_has_the_kind_spotify_tells_and_a_riddim_its_own() {
        let of = |name: &str, kind: DeviceType| {
            let told = DeviceInfo {
                name: name.to_owned(),
                device_type: kind.into(),
                ..DeviceInfo::default()
            };
            super::kind(&told)
        };
        assert_eq!(of("Desk", DeviceType::COMPUTER), Kind::Computer);
        assert_eq!(of("Pocket", DeviceType::SMARTPHONE), Kind::Phone);
        assert_eq!(of("Slate", DeviceType::TABLET), Kind::Phone);
        assert_eq!(of("Kitchen", DeviceType::SPEAKER), Kind::Speaker);
        assert_eq!(of("Kitchen", DeviceType::CAST_AUDIO), Kind::Speaker);
        assert_eq!(of("Wall", DeviceType::TV), Kind::Television);
        assert_eq!(of("Wrist", DeviceType::SMARTWATCH), Kind::Other);
        assert_eq!(of("", DeviceType::UNKNOWN), Kind::Other);
        assert_eq!(of("Riddim", DeviceType::SPEAKER), Kind::Riddim);
        assert_eq!(of("Riddim (Desk)", DeviceType::SPEAKER), Kind::Riddim);
        assert_eq!(of("Riddim's neighbour", DeviceType::SPEAKER), Kind::Speaker);
    }

    fn told(name: &str, hidden: bool) -> DeviceInfo {
        DeviceInfo {
            name: name.to_owned(),
            capabilities: Some(Capabilities {
                hidden,
                ..Capabilities::default()
            })
            .into(),
            ..DeviceInfo::default()
        }
    }

    #[test]
    fn the_devices_that_can_play_are_known_with_this_computer_first() {
        let mut cluster = Cluster {
            active_device_id: "phone".to_owned(),
            ..Cluster::default()
        };
        for (id, name, hidden) in [
            ("speaker", "kitchen", false),
            ("phone", "A phone", false),
            ("here", "Riddim", false),
            ("asker", "Riddim", false),
            ("watcher", "Somebody's remote", true),
        ] {
            cluster.device.insert(id.to_owned(), told(name, hidden));
        }

        let devices = known(&cluster, "asker", Some("here"));

        let names: Vec<&str> = devices.iter().map(Device::shown_name).collect();
        assert_eq!(names, ["This computer", "A phone", "kitchen"]);
        let playing: Vec<&str> = devices
            .iter()
            .filter(|device| device.plays)
            .map(|device| device.id.as_str())
            .collect();
        assert_eq!(playing, ["phone"]);
    }

    #[test]
    fn an_account_without_devices_has_none_and_no_computer_is_this_one_unasked() {
        assert!(known(&Cluster::default(), "asker", None).is_empty());
        let mut cluster = Cluster::default();
        cluster.device.insert(String::new(), told("", false));
        let devices = known(&cluster, "asker", None);
        assert_eq!(devices.len(), 1);
        assert!(!devices[0].is_this && !devices[0].plays);
    }
}
