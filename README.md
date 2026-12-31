# RustySteam

**A fast, free and native Steam desktop client for Windows.**

RustySteam lets you sign in to your Steam account, manage your library, download and update games, use the Steam Store and Workshop, play with friends and much more. It is a single native app written in Rust: there is no browser engine inside, and the official Steam client does not need to be running.

> **Version 1.0** · Windows 10/11 (64-bit) · Free and open source (MIT)

RustySteam is not made by Valve and has no link to Valve. Steam is a trademark of Valve Corporation.

---

## Contents

- [Why RustySteam?](#why-rustysteam)
- [Quick start](#quick-start)
- [Features](#features)
  - [Sign in](#sign-in)
  - [Library](#library)
  - [Store](#store)
  - [Downloads and updates](#downloads-and-updates)
  - [Playing games](#playing-games)
  - [Big Picture](#big-picture)
  - [Friends and chat](#friends-and-chat)
  - [Steam Workshop](#steam-workshop)
  - [Cloud saves](#cloud-saves)
  - [Achievements](#achievements)
  - [Screenshots](#screenshots)
  - [Settings and personalization](#settings-and-personalization)
- [Good to know](#good-to-know)
- [Safety and privacy](#safety-and-privacy)
- [Where RustySteam keeps files](#where-rustysteam-keeps-files)
- [Troubleshooting](#troubleshooting)
- [System requirements](#system-requirements)
- [For developers](#for-developers)
- [License](#license)

---

## Why RustySteam?

- **Lightweight and fast.** One native app, no embedded browser, no background services you did not ask for.
- **Familiar and clear.** A dark, calm design with a sidebar, big cover art and smooth animations.
- **Everything in one place.** Library, Store, Workshop, downloads, friends, cloud saves, achievements and screenshots share the same window.
- **Real Steam downloads.** Games are fetched from Steam's own download servers, installed to the folder you choose and verified file by file.
- **Updates that pick up where they stopped.** Pause an update, close the app, come back later and RustySteam continues with the parts it already downloaded.
- **Store in your region.** Pick your country in Settings and the Store shows prices and availability in that region and currency.
- **In control of your account.** Read-only mode is on by default, so nothing can change your Steam account until you turn it off.
- **Your games, your rules for launching.** Play games directly, add launch options per game, or hand a game to the official Steam client when it needs Steam's online features.
- **Free and open.** MIT-licensed source code, transparent logging and a built-in diagnostics export for bug reports.

## Quick start

1. Download and run `RustySteam-Setup-<version>.exe` (or build the app from source; see [For developers](#for-developers)).
2. Sign in with your Steam account name and password, or scan the QR code with the Steam mobile app.
3. Choose your install folder on first use, or keep the default `Downloads\Games`.
4. Pick a game in your Library and press **Install** or **Play**.

Your login can be remembered on this PC. RustySteam stores a login token, not your password, and Windows encrypts it for your Windows user account.

---

## Features

### Sign in

- Account name and password, with full **Steam Guard** support (app code, e-mail code or mobile confirmation).
- **QR sign-in**: scan the code with the Steam mobile app and you are in, no password needed.
- **Remember me** keeps you signed in on this PC. **Sign out** removes the saved login.
- Clear messages for wrong passwords, expired codes, connection problems and Steam maintenance.

### Library

- All games on your account with cover art, size, playtime and the date you last played.
- Also shows games installed by the official Steam client on this PC.
- Search, sort and filter your games.
- Every game has a detail page with developer, genre, description, achievements and quick actions (Install, Play, Update, Check files, Uninstall, Properties).

### Store

- Native Steam Store with the same dark cards and badges as the rest of the app.
- Search the Store, browse featured categories (specials, top sellers, new releases, coming soon) and browse by genre, tag or feature such as Strategy, Co-op or Single-player.
- Results load 50 at a time; **Show more** adds the next page.
- Rich game pages: media bar with trailer and screenshots, description, review score, release date, developer, publisher, genres, platforms, price and discount, DLC cards, news and patch notes, user reviews, **More like this** and **Community guides**.
- **Wishlist**: add or remove games with the heart, see your wishlist in one place and load it from your Steam account (also when your Steam profile is private).
- **Add to Library** claims free games on your account.
- **Activate a Product** lets you redeem a product key (CD key) with clear feedback.
- **Buy on Steam** and **Open in Browser** open the game page in your default browser. Payments always happen on Steam's website; RustySteam never handles payment details.
- **Region and currency**: choose your country under **Settings → Store** and the Store uses that region's prices, discounts and availability. The Store text stays in English.
- Store images are cached, so pages open quickly the next time.

### Downloads and updates

- Downloads go directly from Steam's download servers, to the folder you pick.
- **Queue**: one download at a time, with a clear progress view. Move queued games up or down.
- **Pause, resume and cancel** downloads at any time. A paused download continues where it stopped.
- **Speed limit** with a slider from Unlimited down to 100 MB/s, plus an optional schedule that applies a lower limit between two hours of the day (the window may run past midnight).
- **Check files** finds damaged or missing files and downloads only what is needed.
- **Game updates**: RustySteam checks your installed games for newer versions when you sign in. An update downloads only the parts that changed, and the game stays on its old version until the update is complete.
- **Pausing an update is safe.** Staged files are kept on disk. When you resume, RustySteam reuses every part that is still valid and downloads only the rest. Cancelling an update cleans up the staged files.
- Works for games installed by RustySteam. Games from the official Steam client are updated by Steam itself.

### Playing games

- **Play** starts a game directly from RustySteam, and **Stop** closes it again.
- **Launch options** per game (Properties → General), for example `-windowed -novid`.
- **Launch via Steam** for games that ship the Steam library (`steam_api64.dll` / `steam_api.dll`): RustySteam asks the official Steam client on this PC to start the game. Use this for online play, invitations, the Steam overlay and games with anti-cheat. It requires the official Steam client with its own copy of the game.
- **Hands-free tray**: when you press **Play**, RustySteam hides to the notification area while the game runs. When the game stops or exits, the window comes back. **Launch via Steam** is not tracked, because Steam starts that game.

### Big Picture

- A full-screen, console-style mode for a TV or couch, with large tiles and controller-friendly navigation.
- Home (last played and recent games), Library, game page, Downloads and Workshop.
- The game page ends with an **About this game** panel that shows the description over the background art.
- The Workshop tab opens a game picker with All games / Installed / Not installed filters and image cards when no game is chosen. Use the **Games** chip to switch to another game later.
- Navigate with arrow keys, the gamepad D-pad or the left stick (hold to repeat), accept with Enter or A, go back with Esc or B, switch tabs with Tab or the shoulder buttons (LB / RB), and leave with Esc or Start.
- The **Store page** and **Screenshots** buttons on a game page leave Big Picture and open the desktop screen.
- Shares the same library, downloads and Workshop data as the desktop screens.

### Friends and chat

- Friends list with presence (Online, Away, Do not disturb, Invisible, Offline), the game a friend is playing, rich presence lines and the game server they are on.
- **Profile photos** load for you (bottom-left corner and Settings) and for friends in the list, chat header and profile panel.
- One-to-one chat: recent messages load automatically, new messages send over the Steam connection, and unread counts are shown.
- **Profile** shows a friend's avatar, status, privacy, member since, location, game count, total hours and most played games.
- **Block** and **Unblock** friends on Steam; blocked friends appear at the bottom of the list.
- **Group chats**: create a group, open your groups, read and send messages, invite friends and leave a group.
- Pick your own status in the profile menu. RustySteam sends it to Steam again after a reconnect or restart.
- **Notification bell** for friend-online, achievement, download-done, game-update and chat notices.

### Steam Workshop

- Open the Workshop tab in the sidebar, or jump to a game's Workshop from its game page.
- The game picker shows image cards with search and All games / Installed / Not installed filters. Installed games come first.
- Browse by Popular, Most subscribed, Newest or Collections, search, and load more pages.
- **Subscribed** and **Installed** views per game, with badges for Installed, Subscribed, Update available and downloading.
- Item pages with preview gallery, description, facts, your copy, comments, votes and collection information.
- **Subscribe**, **Unsubscribe**, **Vote up**, **Post comment** and **Subscribe to all** for collections, all on your real Steam account.
- **Download, pause, resume, cancel, update, reinstall and remove** items. Files go to `workshop/content/<app>/<item>` next to the game, in Valve's normal layout.
- Downloads use the same Steam content servers, depot key and manifest as game installs. Old single-file items download from their Steam URL.
- An item with a newer manifest shows **Update**; the new version is built next to the old one and swapped in when complete.
- Installed items are recorded in `appworkshop_<app>.acf`; entries from the official Steam client are kept.

### Cloud saves

- Shows the Steam Cloud files of a game with local and cloud size and date, and explains what a sync will change.
- Sync saves up or down, or sync one file, and choose the winning copy when both sides changed.
- **Automatic sync**: newer cloud saves download before a game starts, and newer local saves upload after it stops. The Cloud tab is for inspecting files and resolving conflicts.
- Cloud files encrypted by the official Steam client are shown with a clear message and are never overwritten.

### Achievements

- View a game's achievements with icons, names, descriptions and unlock times; the latest unlocks also show on the game page.
- Changing achievements is off by default. Turn on **Developer mode** in Settings to show Unlock and Lock buttons.
- Turning on Developer mode asks for confirmation, and every achievement change asks again, because it changes your real Steam account. This protects against mistakes; it is not a password. **Read-only mode** is the separate guard for account changes.

### Screenshots

- Screenshots tab with a large viewer and thumbnails for screenshots taken by RustySteam (`Pictures\RustySteam\<app>`) and by the official Steam client.
- Press **F12** while a game is running (Windows) to save a PNG of the screen.

### Settings and personalization

- Dark Material-inspired design with a choice of accent color.
- **Advanced settings**: the button at the top right shows or hides the extra cards: download schedule, Steam connection, cache and developer mode.
- **Store**: region and currency picker (see [Store](#store)).
- **Connection** (advanced): one HTTP or SOCKS5 proxy for all RustySteam traffic, plus direct IP ranges that bypass the proxy for the Steam connection. Leave the proxy empty for a direct connection.
- **Minimize to tray**: the close button hides RustySteam in the notification area; click the tray icon to bring it back. RustySteam also hides to the tray while a game started with **Play** runs and returns when the game stops.
- **Start with Windows**: open RustySteam when you sign in to Windows.
- **Clear cache** (advanced): removes cached cover art, game info, Store images and icons; they return when needed.
- **Read-only mode** (on by default, under Account changes): blocks everything that changes your Steam account or sends data to other people, including achievements, claiming free games, product keys, wishlist changes, Workshop subscriptions, votes, comments, chat, group changes and blocking friends. Downloading, installing, playing, cloud saves, changing your own status and local settings keep working.
- **Developer mode** (advanced): shows achievement Unlock and Lock buttons. Off by default and asks for confirmation first.
- **About**: app version, update check via GitHub Releases (with the installer's SHA-256 when GitHub publishes it), UI toolkit, a link to the maker **Sala_Lander** on GitHub, **Report a bug** and **Open logs folder**.
- **Diagnostics export**: one zip with recent logs and a state summary. The summary has no account name, token or folder paths; log files can contain your persona name and local folder paths.

---

## Good to know

RustySteam 1.0 is ready to use, but it is still an independent client. Keep these points in mind:

- **Windows only.** RustySteam is built for Windows 10 and 11 (64-bit). The code compiles on other systems for development, but the app is made for Windows.
- **Not a replacement for every Steam feature.** There is no voice chat, no in-app purchase screen, no game streaming and no screenshot upload to Steam Community.
- **Payments stay on Steam's website.** **Buy on Steam** opens the game page in your browser.
- **Online games and anti-cheat.** Many online games and games with strict anti-cheat need the official Steam client. Use **Launch via Steam** for those, or play them through the official client.
- **Not every game is tested.** Some games may fail to download or start; the error message and log file help you report it.
- **Updates are manual.** RustySteam checks for game updates when you sign in; you start each update with the **Update** button. You can pause, resume or cancel an update.
- **Encrypted cloud saves.** Files encrypted by the official Steam client cannot be read or written by RustySteam. Turn off Steam Cloud encryption for that game in the official client to sync it here.
- **Workshop preparation is short but not pausable.** While RustySteam fetches an item's depot key and manifest, the item shows **Preparing…** and only **Cancel** is offered. After that, download, pause and resume work as usual.
- **Achievement Developer mode is a guard, not a lock.** It prevents accidental changes. Anyone who can use your signed-in app can turn it on; use Read-only mode as the separate account guard.
- **Big Picture and newer social features.** Gamepad input is implemented, but a real controller and some social features may need feedback from your setup. Bug reports with the log file are welcome.
- **Updates to RustySteam itself are manual.** The About card checks GitHub Releases and opens the installer page; it does not replace the app silently.
- **You use a third-party client at your own risk.** Steam can see that you use RustySteam. RustySteam is not affiliated with Valve.

## Safety and privacy

- **Your password is never stored.** With **Remember me**, RustySteam saves a login token in `%APPDATA%\RustySteam\ui_session.bin`, encrypted by Windows for your user account. **Sign out** deletes it.
- **Read-only by default.** Account-changing actions stay blocked until you turn Read-only mode off in Settings.
- **No telemetry.** RustySteam does not send usage data anywhere. It only talks to Steam and to GitHub Releases for app update checks (at startup and when you press **Check for updates**).
- **Logs for troubleshooting.** Log files contain events and error messages, never passwords, codes or session tokens. They can contain your Steam persona name and local folder paths; review them before sharing. **Open logs folder** and **Diagnostics export** in Settings make bug reports easy.
- **One proxy setting.** If you use a proxy, the same proxy carries all RustySteam traffic (Steam connection, downloads, Store, Workshop, Cloud, artwork and update checks).

## Where RustySteam keeps files

| Location | What is stored there |
| --- | --- |
| `Downloads\Games` (default, changeable) | Games installed by RustySteam |
| `Downloads\Games\workshop\content\<app>\<item>` | Files of installed Workshop items |
| `Downloads\Games\workshop\appworkshop_<app>.acf` | Record of installed Workshop items |
| `%LOCALAPPDATA%\RustySteam\settings.json` | Settings: region, speed limit, proxy, install folder, appearance, read-only, developer mode, status, launch options |
| `%LOCALAPPDATA%\RustySteam\downloads.json` | Download queue and unfinished downloads |
| `%LOCALAPPDATA%\RustySteam\art`, `details`, `achievements` | Caches: cover art, game info and icons |
| `%LOCALAPPDATA%\RustySteam\cloud` | Cloud save sync records |
| `%LOCALAPPDATA%\RustySteam\logs` | Log files (up to three days) |
| `%APPDATA%\RustySteam\cache\store` | Store image cache (capsules, headers, screenshots) |
| `%APPDATA%\RustySteam\ui_session.bin` | Saved login token, encrypted by Windows |

Removing the app keeps your settings, caches and games in other folders, so reinstalling or updating keeps your login and saves.

## Troubleshooting

- **A game does not start.** Press **Report a bug** in Settings → About and attach the log file from **Open logs folder**. For games that need Steam's online services or anti-cheat, try **Launch via Steam**.
- **A download fails.** Check your internet connection or proxy in Settings → Connection, then try **Check files** or start the download again. Unfinished downloads resume after you sign in.
- **Prices are in the wrong currency.** Open **Settings → Store** and choose your country. Prices and availability come from that region's Steam Store.
- **The Store shows an error.** Steam may be busy or your connection may be blocked; try again in a moment, or check your proxy settings.
- **Update check says a new version exists but you cannot download it.** Open the release page from the About card in your browser and download the installer there.
- **Logs.** Settings → About → **Open logs folder** opens `%LOCALAPPDATA%\RustySteam\logs`. Attach the newest file to a bug report.

## System requirements

- Windows 10 or Windows 11, 64-bit
- An internet connection
- A Steam account
- About 300 MB of disk space for the app, plus space for your games

## For developers

RustySteam is a Cargo workspace. The UI never talks to Steam directly: it sends commands to `steam-backend` and receives events back.

```powershell
cargo build --release -p steam-ui
.\target\release\steam-ui.exe
```

- Needs Rust 1.90 or newer, Visual Studio C++ Build Tools and `protoc` 27.1 (on `PATH` or in `PROTOC`).
- Tests: `cargo test --workspace --locked`.
- Installer: `ISCC.exe /DMyAppVersion=1.0.0 installer\RustySteam.iss` (Inno Setup 6).
- AppVeyor builds the Windows app and installer on Rust 1.90.0 and verifies the pinned `protoc` download with SHA-256.

Technical notes, architecture and release details are in [DEVELOPMENT.md](DEVELOPMENT.md).

## License

MIT. See [LICENSE](LICENSE).
