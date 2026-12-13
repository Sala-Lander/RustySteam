//! Rust types generated from Valve's Steam client protobuf schemas.
//!
//! See `build.rs` for how these are compiled, and
//! `proto/STEAM_PROTOBUFS_LICENSE.txt` for the vendored schemas' license.
//!
//! The original `.proto` files declare no `package`, so every message and
//! enum from every file (`CMsgClientLogon`, `CMsgMulti`, `EResult`, ...)
//! lives directly at this crate's root - exactly as it does in Valve's own
//! client, which compiles them all into one flat namespace too.

#![allow(clippy::all)]
#![allow(non_camel_case_types)] // Steam's own enum members keep their k_E... casing.
#![allow(non_snake_case)] // A handful of fields mirror Steam's CamelCase C++ names.

include!(concat!(env!("OUT_DIR"), "/mod.rs"));
