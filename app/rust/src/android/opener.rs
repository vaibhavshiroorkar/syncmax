//! Folders on Android: a SAF tree URI opens through `SafFs`; a plain path
//! (the app's own storage) through `std::fs`.

use std::io;
use std::path::Path;

use syncmax_app::{Opened, Opener, StdOpener};
use syncmax_fs::saf::SafFs;

use super::saf::JniSaf;
use super::with_bridge;

pub struct AndroidOpener;

/// Whether `SafBridge` supports this tree's provider (the phone's own
/// storage only, M4 plan).
fn supported(tree: &str) -> io::Result<bool> {
    with_bridge(|env, c| {
        let t = env.new_string(tree)?;
        env.call_static_method(c, "supported", "(Ljava/lang/String;)Z", &[(&t).into()])?
            .z()
    })
}

impl Opener for AndroidOpener {
    fn open(&self, location: &Path) -> io::Result<Opened> {
        let Some(tree) = location.to_str().filter(|s| s.starts_with("content://")) else {
            return StdOpener.open(location);
        };
        if !supported(tree)? {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("{tree}: only folders on the phone's own storage can sync"),
            ));
        }
        Ok(Opened {
            fs: Box::new(SafFs::new(JniSaf::new(tree))),
            // No watcher on SAF: changes are found by rescans.
            watch: None,
            windows_names: true,
        })
    }
}
