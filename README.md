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

The default app is Helltaker (1289310): free, single-player, about 65 MB, no anti-cheat, and it runs without the Steam client. Install depot 1289311 (Windows 64-bit) and 1289315 (tiny local depot) - type `1289311,1289315` at the depot prompt, several ids separated by commas are installed one after the other into the same folder. 1289313 is the 32-bit build (do not mix it with 1289311); 1289312 is macOS and 1289314 is Linux.

Yes/no prompts accept `j`, `ja`, `y` and `yes` (empty answer picks the shown default).

After a successful login the CLI saves the login to `%APPDATA%\RustySteam\session.json` (refresh token + guard data, plain text - treat it like a password). The next run can then log on without a password or Steam Guard code (`steam_auth::save_session` / `load_session` / `remove_session`). The file is only removed when Steam itself rejects the token; a network error keeps it. Before installing a depot the CLI opens a fresh connection and logs on again, because Steam drops a websocket that stays silent while the user types at the prompts.

`EResult 5` from `BeginAuthSessionViaCredentials` means Steam rejected the account name/password pair: use the account name (not the email address) and type the password again.

`EResult 15` (AccessDenied) while fetching a depot key means the account has no license for that app. Free games must be added to the Steam library once (on the store page, with the same account) before a depot key is handed out.
