//! Programs that Windows stops together with this app, even when it crashes.
//! https://learn.microsoft.com/windows/win32/procthread/job-objects

use std::{
    io::Error,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{from_mut, from_ref, null, null_mut},
};

use anyhow::{Context, Result};
use tokio::process::Child;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
};

/// More than Soloist has.
const MOST_PROGRAMS: usize = 32;

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST`, with room for more than one.
#[repr(C)]
#[derive(Default)]
struct Programs {
    all: u32,
    listed: u32,
    ids: [usize; MOST_PROGRAMS],
}

/// Dropping it stops every program in it, and the programs those started.
pub struct ProcessGroup(OwnedHandle);

impl ProcessGroup {
    pub fn new() -> Result<Self> {
        // SAFETY: both arguments are optional.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(Error::last_os_error()).context("creating a process group");
        }
        // SAFETY: the handle is valid and nothing else owns it.
        let job = unsafe { OwnedHandle::from_raw_handle(job) };

        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is the type this information class expects, with its size.
        let set = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                from_ref(&limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if set == 0 {
            return Err(Error::last_os_error()).context("setting up a process group");
        }
        Ok(Self(job))
    }

    pub fn add(&self, process: &Child) -> Result<()> {
        let handle = process.raw_handle().context("the program already ended")?;
        // SAFETY: both handles are open for the length of the call.
        let added = unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), handle) };
        if added == 0 {
            return Err(Error::last_os_error()).context("adding a program to its group");
        }
        Ok(())
    }

    /// The ids of those that run now.
    pub fn programs(&self) -> Result<Vec<u32>> {
        let mut programs = Programs::default();
        // SAFETY: `programs` is laid out as this information class expects, with its size.
        let known = unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicProcessIdList,
                from_mut(&mut programs).cast(),
                size_of::<Programs>() as u32,
                null_mut(),
            )
        };
        if known == 0 {
            return Err(Error::last_os_error()).context("listing a process group");
        }
        let ids = programs.ids.iter().take(programs.listed as usize);
        Ok(ids.map(|id| *id as u32).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::{process::Stdio, time::Duration};

    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, BufReader},
        process::Command,
        time::timeout,
    };

    use super::*;

    #[tokio::test]
    async fn dropping_the_group_stops_a_program_and_its_helper() {
        let group = ProcessGroup::new().unwrap();
        let mut program = Command::new("cmd")
            .args(["/c", "ping -n 60 127.0.0.1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        group.add(&program).unwrap();
        let mut output = BufReader::new(program.stdout.take().unwrap());
        // ping has started once it prints something other than a blank line.
        let mut line = String::new();
        while line.trim().is_empty() {
            line.clear();
            assert_ne!(output.read_line(&mut line).await.unwrap(), 0);
        }
        let programs = group.programs().unwrap();
        assert!(programs.contains(&program.id().unwrap()));
        assert!(programs.len() >= 2, "ping is one too: {programs:?}");

        drop(group);

        // The output only ends when both cmd and ping are gone.
        let mut rest = Vec::new();
        timeout(Duration::from_secs(10), output.read_to_end(&mut rest))
            .await
            .expect("the helper is still running")
            .unwrap();
        program.wait().await.unwrap();
    }
}
