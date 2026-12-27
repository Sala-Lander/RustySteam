# RustySteam

RustySteam is a free Steam client for Windows. It is written in Rust and it is one native app. There is no browser engine inside, and the official Steam client does not need to run.

> **Status: work in progress.** RustySteam is not ready for daily use. Many things work, but some games and some Steam features do not. Use it at your own risk.

RustySteam is not made by Valve and has no link to Valve. Steam is a trademark of Valve Corporation.

## What can it do?

### Sign in
- Sign in with your Steam account name and password.
- **Sign in with QR code**: scan the code with the Steam mobile app to sign in without a password.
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
- Browse by genre, tag or feature (for example Strategy, Co-op or Single-player) with chips on the Store home. Results load 50 at a time with **Show more**.
- A game page also shows **More like this** (games Steam recommends to players of this game) and **Community guides** from Steam Community. DLC cards open their own Store page.
- A game page like the Steam page: on the left the media bar with the trailer first and then the screenshots, with a thumbnail strip and arrows; on the right the game image, short description, review score, release date, developer, publisher, genres and platforms. A trailer opens in your browser. The description shows clean paragraphs, headings and bullet points; system requirements show clean label / value rows. Below that: price, discount, DLC cards with name and price, news and reviews.
- A clear **In Library** badge on games that are already on your account.
- News and patch notes (BBCode/HTML cleaned to plain text), plus the review score and top user reviews.
- **Add to Library** for free games. RustySteam claims the free licence over the Steam connection and refreshes your library.
- **Activate a Product on Steam** opens a dialog for product keys (CD keys), with clear feedback for success and Steam error codes.
- Wishlist: add or remove games with the heart on cards and game pages, see the wishlist with the **Wishlist** button, and load it from your Steam account.
- **Buy on Steam** and **Open in Browser** open the game page in your default browser. Payment stays in the browser; RustySteam does not handle payments.
- Store images are cached in memory and on disk.
- The wishlist loads from your Steam account, also when your Steam profile is private. It loads 24 games at a time; **Show more** adds the next 24. Games without a Store page (for example soundtracks) are skipped.

### Steam Workshop
- Workshop tab in the sidebar. It opens a list of your games (installed games first) and you pick the game yourself. The **Games** button at the top goes back to that list. The **Workshop** button on a game page opens the Workshop of that game.
- Browse the Workshop of a game by Popular, Most subscribed, Newest or Collections, search it, and load more pages.
- Browse, Subscribed and Installed share one bar with the three tabs and a search field. The Browse list shows a featured collection banner when the list has a collection, sort chips and a three-column card grid (one or two columns on a small window) with status badges for Installed, Subscribed, Update available and a running download. The Subscribed and Installed lists use the same card grid.
- An item page has a back button with a breadcrumb, a large preview with a thumbnail gallery, an About card, and a right panel with the actions (Download, Update, Update now, Reinstall, Pause, Resume, Cancel, Subscribe, Unsubscribe, Remove, Vote up, Subscribe to all), your copy, facts and the item id. Below it are the collection the item belongs to, More like this and the comments.
- Vote up on an item (a second click takes the vote back). The item page shows the comment thread from Steam Community and lets you post a comment.
- A collection shows its items and has a **Subscribe to all** button that subscribes to every item in it.
- **Subscribe** and **Unsubscribe** work on your real Steam account. The **Subscribed** list shows the items you follow for that game.
- **Download** puts the files of an item in `workshop/content/<app>/<item>` in the library folder of the game, next to the game folder (for a game from a Steam library: `steamapps/workshop/content/<app>/<item>`). Workshop downloads use the same download servers, depot key and manifest as game installs: the item's manifest comes from the game's Workshop depot (`depots.workshopdepot`, or the app id when the game has none).
- Old single-file items download from their Steam URL.
- **Update** appears when Steam has a newer manifest of an item. **Download** builds the new version next to the old one and replaces it when it is complete.
- Each download shows progress, can be paused, resumed and cancelled, and keeps its progress when you open another game. One Workshop item downloads at a time. Up to six preview images load at the same time; a card shows a spinner while its preview loads and "No preview" when Steam has none.
- Installed items are listed in the **Installed** view and recorded in `workshop/appworkshop_<app>.acf` in Valve's format. Entries of the official Steam client are kept. **Remove** deletes the files and the record entry.
- The game must be fully installed (with RustySteam or the Steam client) before you can download Workshop items for it.

### Install and download
- Downloads games from the Steam download servers.
- You can pick the install folder. The default is `Downloads\Games`.
- Queue: one game downloads at a time. You can move a queued game up or down.
- Pause, resume or cancel a download. A paused download continues where it stopped.
- Speed limit in Settings, with an optional schedule: a lower limit between two hours of the day (the window can run past midnight).
- Clear error messages when a download or a launch fails, with a hint for common causes.
- **Check files**: finds broken or missing files and downloads them again.
- **Updates**: when you sign in, RustySteam checks your installed games for a newer version on Steam. A game with an update gets an **Update** button. The update downloads only the parts of the game that changed. You can pause, resume or cancel an update, like a normal download.
- Updates work for games that RustySteam installed. Games from the official Steam client are updated by Steam itself.

### Play
- Starts a game from the library, and stops it again from RustySteam.
- Extra launch options per game (Properties > General).
- **Launch via Steam**: for games that use the Steam library (`steam_api64.dll` or `steam_api.dll`). RustySteam asks the official Steam client on this PC to start the game. Use this for online play, invites, the Steam overlay and anti-cheat. It works only when the official Steam client is installed and has its own copy of the game.

### Cloud saves
- Shows the Steam Cloud files of a game with the size and date of the local and cloud copy, and says what a sync will change.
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
- **Profile** shows the Steam profile of a friend: avatar, status, privacy, member since, location, game count, total hours and most played games.
- **Block** and **Unblock** block a friend on Steam. Blocked friends are listed at the bottom of the friend list.
- In game details: rich presence lines and the game server of a friend are shown in the chat header.
- **Group chats** tab: make a group chat with your friends, open your group chats, read and send messages, invite friends and leave a group.
- A notification bell in the sidebar shows friend-online, achievement, download-done and game-update notices.

### Screenshots
- Screenshots tab in the sidebar: pick a game and view its local screenshots from RustySteam (`Pictures\RustySteam\<app>`) and from the official Steam client, with a big viewer and thumbnails.
- Press **F12** while a game is running (Windows) to save a PNG of the screen in `Pictures\RustySteam\<app>`.

### Settings and window
- Dark Material Design look, with a choice of accent color.
- **Minimize to tray**: the close button hides the app in the tray. Click the tray icon to open it again.
- **Start with Windows**: RustySteam opens when you sign in to Windows.
- **Clear cache**: removes saved cover art, game info, Store images and icons. They come back when needed.
- **Developer mode**: shows the Unlock and Lock buttons on achievements. It is off by default.
- **About** (Settings): shows the app version, checks GitHub Releases for a newer RustySteam version and opens the installer or release page in your browser.
- **Report a bug** (Settings > About): opens the GitHub issue page. **Open logs folder** opens the folder with `rustysteam.log`. The app writes start-up lines and crash (panic) details to that file, so you can attach it to a bug report. The log file is in `%LOCALAPPDATA%\RustySteam\logs`.

## What does not work (yet)

- Only Windows is supported. The code compiles on other systems for development, but the app is made for Windows.
- The Store cannot buy games inside the app: **Buy on Steam** opens the game page in your browser.
- There is no voice chat.
- Screenshots can be saved with F12 and viewed, but cannot be uploaded to Steam.
- Group chat, voting, comments and collections, friend profiles, blocking and the notification bell are new and not tested against a live Steam account yet.
- Games with strong anti-cheat or online features usually do not work with the Play button of RustySteam. Use **Launch via Steam** or the official Steam client for those games.
- Not every game has been tested. Some games may fail to download or start.
- Updates are not automatic. RustySteam checks for updates when you sign in, and you start an update with the Update button.
- An update cannot be paused. You can stop it, and then start it again to finish it.
- There is no published release yet. The installer script (`installer/RustySteam.iss`) and the release workflow are in the repository, but no one has built or signed a release yet. For now you have to build the app from source.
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

The installer uses `installer/RustySteam.iss` (Inno Setup).

## Project status

RustySteam is a hobby project. It grows step by step.

- [x] Steam protocol messages
- [x] Crypto and connection to the Steam servers
- [x] Sign in with password and Steam Guard
- [x] Download content: servers, depot manifests, chunks, decrypt and verify
- [x] Install to disk, resume, updates and `.acf` manifest
- [x] Start a game
- [x] Desktop app with iced: login, library, downloads, settings, tray
- [x] Friends and chat, friend profiles, group chats, blocking and notifications
- [x] Screenshots: save with F12 and view local screenshots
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
