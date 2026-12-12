//! What this process knows about the kill switch's filters.
//!
//! The strip that used to be drawn from `v2rayrust::design::risk` is gone: the
//! owner asked for it off Home twice. The decisions themselves stay in the
//! design layer, where they are pure and tested; only the drawing went.

use crate::*;

impl App {
    /// Whether the kill switch's filters are in force, as this process knows it.
    ///
    /// This is deliberately not a live firewall query: `killswitch::is_armed()`
    /// enumerates the filter table, and doing that once per frame would make the
    /// window heavier than the thing it is reporting on. The count is the one
    /// the arming plan returned, and it goes back to zero on disarm, so nothing
    /// can claim filters this process did not put there.
    pub(crate) fn ks_in_force(&self) -> bool {
        self.ks_filters > 0
    }

}
