//! Installation & local management: turning a downloaded, parsed depot
//! manifest (`steam-content`) into real files on disk, and tracking what's
//! installed where.
//!
//! - [`path`] - safely turning a manifest filename into a path under an
//!   install directory (rejects `..`, absolute paths, drive letters).
//! - [`flags`] - `EDepotFileFlag` bit constants (directory/symlink/etc).
//! - [`chunk_diff`] - matching an updated file's chunks against its
//!   previous version by content hash, so an update only downloads what
//!   changed.
//! - [`chunk_verify`] - checking whether bytes already on disk still match
//!   a chunk's checksum, for resuming an interrupted install.
//! - [`symlink`] - best-effort symlink creation (our own addition; no
//!   reference client implements this - see that module's docs).
//! - [`source`] - the [`source::ChunkSource`] abstraction `install_depot`
//!   downloads through, real (CDN) or mocked (tests).
//! - [`install`] - [`install::install_depot`], the orchestration tying all
//!   of the above together.
//! - [`state`] - [`state::InstallState`], the local record of which depot
//!   is installed where, at which manifest id.
//! - [`acf`] - [`acf::write_app_manifest`], writing a real,
//!   Valve-compatible `appmanifest_<appid>.acf` alongside an install, for
//!   interop with ACF-aware tools (including the real Steam client, if
//!   pointed at the right folder) - purely additive on top of `state`'s
//!   own internal JSON record, never a replacement for it.

pub mod acf;
pub mod chunk_diff;
pub mod chunk_verify;
pub mod flags;
pub mod install;
pub mod path;
pub mod source;
pub mod state;
pub mod symlink;

pub use acf::{AcfDepot, AcfError, AppManifestInfo};
pub use install::{install_depot, InstallError, InstallRequest, InstallStats};
pub use path::{sanitize_relative_path, PathError};
pub use source::{CdnChunkSource, ChunkSource};
pub use state::{InstallState, InstalledDepot, StateError};
