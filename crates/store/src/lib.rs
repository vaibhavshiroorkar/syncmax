//! The cloud peer (ARCHITECTURE, "Cloud peer format"; plan
//! `docs/plans/m3-cloud-peer.md`). Any storage that can list, get, put and
//! delete becomes an encrypted, always-on member of a folder's sync group.
//!
//! - [`store`]: the five-call `Store` trait; [`mem`] for the simulator,
//!   `dal` (feature `opendal`) for real storage.
//! - [`seal`], [`pack`], [`format`], [`layout`], [`segment`]: what goes
//!   into the store.
//! - [`peer`]: the [`CloudPeer`] the engine talks to, with its [`cache`];
//!   uploads in `upload`, reading the store in `refresh`, GC in `gc`.

pub mod cache;
mod compact;
#[cfg(feature = "opendal")]
pub mod dal;
pub mod format;
mod gc;
pub mod layout;
pub mod mem;
pub mod pack;
pub mod peer;
mod pending;
mod refresh;
pub mod seal;
pub mod segment;
pub mod store;
mod timing;
mod upload;

pub use cache::Cache;
pub use mem::{Faults, MemStore};
pub use peer::{CloudConfig, CloudPeer, CloudStatus, Error, Timing, peer_id};
pub use seal::{Bad, DataKey};
pub use store::{ObjMeta, Store, StoreError, StoreResult};
