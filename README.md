# RustySteam

A fully native Steam client written in Rust. No CEF, no Electron, no embedded browser, and no dependency on the official Steam client running in the background. Backend and UI are pure Rust.

Target platform: Windows. UI framework: [iced](https://iced.rs).

## Roadmap

- [x] **1 - Protocol types** (`steam-protos`): vendored Steam .proto files, prost-build, `protoc` supplied by `protobuf-src` (needs cmake + C/C++ toolchain on first build).
- [x] **2 - Crypto and CM connection** (`steam-crypto`, `steam-cm`): RSA key exchange, AES channel cipher, CM discovery, WebSocket gateway with plain-TCP fallback.
- [x] **3 - Authentication** (`steam-auth`, `steam-session`): password encryption, Steam Guard, token polling, real `CMsgClientLogon`.
- [x] **4 - Content system** (`steam-vdf`, `steam-content`): CDN discovery, manifest and chunk download, decrypt, decompress, verify.
- [x] **5 - Install** (`steam-install`): file assembly, resume, delta updates, `.acf` app manifest.
- [x] **6 - Launch** (`steam-launch`): parse `config.launch`, pick the Windows entry, build and spawn the process.
- [ ] **7 - Native UI** with iced: login, library, install, and launch in a desktop window.
- [ ] **8 - Full parity**: library, cloud saves, friends/chat, etc. (my addition, not from your original plan).

## Current status

Quick smoke tests only: `cargo run -p steam-cli`. It logs in, lists packages, fetches PICS, installs a depot, and launches a game.

Network code is tested with unit tests and a fake CM server, not yet confirmed against the live Steam network.
