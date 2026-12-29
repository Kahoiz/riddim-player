//! Opens Riddim when the user signs in to the computer, which a file asks for.

use std::{
    env,
    fs::{self, create_dir_all},
    io::ErrorKind,
    path::Path,
};

use anyhow::{Context, Result, bail};

use crate::{AT_STARTUP, store::write_whole};

#[cfg(target_os = "macos")]
const FILE: &str = "Library/LaunchAgents/io.github.kahoiz.riddim.plist";
#[cfg(not(target_os = "macos"))]
const FILE: &str = ".config/autostart/riddim.desktop";

pub fn set(is_wanted: bool) -> Result<()> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    let program = env::current_exe().context("finding Riddim")?;
    set_in(Path::new(&home), &program, is_wanted)
}

fn set_in(home: &Path, program: &Path, is_wanted: bool) -> Result<()> {
    let file = home.join(FILE);
    if !is_wanted {
        return match fs::remove_file(&file) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error).with_context(|| format!("removing {}", file.display()))
            }
            _ => Ok(()),
        };
    }
    let program = program
        .to_str()
        .with_context(|| format!("{} is not text", program.display()))?;
    if let Some(directory) = file.parent() {
        create_dir_all(directory).with_context(|| format!("creating {}", directory.display()))?;
    }
    write_whole(&file, entry(program)?.as_bytes())
}

/// Without `AbandonProcessGroup`, a Riddim that starts again after an update
/// would be closed along with the one before it.
#[cfg(target_os = "macos")]
fn entry(program: &str) -> Result<String> {
    if program.contains(char::is_control) {
        bail!("{program:?} has characters that cannot be used");
    }
    let program = program
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>io.github.kahoiz.riddim</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>{AT_STARTUP}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>AbandonProcessGroup</key>
    <true/>
</dict>
</plist>
"#
    ))
}

#[cfg(not(target_os = "macos"))]
fn entry(program: &str) -> Result<String> {
    // These mean something else in such a file.
    if program.contains(['"', '`', '$', '\\', '%']) || program.contains(char::is_control) {
        bail!("{program:?} has characters that cannot be used");
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=Riddim\nExec=\"{program}\" {AT_STARTUP}\n"
    ))
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process};

    use super::*;

    fn home(name: &str) -> PathBuf {
        env::temp_dir().join(format!("riddim-startup-{name}-{}", process::id()))
    }

    #[test]
    fn the_file_is_there_only_while_it_is_wanted() {
        let home = home("wanted");
        let file = home.join(FILE);
        let program = Path::new("/apps/My music/riddim");
        set_in(&home, program, false).unwrap();
        assert!(!file.exists(), "there was nothing to remove");
        set_in(&home, program, true).unwrap();
        assert!(
            fs::read_to_string(&file)
                .unwrap()
                .contains("/apps/My music/riddim")
        );

        set_in(&home, Path::new("/moved/riddim"), true).unwrap();
        let moved = fs::read_to_string(&file).unwrap();
        assert!(moved.contains("/moved/riddim") && !moved.contains("My music"));
        set_in(&home, program, false).unwrap();
        assert!(!file.exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_path_cannot_add_lines_of_its_own() {
        let home = home("lines");
        assert!(set_in(&home, Path::new("/apps/a\nExec=b"), true).is_err());
        assert!(!home.join(FILE).exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_can_read_the_file() {
        let home = home("macos");
        set_in(&home, Path::new("/apps/<Rock> & roll/riddim"), true).unwrap();
        let check = process::Command::new("plutil")
            .args(["-extract", "ProgramArguments.0", "raw"])
            .arg(home.join(FILE))
            .output()
            .unwrap();
        let program = String::from_utf8(check.stdout).unwrap();
        assert_eq!(program.trim(), "/apps/<Rock> & roll/riddim");
        let check = process::Command::new("plutil")
            .args(["-extract", "ProgramArguments.1", "raw"])
            .arg(home.join(FILE))
            .output()
            .unwrap();
        let argument = String::from_utf8(check.stdout).unwrap();
        assert_eq!(argument.trim(), AT_STARTUP, "how Riddim knows");
        fs::remove_dir_all(home).unwrap();
    }
}
