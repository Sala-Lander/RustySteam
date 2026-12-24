# RustySteam

RustySteam is a free Steam client for Windows. It is written in Rust and it is one native app. There is no browser engine inside, and the official Steam client does not need to run.

> **Status: work in progress.** RustySteam is not ready for daily use. Many things work, but some games and some Steam features do not. Use it at your own risk.

RustySteam is not made by Valve and has no link to Valve. Steam is a trademark of Valve Corporation.

## What can it do?

### Sign in
- Sign in with your Steam account name and password.
- Steam Guard is supported: a code from the app or e-mail, or a confirmation in the Steam mobile app.
- **Remember me** saves your login on this PC, so you do not have to type your password and code again next time.
- The saved login is a token, not your password. Windows encrypts it for your Windows user account. **Sign out** removes it.

### Library
- Shows the games on your account, with cover art, size, playtime and the date you last played.
- Search, filter and sort your games.
- Also shows the games that the official Steam client installed on this PC.
- Gives every game a page with the store info: developer, genre and description.

### Install and download
- Downloads games from the Steam download servers.
- You can pick the install folder. The default is `Downloads\Games`.
- Queue: one game downloads at a time. You can move a queued game up or down.
- Pause, resume or cancel a download. A paused download continues where it stopped.
- Speed limit in Settings.
- **Check files**: finds broken or missing files and downloads them again.

### Play
- Starts a game from the library, and stops it again from RustySteam.
- Extra launch options per game (Properties > General).
- **Launch via Steam**: for games that use the Steam library (`steam_api64.dll` or `steam_api.dll`). RustySteam asks the official Steam client on this PC to start the game. Use this for online play, invites, the Steam overlay and anti-cheat. It works only when the official Steam client is installed and has its own copy of the game.

### Cloud saves
- Shows the Steam Cloud files of a game and says what a sync will change.
- Syncs saves up to the cloud or down to your PC, or syncs one file.
- Lets you pick which copy wins when a file changed on both sides.
- Downloads newer cloud saves before a game starts.

### Achievements
- Shows the achievements of a game, with icons, names and descriptions.
- Shows the latest unlocked achievements on the game page in the library.
- Lets you unlock or lock an achievement. RustySteam then saves it to your Steam account.

### Friends and chat
- Friends list, with who is online and which game they play.
- Opens a chat, loads recent messages and sends new messages.
- Shows a counter for unread messages.

### Settings and window
- Dark Material Design look, with a choice of accent color.
- **Minimize to tray**: the close button hides the app in the tray. Click the tray icon to open it again.
- **Start with Windows**: RustySteam opens when you sign in to Windows.
- **Clear cache**: removes saved cover art, game info and icons. They come back when needed.

## What does not work (yet)

- Only Windows is supported. The code compiles on other systems for development, but the app is made for Windows.
- There is no store, no community pages, no friend profiles and no screenshots.
- There is no voice chat and no group chat.
- Games with strong anti-cheat or online features usually do not work with the Play button of RustySteam. Use **Launch via Steam** or the official Steam client for those games.
- Not every game has been tested. Some games may fail to download or start.
- There is no installer or release yet. You have to build the app from source.
- RustySteam is a third-party client, and Steam can see that you use it. Use it at your own risk.

## Build from source (Windows)

You need:
- Windows 10 or 11, 64-bit
- Rust with `rustup` (stable)
- Visual Studio C++ Build Tools, with "Desktop development with C++"
- CMake (only the first build needs it, to make `protoc`)

Build and start:

```powershell
cargo build --release -p steam-ui
.\target\release\steam-ui.exe
```

The first build takes several minutes. Later builds are fast. The Steam `.proto` files are compiled during the build, and `protoc` comes from `protobuf-src`, so you do not need to install Steam's tools.

## Project status

RustySteam is a hobby project. It grows step by step:

- [x] Steam protocol messages
- [x] Crypto and connection to the Steam servers
- [x] Sign in with password and Steam Guard
- [x] Download content: servers, depot manifests, chunks, decrypt and verify
- [x] Install to disk, resume, updates and `.acf` manifest
- [x] Start a game
- [x] Desktop app with iced: login, library, downloads, settings, tray
- [x] Friends and chat
- [x] Cloud saves
- [x] Achievements
- [ ] Full parity with the Steam client: some parts are done, most are not

## Where RustySteam keeps files

| File or folder | What is in it |
| --- | --- |
| `Downloads\Games` (default) | Games that RustySteam installed |
| `%LOCALAPPDATA%\RustySteam\settings.json` | Settings: tray, startup and launch options |
| `%LOCALAPPDATA%\RustySteam\art`, `details`, `achievements` | Cache: cover art, game info and icons |
| `%LOCALAPPDATA%\RustySteam\cloud` | Cloud save sync records |
| `%APPDATA%\RustySteam\ui_session.bin` | Saved login token, encrypted by Windows |

## For developers

The project is a Cargo workspace. The UI never talks to Steam directly: it sends commands to `steam-backend` and receives events back.

| Crate | What it does |
| --- | --- |
| `steam-protos` | Steam `.proto` files and the generated Rust types |
| `steam-crypto` | RSA key exchange, AES channel crypto and the universe key |
| `steam-cm` | Connection to the Steam CM servers: discovery, WebSocket, framing |
| `steam-auth` | Password encryption, Steam Guard, login tokens |
| `steam-session` | One signed-in Steam session |
| `steam-vdf` | Valve's VDF / KeyValues format, text and binary |
| `steam-content` | Content servers, depot manifests, chunks, decompress and verify |
| `steam-install` | Write game files to disk, resume, verify, `.acf` manifests |
| `steam-launch` | Read the launch config of a game and start the process |
| `steam-backend` | Does the real work for the app: login, library, installs, launch, friends, cloud, achievements |
| `steam-ui` | The desktop app (iced 0.14) |
| `steam-cli` | Small command-line test tool for developers |

Run the tests with:

```powershell
cargo test
```

The CLI (`cargo run -p steam-cli`) is a developer tool. It saves its login as plain text in `%APPDATA%\RustySteam\session.json`. Treat that file like a password. The desktop app uses the encrypted `ui_session.bin` instead.

## License

MIT. See [LICENSE](LICENSE).
