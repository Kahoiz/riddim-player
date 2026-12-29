//! Opens Riddim when the user signs in to Windows.

use std::{env, io, os::windows::ffi::OsStrExt};

use anyhow::{Context, Result};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW},
    },
    core::{PCWSTR, w},
};

use crate::AT_STARTUP;

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Riddim");

pub fn set(is_wanted: bool) -> Result<()> {
    if !is_wanted {
        // SAFETY: Both texts end with a zero.
        let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) };
        return match code {
            ERROR_FILE_NOT_FOUND => Ok(()),
            code => check(code),
        };
    }
    let program = env::current_exe().context("finding Riddim")?;
    let argument = format!("\" {AT_STARTUP}\0");
    // In quotes, as there may be spaces in it.
    let command: Vec<u16> = "\""
        .encode_utf16()
        .chain(program.as_os_str().encode_wide())
        .chain(argument.encode_utf16())
        .collect();
    let size = u32::try_from(size_of_val(command.as_slice()))?;
    // SAFETY: The texts end with a zero, and `size` is that of `command` in bytes.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            REG_SZ,
            command.as_ptr().cast(),
            size,
        )
    })
}

fn check(code: u32) -> Result<()> {
    if code == ERROR_SUCCESS {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(code.cast_signed())).context("changing the registry")
}
