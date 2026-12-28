//! Start with Windows (docs/plans/app-settings.md, G4): a value under the
//! user's `Run` key, the way Windows starts an app at sign-in without
//! admin rights. Whether Syncmax starts there in the notification area is
//! part of the value (`--minimised`), so the window knows before Dart runs.

use std::path::Path;

use crate::{Error, Result};

/// Where Windows looks for the apps a user starts at sign-in.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The value Syncmax owns under [`RUN_KEY`].
pub const RUN_VALUE: &str = "Syncmax";
/// The argument that starts the app with no window, in the tray only.
/// The Windows runner reads it (`app/windows/runner/flutter_window.cpp`).
pub const MINIMISED_ARG: &str = "--minimised";

/// Whether Syncmax starts at sign-in, and if so without a window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Startup {
    pub on: bool,
    pub minimised: bool,
}

/// The `Run` value for `exe`: the path in quotes (it may hold spaces),
/// then [`MINIMISED_ARG`] if asked.
pub fn run_command(exe: &Path, minimised: bool) -> String {
    let mut cmd = format!("\"{}\"", exe.display());
    if minimised {
        cmd.push(' ');
        cmd.push_str(MINIMISED_ARG);
    }
    cmd
}

/// What a `Run` value says; None (no value) is off.
pub fn parse_run_command(value: Option<&str>) -> Startup {
    match value {
        None => Startup::default(),
        Some(v) => Startup {
            on: true,
            minimised: v.split_whitespace().any(|a| a == MINIMISED_ARG),
        },
    }
}

/// Read the startup setting from `key` under the current user (tests
/// pass their own key; the app passes [`RUN_KEY`]).
#[cfg(windows)]
pub fn startup_at(key: &str) -> Result<Startup> {
    let k = match windows_registry::CURRENT_USER.open(key) {
        Ok(k) => k,
        Err(e) if is_not_found(&e) => return Ok(Startup::default()),
        Err(e) => return Err(registry(key, e)),
    };
    match k.get_string(RUN_VALUE) {
        Ok(v) => Ok(parse_run_command(Some(&v))),
        Err(e) if is_not_found(&e) => Ok(Startup::default()),
        Err(e) => Err(registry(key, e)),
    }
}

/// Turn starting at sign-in on (for `exe`) or off under `key`.
#[cfg(windows)]
pub fn set_startup_at(key: &str, exe: &Path, s: Startup) -> Result<()> {
    let k = windows_registry::CURRENT_USER
        .create(key)
        .map_err(|e| registry(key, e))?;
    if s.on {
        k.set_string(RUN_VALUE, run_command(exe, s.minimised))
            .map_err(|e| registry(key, e))
    } else {
        match k.remove_value(RUN_VALUE) {
            Ok(()) => Ok(()),
            Err(e) if is_not_found(&e) => Ok(()),
            Err(e) => Err(registry(key, e)),
        }
    }
}

#[cfg(not(windows))]
pub fn startup_at(_key: &str) -> Result<Startup> {
    Err(Error::State(
        "Start with Windows is for Windows only".into(),
    ))
}

#[cfg(not(windows))]
pub fn set_startup_at(_key: &str, _exe: &Path, _s: Startup) -> Result<()> {
    Err(Error::State(
        "Start with Windows is for Windows only".into(),
    ))
}

#[cfg(windows)]
fn is_not_found(e: &windows_result::Error) -> bool {
    // ERROR_FILE_NOT_FOUND as an HRESULT.
    e.code().0 as u32 == 0x8007_0002
}

#[cfg(windows)]
fn registry(key: &str, e: windows_result::Error) -> Error {
    Error::State(format!("Windows registry, {key}: {}", e.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_value_quotes_the_path_and_round_trips() {
        let exe = Path::new(r"C:\Program Files\Syncmax\syncmax.exe");
        let plain = run_command(exe, false);
        assert_eq!(plain, r#""C:\Program Files\Syncmax\syncmax.exe""#);
        let min = run_command(exe, true);
        assert!(min.ends_with(" --minimised"));
        assert_eq!(
            parse_run_command(Some(&plain)),
            Startup {
                on: true,
                minimised: false
            }
        );
        assert_eq!(
            parse_run_command(Some(&min)),
            Startup {
                on: true,
                minimised: true
            }
        );
        assert_eq!(parse_run_command(None), Startup::default());
    }

    #[cfg(windows)]
    #[test]
    fn startup_is_written_read_and_removed_under_its_own_key() {
        // A key of the test's own, never the user's real Run key.
        let key = format!(r"Software\SyncmaxTest\run-{}", std::process::id());
        let exe = Path::new(r"C:\Apps\syncmax.exe");
        assert_eq!(startup_at(&key).unwrap(), Startup::default());
        for s in [
            Startup {
                on: true,
                minimised: true,
            },
            Startup {
                on: true,
                minimised: false,
            },
            Startup::default(),
        ] {
            set_startup_at(&key, exe, s).unwrap();
            assert_eq!(startup_at(&key).unwrap(), s);
        }
        // Off twice is fine.
        set_startup_at(&key, exe, Startup::default()).unwrap();
        // Not the parent: the test in toast.rs has its key there too.
        windows_registry::CURRENT_USER.remove_tree(&key).unwrap();
    }
}
