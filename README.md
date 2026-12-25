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

### Store
- Native Steam Store tab in the sidebar, with the same dark cards and badges as the rest of the app.
- Search the Store: results load 50 at a time and **Show more** adds the next 50, up to all results Steam reports.
- Browse the featured categories: specials, top sellers, new releases and coming soon.
- A game page with header image, screenshots, description, developer, publisher, platforms, system requirements, price, discount and DLC list.
- A clear **In Library** badge on games that are already on your account.
- News and patch notes (BBCode/HTML cleaned to plain text), plus the review score and top user reviews.
- **Add to Library** for free games. RustySteam claims the free licence over the Steam connection and refreshes your library.
- **Activate a Product on Steam** opens a dialog for product keys (CD keys), with clear feedback for success and Steam error codes.
- Wishlist: add or remove games with the heart on cards and game pages, see the wishlist with the **Wishlist** button, and load it from your Steam account.
- **Buy on Steam** and **Open in Browser** open the game page in your default browser. Payment stays in the browser; RustySteam does not handle payments.
- Store images are cached in memory and on disk.
- The wishlist loads from your Steam account, also when your Steam profile is private. It loads 24 games at a time; **Show more** adds the next 24.

### Steam Workshop
- Workshop tab in the sidebar for the game selected in your library, plus a **Workshop** button on each game page.
- Browse the Workshop of a game by Popular, Most subscribed or Newest, search it, and load more pages.
- **Subscribe** and **Unsubscribe** work on your real Steam account. The **Subscribed** list shows the items you follow for that game.
- **Download** puts the files of an item in `workshop/content/<app>/<item>` in the library folder of the game, next to the game folder (for a game from a Steam library: `steamapps/workshop/content/<app>/<item>`). Workshop downloads use the same download servers, depot key and manifest as game installs: the item's manifest comes from the game's Workshop depot (`depots.workshopdepot`, or the app id when the game has none).
- Old single-file items download from their Steam URL.
- **Update** appears when Steam has a newer manifest of an item. **Download** builds the new version next to the old one and replaces it when it is complete.
- Each download shows progress and can be cancelled. One Workshop item downloads at a time.
- Installed items are listed in the **Installed** view and recorded in `workshop/appworkshop_<app>.acf` in Valve's format. Entries of the official Steam client are kept. **Remove** deletes the files and the record entry.
- The game must be fully installed (with RustySteam or the Steam client) before you can download Workshop items for it.

### Install and download
- Downloads games from the Steam download servers.
- You can pick the install folder. The default is `Downloads\Games`.
- Queue: one game downloads at a time. You can move a queued game up or down.
- Pause, resume or cancel a download. A paused download continues where it stopped.
- Speed limit in Settings.
- **Check files**: finds broken or missing files and downloads them again.
- **Updates**: when you sign in, RustySteam checks your installed games for a newer version on Steam. A game with an update gets an **Update** button. The update downloads only the parts of the game that changed.
- Updates work for games that RustySteam installed. Games from the official Steam client are updated by Steam itself.

### Play
- Starts a game from the library, and stops it again from RustySteam.
- Extra launch options per game (Properties > General).
- **Launch via Steam**: for games that use the Steam library (`steam_api64.dll` or `steam_api.dll`). RustySteam asks the official Steam client on this PC to start the game. Use this for online play, invites, the Steam overlay and anti-cheat. It works only when the official Steam client is installed and has its own copy of the game.

### Cloud saves
- Shows the Steam Cloud files of a game and says what a sync will change.
- Syncs saves up to the cloud or down to your PC, or syncs one file.
- Lets you pick which copy wins when a file changed on both sides.
- Syncs your saves without asking: it downloads newer cloud saves before a game starts and uploads newer local saves after the game stops. The Cloud tab is for looking at the files and for conflicts.

### Achievements
- Shows the achievements of a game, with icons, names and descriptions.
- Shows the latest unlocked achievements on the game page in the library.
- Changing achievements is protected. Turn on **Developer mode** in Settings to show the Unlock and Lock buttons. Every change asks for confirmation first, because it changes your real Steam account and its unlock times. With Developer mode off, achievements are read-only.

### Friends and chat
- Friends list, with who is online and which game they play.
- Opens a chat, loads recent messages and sends new messages.
- Shows a counter for unread messages.

### Settings and window
- Dark Material Design look, with a choice of accent color.
- **Minimize to tray**: the close button hides the app in the tray. Click the tray icon to open it again.
- **Start with Windows**: RustySteam opens when you sign in to Windows.
- **Clear cache**: removes saved cover art, game info, Store images and icons. They come back when needed.
- **Developer mode**: shows the Unlock and Lock buttons on achievements. It is off by default.

## What does not work (yet)

- Only Windows is supported. The code compiles on other systems for development, but the app is made for Windows.
- There are no community pages, no friend profiles and no screenshots.
- The Store cannot buy games inside the app: **Buy on Steam** opens the game page in your browser.
- There is no voice chat and no group chat.
- Games with strong anti-cheat or online features usually do not work with the Play button of RustySteam. Use **Launch via Steam** or the official Steam client for those games.
- Not every game has been tested. Some games may fail to download or start.
- Updates are not automatic. RustySteam checks for updates when you sign in, and you start an update with the Update button.
- An update cannot be paused. You can stop it, and then start it again to finish it.
- There is no installer or release yet. You have to build the app from source.
- Workshop collections, voting and comments are not supported. A Workshop download cannot be paused; you can cancel it and start it again (it continues with the files already on disk).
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
- [x] Native Steam Store: search, game pages, news, reviews, free games, product keys and wishlist
- [x] Steam Workshop: browse, search, subscribe, download, update and remove items per game
- [ ] Full parity with the Steam client: some parts are done, most are not

## Where RustySteam keeps files

| File or folder | What is in it |
| --- | --- |
| `Downloads\Games` (default) | Games that RustySteam installed |
| `Downloads\Games\workshop\content\<app>\<item>` | Files of installed Workshop items |
| `Downloads\Games\workshop\appworkshop_<app>.acf` | Workshop record of installed items |
| `%LOCALAPPDATA%\RustySteam\settings.json` | Settings: tray, startup and launch options |
| `%LOCALAPPDATA%\RustySteam\art`, `details`, `achievements` | Cache: cover art, game info and icons |
| `%LOCALAPPDATA%\RustySteam\cloud` | Cloud save sync records |
| `%APPDATA%\RustySteam\cache\store` | Cache: Store images (capsules, headers, screenshots) |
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
| `steam-store` | Store HTTP endpoints, image cache, news, reviews, wishlist, free licences and product keys |
| `steam-workshop` | Workshop items over the PublishedFile service, the local Workshop layout and `appworkshop_<app>.acf`, item downloads |
| `steam-backend` | Does the real work for the app: login, library, installs, launch, friends, cloud, achievements, Store, Workshop |
| `steam-ui` | The desktop app (iced 0.14) |
| `steam-cli` | Small command-line test tool for developers |

Run the tests with:

```powershell
cargo test
```

The CLI (`cargo run -p steam-cli`) is a developer tool. It saves its login as plain text in `%APPDATA%\RustySteam\session.json`. Treat that file like a password. The desktop app uses the encrypted `ui_session.bin` instead.

## License

MIT. See [LICENSE](LICENSE).
