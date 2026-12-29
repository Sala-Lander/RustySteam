use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let proto_root = manifest_dir.join("proto").join("steam");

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

        .bytes(["."])

        .include_file("mod.rs");

    config
        .compile_protos(&proto_files, std::slice::from_ref(&proto_root))
        .unwrap_or_else(|e| panic!("failed to compile Steam .proto files: {e}"));
}
