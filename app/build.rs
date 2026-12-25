use std::{env, error::Error};

const ICON: &str = "assets/riddim.ico";

/// Gives the Windows program its icon and the name Task Manager shows.
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS")? == "windows" {
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("FileDescription", "Riddim")
            .set("ProductName", "Riddim")
            .compile()?;
    }
    Ok(())
}
