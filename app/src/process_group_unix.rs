//! Programs that stop together with this app, even when it crashes.
//!
//! macOS has nothing like a Windows job object. Instead a small shell holds one
//! end of a pipe, which closes however this app ends, and then stops them.

use std::{
    io::Write,
    os::unix::process::CommandExt,
    process::{self, Stdio},
};

use anyhow::{Context, Result};
use tokio::process::Child;

/// Reads the groups to stop, one on each line, until the pipe closes.
const WATCH: &str = r#"
while read -r group; do groups="$groups -$group"; done
[ -z "$groups" ] || kill -s KILL -- $groups
"#;

/// Dropping it stops every program in it, and the programs those started.
pub struct ProcessGroup {
    watcher: process::Child,
}

impl ProcessGroup {
    pub fn new() -> Result<Self> {
        let watcher = process::Command::new("/bin/sh")
            .args(["-c", WATCH])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ctrl+C in a terminal stops this app's own group, but not the watcher.
            .process_group(0)
            .spawn()
            .context("creating a process group")?;
        Ok(Self { watcher })
    }

    /// `process` has to be started with `process_group(0)`.
    pub fn add(&self, process: &Child) -> Result<()> {
        let group = process.id().context("the program already ended")?;
        let mut pipe = self
            .watcher
            .stdin
            .as_ref()
            .context("the watcher has no pipe")?;
        writeln!(pipe, "{group}").context("adding a program to its group")
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        // Closes the pipe first, which is what the watcher waits for.
        if let Err(error) = self.watcher.wait() {
            log::warn!("waiting for the watcher: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, BufReader},
        process::Command,
        time::timeout,
    };

    use super::*;

    #[tokio::test]
    async fn dropping_the_group_stops_a_program_and_its_helper() {
        let group = ProcessGroup::new().unwrap();
        let mut program = Command::new("/bin/sh")
            .args(["-c", "sleep 60 & echo started; wait"])
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        group.add(&program).unwrap();
        let mut output = BufReader::new(program.stdout.take().unwrap());
        let mut line = String::new();
        output.read_line(&mut line).await.unwrap();
        assert_eq!(line, "started\n");

        drop(group);

        // The output only ends when both the shell and sleep are gone.
        let mut rest = Vec::new();
        timeout(Duration::from_secs(10), output.read_to_end(&mut rest))
            .await
            .expect("the helper is still running")
            .unwrap();
        program.wait().await.unwrap();
    }

    #[test]
    fn an_empty_group_can_be_dropped() {
        drop(ProcessGroup::new().unwrap());
    }
}
