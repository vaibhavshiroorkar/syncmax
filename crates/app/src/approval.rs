//! Changes the mass-change guard holds back (ARCHITECTURE rule 5): what
//! they would do here, and the user's yes. The guard and an approval live
//! in the running engine, so after a restart it asks again.

use syncmax_daemon::engine::Guarded;

use crate::{App, Result};

impl App {
    /// What the guard holds back in `folder`, with the first `limit`
    /// files, or None if it holds back nothing.
    pub fn guarded(&self, folder: &str, limit: u32) -> Result<Option<Guarded>> {
        self.with_engine(folder, Box::new(move |e| e.guarded(limit)))
    }

    /// Let `seen` held changes go ahead, the number the user was shown. If
    /// many more came in since, the guard asks again. Returns false if
    /// nothing was held back any more.
    pub fn approve(&self, folder: &str, seen: u64) -> Result<bool> {
        let held = self.with_engine(folder, Box::new(move |e| Ok(e.approve_guard(seen))))?;
        syncmax_types::log!(
            "held changes approved",
            "{seen} in {folder}, waiting: {held}"
        );
        Ok(held)
    }
}
