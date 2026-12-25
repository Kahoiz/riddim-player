//! Runs Spotify's Soloist player and talks to its local control socket.
//! https://developer.spotify.com/documentation/soloist/reference/websocket-api

use std::{
    fs::{self, File},
    io::ErrorKind,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::{
    net::TcpStream,
    process::{Child, Command},
    time::{sleep, timeout},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

pub const DEVICE_NAME: &str = "Music Player Test";
const START_TIMEOUT: Duration = Duration::from_secs(20);
const PORT_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub struct Soloist {
    process: Child,
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

pub struct Memory {
    pub working_set_mib: f64,
    pub private_mib: f64,
}

impl Soloist {
    pub async fn start(directory: &Path) -> Result<Self> {
        let data = directory.join("data");
        fs::create_dir_all(&data).with_context(|| format!("creating {}", data.display()))?;
        let port_file = data.join("ws.port");
        remove_if_present(&port_file)?;

        let log = File::create(directory.join("soloist.log")).context("creating soloist.log")?;
        let mut process = Command::new(directory.join("soloist.exe"))
            .args(["--device-name", DEVICE_NAME, "--ws", "127.0.0.1:0"])
            .arg("--data-dir")
            .arg(&data)
            .arg("--cache-dir")
            .arg(directory.join("cache"))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .kill_on_drop(true)
            .spawn()
            .context("starting soloist.exe")?;

        let port = timeout(START_TIMEOUT, wait_for_port(&mut process, &port_file))
            .await
            .context("Soloist did not open its control socket in time")??;
        let (socket, _) = connect_async(format!("ws://127.0.0.1:{port}"))
            .await
            .context("connecting to Soloist")?;
        Ok(Self { process, socket })
    }

    pub async fn send(&mut self, mut command: Value) -> Result<()> {
        command["type"] = json!("command");
        self.socket
            .send(Message::text(command.to_string()))
            .await
            .context("sending a command to Soloist")
    }

    /// Returns the first event `wanted` accepts, and when it arrived.
    pub async fn wait_for(
        &mut self,
        what: &str,
        limit: Duration,
        wanted: impl Fn(&Value) -> bool,
    ) -> Result<(Value, Instant)> {
        timeout(limit, async {
            loop {
                let event = self.next_event().await?;
                if event["type"] == "error" {
                    bail!("Soloist refused a command: {}", event["message"]);
                }
                if wanted(&event) {
                    return Ok((event, Instant::now()));
                }
            }
        })
        .await
        .with_context(|| format!("waited {limit:?} for {what}"))?
    }

    async fn next_event(&mut self) -> Result<Value> {
        loop {
            let message = self.socket.next().await.context("Soloist disconnected")??;
            if let Message::Text(text) = message {
                return serde_json::from_str(&text).context("reading an event from Soloist");
            }
        }
    }

    pub fn memory(&self) -> Result<Memory> {
        let pid = Pid::from_u32(self.process.id().context("Soloist has exited")?);
        let mut system = System::new();
        system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        let process = system.process(pid).context("Soloist is not running")?;
        Ok(Memory {
            working_set_mib: mib(process.memory()),
            private_mib: mib(process.virtual_memory()),
        })
    }
}

async fn wait_for_port(process: &mut Child, port_file: &Path) -> Result<u16> {
    loop {
        if let Some(status) = process.try_wait()? {
            bail!("Soloist stopped ({status}). Has the key been saved? See soloist.log");
        }
        if let Some(port) = read_port(port_file)? {
            return Ok(port);
        }
        sleep(PORT_POLL_INTERVAL).await;
    }
}

/// `None` until Soloist has written the whole file.
fn read_port(port_file: &Path) -> Result<Option<u16>> {
    match fs::read_to_string(port_file) {
        Ok(text) => Ok(text.trim().parse().ok()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("reading Soloist's port"),
    }
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}
