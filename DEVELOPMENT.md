# RustySteam — development notes

Technical reference for people working on the code. User-facing documentation lives in [README.md](README.md).

## Workspace layout

| Crate | Responsibility |
| --- | --- |
| `steam-protos` | Vendored Steam `.proto` files and generated types (built by `protoc` through `prost-build` in `build.rs`). |
| `steam-crypto` | RSA key exchange, AES channel crypto, universe key. |
| `steam-cm` | Connection to Steam CM servers: discovery, WebSocket transport, framing, multi messages. |
| `steam-auth` | Password encryption, Steam Guard, QR login, login tokens. |
| `steam-session` | One signed-in Steam session: service calls, unsolicited pushes, reconnects. |
| `steam-vdf` | Valve VDF / KeyValues format, text and binary. |
| `steam-content` | Content servers, depot manifests, chunks, decompression and verification. |
| `steam-install` | Installing game files, updates, verification, `.acf` manifests and update transactions. |
| `steam-launch` | Reading a game's launch config and starting the process. |
| `steam-store` | Store HTTP endpoints, region/currency, image cache, news, reviews, wishlist, free licences and product keys. |
| `steam-workshop` | Workshop items over the PublishedFile service, local layout, `appworkshop_<app>.acf`, item downloads. |
| `steam-backend` | Actor that does the real work: login, library, installs, launch, friends, cloud, achievements, Store, Workshop. |
| `steam-ui` | Desktop app built with iced 0.14. Screens never call Steam crates directly. |
| `steam-cli` | Developer command-line tool. Stores its login as plain text in `%APPDATA%\RustySteam\session.json`; treat that file like a password. |

## Backend model

- `steam-ui` talks to `steam-backend` through `Command` (UI → backend) and `Event` (backend → UI), defined in `messages.rs`. The backend runs as an actor with a task per long-running job (login, install, Store HTTP queue, image workers, social poll).
- Long-running futures are stored on the actor as pinned tasks and polled in the main loop; the session is moved in and out of jobs and handed back at the end of each job. Unsolicited Steam pushes that arrived during a job travel back with its result and are applied in order.
- Settings live in `%LOCALAPPDATA%\RustySteam\settings.json` (`settings.rs`). The backend owns the authoritative values and saves them on change; the UI keeps local copies for display.
- Read-only mode is enforced in the backend (`read_only` in `Actor`), not only in the UI.
- Logging (`steam-ui/src/logging.rs`) writes a daily rotating file (three files max) with `tracing`; `RUST_LOG` raises or lowers detail. `log_event` in the UI writes short lines for failures, sign-ins, installs and launches. Never log passwords, guard codes or session tokens.

## Resource use

- Library art is fetched on demand. The UI sends `Command::RequestArt` only for the selected game and the visible library rows (at most 28 IDs per view, Big Picture at most the visible tiles). The backend keeps a queue of at most 128 IDs, skips games that already have art or were attempted this session, and processes batches of 16 with 4 parallel downloads. There is one shared cover/hero pair per game on disk; a failed game is not retried until the session or cache is reset.
- `Actor.art_http` is one `reqwest::Client` shared by library art, Store details, achievements icons and avatar lookups (rebuilt when the network configuration changes). Store images use the cached client in `steam-store` and six worker tasks.
- The owned-games refresh runs every 300 s (`LIBRARY_REFRESH_INTERVAL`). While a game is running, its child process is checked with a non-blocking `try_wait` every 500 ms. The social poll runs every 3 s while signed in and only asks for missing avatars.
- During a download, the backend emits a small `Event::InstallProgress` at most every 120 ms. The full `Event::Library` snapshot and the `downloads.json` write happen at most every 2 s (`DOWNLOAD_STATE_SAVE_INTERVAL`); install progress in the library list is patched in place by `library::State::apply_progress`.
- UI image handles are bounded `ArtCache` instances with oldest-first eviction: library 96, Store 512, Workshop 512, screenshots 192. The Store disk image cache is capped at 512 MB and is pruned only when a download pushes it over the cap. Failed image URLs are only remembered while they are still part of the current view.
- The Store and Workshop screens skip `sync_images()` while the user types in a search box or comment box. Sorting uses precomputed lowercase keys (`sort_by_cached_key` / the library name map) instead of allocating during comparisons.
- Animation frames are subscribed only while something is animating, typing or showing a snackbar. While the window is hidden in the tray (`hidden_to_tray`), the frame subscription, Big Picture keyboard handling, gamepad polling and the Big Picture clock stop; the tray poll and the F12 screenshot poll stay active.
- The screenshot overview sends one `Command::ScreenshotsOverview`. The backend reads the two screenshot base folders once, scans only game IDs that have a screenshot folder, and returns one event. The UI renders at most 8 games at a time with a "Show more games" button and at most 10 thumbnails per game; opening a game shows the full set.
- Logs rotate daily and keep at most three files.
- These are design limits, not measured numbers: the repository has no CPU/GPU/memory profiler run.

## Update staging and resume

- Before an update touches live files, `steam-install` writes changed chunks to sibling temp files `<file>.rustysteam-new` and records the relative paths in `.rustysteam-staging` in the install folder.
- `UpdateStaging::Drop` does not delete temp files. On pause, failure or a crash the staged files and journal stay on disk.
- When an update starts again, `prepare_update_file` reuses chunks already present in the `.rustysteam-new` file (verifying size, CRC and SHA-1), copies chunks from the old file when they still match and downloads only the missing chunks.
- At commit, a transaction journal (`.rustysteam-update.json`) swaps every file, keeping `.rustysteam-old` backups until all swaps succeed. `recover_update_transaction` rolls back or finishes an interrupted commit at startup.
- Cancelling an update, a failed update that ends in `UpdateEnded { failed }`, or restoring a paused update that cannot continue calls `steam_install::discard_update_staging` in `steam-backend/src/install/actor.rs`. Same-manifest install resume (plain download pause/resume) uses the same temp files.
- Workshop item updates use `install_depot_staged` into a separate staging location and swap on completion.

## Store region and currency

- `steam-store/src/country.rs` holds a static table of supported countries (`StoreCountry { code, name, currency }`), mapped to Steam's country code (`cc`) and a fixed currency per country. `default_country()` is `BE` (EUR).
- The active country is process-global (`set_country`/`country`); `currency()` derives from it. `steam-ui` never calls `steam-store` directly, so `steam-backend` re-exports the helpers.
- Every Store HTTP request that depends on region passes `cc = country()` and `l = english`: search, browse, featured, app details/listing, more-like, reviews, guides. `browse_params_for` exists so tests can check parameters for a specific country.
- `AppSettings.store_country` persists the choice. `Command::SetStoreCountry` normalizes the code, saves settings, clears `pending_store_http`, drops the in-flight Store HTTP task (`store_http_task = None`) so stale results from the old region are never emitted, and emits `Event::StoreCountryChanged`.
- On the UI side, `Store::State::reset_for_region()` clears region-dependent data and returns the commands needed to reload the current view (detail, wishlist, search, browse or featured). The UI sends those commands after changing the region.
- Store prices prefer the formatted strings Steam returns with the `cc` parameter; `format_money` is the fallback and handles EUR, USD, GBP, zero-decimal currencies (KRW, JPY, VND, IDR, CLP, COP) and `CODE amount` for the rest.

## Avatars

- Friends and the own account get avatar URLs from two sources:
  - Persona state (`CMsgClientPersonaState`) carries `avatar_hash`; `profile::avatar_from_hash` turns it into `https://avatars.steamstatic.com/<hex>_medium.jpg`.
  - `Player.GetPlayerLinkDetails#1` (`profile::fetch_avatar_urls`) fills gaps in batches of 64 for accounts whose persona state had no hash.
- `SocialState` stores `Friend.avatar_url` and `my_avatar_url`. `missing_avatar_ids` returns at most one batch of IDs that still have no URL and were not requested before this session (`avatars_tried`), so unknown accounts do not cause repeated lookups. `apply_avatars` applies the result and emits a fresh `FriendsSnapshot` when something changed.
- The social poll (`social.rs`) requests missing avatars after the persona request and returns them in `SocialEnd.avatars`.
- The UI keeps `my_avatar_url`, `avatar_paths` (URL → cached file), `avatars_requested` and `avatars_failed`. `ensure_avatar_images` asks the backend's image cache (`Command::StoreImage`) for every known avatar not yet on disk. `on_avatar_image` stores the path when `StoreEvent::Image` arrives. Clearing the cache resets these maps and requests everything again.
- `widgets/avatar.rs` exposes `avatar` (initials) and `avatar_photo` (cached image with circular crop and presence dot). Friends list rows, chat header, own sidebar chip and the Settings account card use `avatar_photo`; the friend profile panel keeps its existing profile image path.

## UI structure

- `steam-ui/src/app.rs` holds `App`, `Message` and `update`; `app/` splits views (`views.rs`), event handling (`handlers.rs`), screen-specific handlers (`screen_handlers.rs`), actions and profile popup helpers. `handle_backend` returns a `Task<Message>` so window show/hide actions can follow backend events.
- Screens live in `steam-ui/src/screens/` and keep their own state. Navigation is `NavDestination`; Big Picture is a separate shell sharing the same screen state.
- Theme tokens and styles are in `theme.rs`; motion curves and durations in `motion.rs` and `widgets/motion.rs`. Animations are driven by `Message::Frame` while `is_animating` reports true.
- Profile popup: rendered as a layer over the sidebar. While it is open (not closing), a transparent scrim over the sidebar and another scrim over the content area (offset by the sidebar width) close it on press (`Message::ProfileToggle`). The popup itself wraps its content in `mouse_area(...).on_press(Message::ProfileNoop)` so empty clicks inside do not close it; buttons inside still receive their own presses.
- Speed limit slider: `SpeedLimitChanged` updates the local value immediately for a smooth drag and starts a 450 ms debounce task. Only `Message::SpeedLimitSettled(limit)` sends `Command::SetSpeedLimit` to the backend, and only when the limit still matches the latest value.
- Workshop browse responses echo `sort` and `search` from the request. `screens/workshop.rs` ignores a `Browse` event whose `sort`/`search` do not match the current selection, so a late answer for an older sort or search cannot overwrite the list.
- Big Picture keyboard/gamepad input is polled via `gilrs` every 33 ms while Big Picture is visible; the same `Message` handlers as desktop are reused. `app/gamepad.rs` maps face and shoulder buttons on press and reads the D-pad and left stick from the cached gamepad state (`direction`, stick threshold 0.55). A held direction fires once, then repeats after 450 ms and every 120 ms (`NavRepeat`); `enter_big_picture` resets that timer. Store page and Screenshots leave Big Picture and open the desktop views.
- A game started with `Command::Launch` hides the window to the tray when `Event::Launched` arrives (`App::hide_for_game` installs the tray icon first). `Event::Stopped` restores the window when it was hidden for that game (`App::show_window`), including Big Picture fullscreen. Opening from the tray clears the auto-hide marker so stopping the game does not pop the window again. Games started with **Launch via Steam** are not tracked because the backend does not own that process.
- `widgets/flow.rs` is a wrapping row used by settings chips and other variable-width groups.

## Application icon and installer

- `crates/steam-ui/assets/tray.rgba` is the 64×64 RGBA source for the window icon, tray icon and application icon.
- `crates/steam-ui/assets/app.ico` and `installer/RustySteam.ico` contain PNG-compressed entries at 16, 24, 32, 48, 64, 128 and 256 px, downscaled with alpha-weighted averaging from `tray.rgba`.
- `crates/steam-ui/build.rs` runs only for `windows` targets with the `msvc` environment. It looks for `rc.exe` in `RC`, on `PATH`, then in Windows Kits 10 (`ProgramFiles(x86)`/`ProgramFiles`), writes a small `.rc` into `OUT_DIR`, compiles it and passes the `.res` to the linker with `cargo:rustc-link-arg`. If `rc.exe` is missing, the build prints a warning and continues without an embedded icon (the runtime window icon still comes from `tray.rgba`).
- `installer/RustySteam.iss` uses `RustySteam.ico` for Setup (`SetupIconFile`) and the Start Menu/desktop shortcuts (`IconFilename`), and the EXE for `UninstallDisplayIcon`. The default version is `1.0.0`; AppVeyor passes the `steam-ui` Cargo version with `/DMyAppVersion=...`. Upgrades keep settings, caches and games in other folders.
- AppVeyor (`appveyor.yml` at the root) builds on Visual Studio 2022 with Rust 1.90.0, downloads `protoc` 27.1 and checks its SHA-256, builds `steam-ui` in release with `--locked`, builds the installer with Inno Setup 6, writes `SHA256SUMS.txt` and keeps `dist\*` as artifacts. There's no separate test job in CI (the full build alone runs close to AppVeyor's per-job time limit) — run `cargo test --workspace --locked` locally before releasing.

## Build and test

```powershell
cargo build --release --locked -p steam-ui
cargo test --workspace --locked
```

- MSRV is Rust 1.90 (`rust-version` in the root `Cargo.toml`). CI uses exactly 1.90.0.
- `protoc` 27.1 must be on `PATH` or set in `PROTOC`.
- `cargo test --workspace --locked` covers protocol parsing, crypto, manifests, install/update transactions, Store HTML/JSON parsing and region formatting, Workshop, backend helpers and UI state logic. There are no browser or network tests against live Steam.
- Some tests use global process state (the Store country). Tests that need a specific region should call `set_country` and restore it, or use the `_for` variants with an explicit country code.

## Known limitations in the code

- Store pages and error strings are English; there is no UI localization yet.
- Inno Setup signing, code signing and an automatic self-updater are outside the repository. The About card opens the release/installer page.
- Only Windows is supported at runtime; other targets compile only parts of the code (the tray, DPAPI session store, screenshot capture and gamepad polling are `cfg(windows)` or stubbed).
- A Steam account and live Steam servers are needed to exercise login, friends, Store, Workshop, Cloud and installs end to end.
