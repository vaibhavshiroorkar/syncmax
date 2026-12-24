//! One `App` per home in this process. On Android the UI (through the
//! bridge) and a WorkManager job (through JNI) run in the same process,
//! and an `App` holds its home's lock, so both must use the same one.
//!
//! Once opened, an App stays open until the process ends. Dropping it
//! when the last user lets go would race with a new open taking the lock;
//! the process ending releases the lock anyway, and the daemon runs only
//! while something asked it to.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use syncmax_app::App;

static APPS: Mutex<Vec<(PathBuf, Arc<App>)>> = Mutex::new(Vec::new());

/// The App for `home`, opened on first use.
pub fn app(home: &Path) -> syncmax_app::Result<Arc<App>> {
    let mut apps = APPS
        .lock()
        .map_err(|_| syncmax_app::Error::State("the app registry lock is poisoned".into()))?;
    if let Some((_, app)) = apps.iter().find(|(h, _)| h == home) {
        return Ok(app.clone());
    }
    // From here on Syncmax's own lines go to `<home>/logs`, and on Android
    // to logcat too.
    syncmax_app::log_to_file(home, |_line| {
        #[cfg(target_os = "android")]
        crate::android::log(_line);
    });
    let app = Arc::new(App::open(home, crate::api::app::opener())?);
    syncmax_types::log!("Syncmax opened");
    apps.push((home.to_path_buf(), app.clone()));
    Ok(app)
}
