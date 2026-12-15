//! Garbage collection (D18). Built in M3 step 6, after the simulator
//! tests of step 5; until then GC does nothing.

use crate::peer::{CloudPeer, Result};

impl CloudPeer {
    pub(crate) fn gc_step(&mut self, _now: i64) -> Result<()> {
        Ok(())
    }
}
