//! Build script: compiles Valve's Steam client protobuf schemas into Rust
//! types at build time.
//!
//! The `.proto` files under `proto/steam/` are vendored, unmodified, from the
//! public `SteamDatabase/Protobufs` repository (public domain / Unlicense,
//! see `proto/STEAM_PROTOBUFS_LICENSE.txt`). They are Valve's own wire
//! schemas, extracted from the official Steam client - not reverse-engineered
//! guesses - which is why we compile them directly rather than hand-writing
//! equivalents.
//!
//! None of these `.proto` files declare a `package`, so (matching the layout
//! Valve itself uses in the C++ client) every generated message lives in one
//! flat Rust module. `google.protobuf.*` well-known types referenced by the
//! `extend` declarations in `steammessages_base.proto` are *not* regenerated:
//! prost maps them to the `prost-types` crate automatically.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    // `prost-build` shells out to a real `protoc` binary. Rather than asking
    // everyone who builds this workspace to install one themselves (and get
    // PATH/PROTOC env-var errors when they don't), `protobuf-src` compiles a
    // vendored copy of it from source the first time this crate builds and
    // tells prost-build where to find it - no system `protoc` required on
    // Windows, Linux, or anywhere else.
    unsafe {
        env::set_var("PROTOC", protobuf_src::protoc());
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let proto_root = manifest_dir.join("proto").join("steam");

    // Compile every top-level .proto file in proto/steam/. The nested
    // proto/steam/google/protobuf/*.proto files are *not* listed here - they
    // only exist so protoc can resolve the `import "google/protobuf/..."`
    // statements used by Valve's custom field/message options; prost never
    // generates Rust code for them (see module doc above).
    let mut proto_files: Vec<PathBuf> = fs::read_dir(&proto_root)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", proto_root.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().map(|e| e == "proto").unwrap_or(false))
        .collect();
    proto_files.sort();

    if proto_files.is_empty() {
        panic!("no .proto files found under {}", proto_root.display());
    }

    for proto_file in &proto_files {
        println!("cargo:rerun-if-changed={}", proto_file.display());
    }
    println!("cargo:rerun-if-changed={}", proto_root.display());

    let mut config = prost_build::Config::new();
    config
        // Steam's protobufs are proto2 and carry a lot of binary payloads
        // (app tickets, depot chunk hashes, encrypted blobs) - `Bytes` avoids
        // copying those around once we get to the download pipeline.
        .bytes(["."])
        // Emit one `mod.rs` under OUT_DIR that `src/lib.rs` can `include!`,
        // instead of us having to guess/hardcode generated file names.
        .include_file("mod.rs");

    config
        .compile_protos(&proto_files, std::slice::from_ref(&proto_root))
        .unwrap_or_else(|e| panic!("failed to compile Steam .proto files: {e}"));
}
