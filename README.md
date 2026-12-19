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

Yes/no prompts accept `j`, `ja`, `y` and `yes` (empty answer picks the shown default).

After a successful login the CLI saves the login to `%APPDATA%\RustySteam\session.json` (refresh token + guard data, plain text - treat it like a password). The next run can then log on without a password or Steam Guard code (`steam_auth::save_session` / `load_session` / `remove_session`).

`EResult 5` from `BeginAuthSessionViaCredentials` means Steam rejected the account name/password pair: use the account name (not the email address) and type the password again.
