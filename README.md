<div align="center">

<img src="crates/app/assets/icon/teams-fast-256.png" alt="Rusty Teams logo" width="112">

# Rusty Teams Improved

**A native Microsoft Teams client, written in Rust. Runs on Windows, Linux and macOS. Just sign in.**

*Fork of [danieldaeschle/rusty-teams](https://github.com/danieldaeschle/rusty-teams) with UI enhancements, media & editing fixes, and macOS refinements.*

[![Latest Release](https://img.shields.io/github/v/release/daniel-keen/rusty-teams-improved?label=release)](https://github.com/daniel-keen/rusty-teams-improved/releases)
[![Rust](https://img.shields.io/badge/Rust-2024-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GPUI](https://img.shields.io/badge/UI-GPUI-c4642d)](https://www.gpui.rs/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-3b3b3b)](#platforms)
[![License: MIT](https://img.shields.io/badge/license-MIT-2ea043)](LICENSE)

[Fork Improvements](#whats-new-in-this-fork) · [Features](#features) · [Quick start](#quick-start) · [Releases](https://github.com/daniel-keen/rusty-teams-improved/releases) · [How it works](#how-it-works)

<a href="https://youtu.be/TbThfI_MqEI"><img src="site/assets/img/promo-youtube.jpg" alt="Rusty Teams product tour on YouTube" width="800"></a>

</div>

> [!NOTE]
> Unofficial. Not affiliated with or endorsed by Microsoft. It uses the same web APIs as the Teams web app, which can change at any time.

## What's new in this fork

Built on top of upstream [`danieldaeschle/rusty-teams`](https://github.com/danieldaeschle/rusty-teams) (`v0.10.1+`) with the following additions and fixes:

- **One-click GitHub self-updater (Windows & macOS)** — periodically checks `daniel-keen/rusty-teams-improved` releases (plus manual check in Settings / Help menu), displays a top-bar **`Update v...`** pill when a newer version is available, verifies SHA-256 integrity, and downloads, swaps (`.exe` on Windows / `.app` bundle on macOS), and relaunches in place.
- **macOS Dock unread badge (macOS 14–26)** — requests `UNUserNotificationCenter` badge authorization and shows the live unread count badge on the macOS Dock icon (clearing when all chats are read).
- **Toggleable `Option+Up/Down` (`Alt+Up/Down`) chat switching** — new setting under **Settings → Chats and channels → Chat list** to disable `Option+Up/Down` (macOS) / `Alt+Up/Down` (Windows/Linux) chat switching while keeping `Ctrl+Tab` / `Ctrl+Shift+Tab`.
- **Reorderable left navigation rail** — drag-and-drop left rail buttons into your preferred order.
- **Clearer unread chat & channel indicators** — unread items stand out with a left accent bar and subtle row tint on top of upstream's muted read-chat titles.
- **DLP / policy-blocked & upload error details** — shows policy-blocked (DLP) message details and upload/send failure reasons inline.
- **Extended video clip support** — adds `<URIObject>` and Graph `hostedContents` clip fallbacks alongside upstream's in-app AMS video playback.
- **Message editor paste crash fix** — prevents panics when pasting multi-line text while editing a formatted message.
- **macOS display refinements** — crisp Retina text rendering (CoreGraphics font smoothing disabled by default).
- **Realtime reliability** — handles Trouter disconnect frames cleanly and forces token refresh on failed handshakes.

## Why

| | Rusty Teams |
|---|---|
| 🏢 Works in company tenants | No app registration, no admin consent: it runs on the Teams web app your account is already allowed to use |
| ⚡ Starts instantly | Renders from a local SQLite cache before the network answers |
| 🔒 No tokens stored | Signs in through a real Teams web page; tokens are never written to disk |
| 📡 Live, no polling | Realtime socket pushes every change |
| 🔎 Offline search | Full-text index over your chats, `Ctrl+K` switcher |

## Features

<details>
<summary><b>Chats and channels</b></summary>

- Teams pin order, chat folders, hidden teams, Muted and Meeting chats sections
- Channel posts like Teams: one card per post, newest activity on top, last 3 replies, inline reply, new post with a subject, full conversation view
- Channel tabs and the Shared tab (library and files from posts), per-channel notifications
- Chat menu: pin, move to folder, mark as unread, mute, hide, leave
- Read receipts, typing indicator with faces, presence, unread jump
- Own status, status message and work location from the avatar menu; profile cards with org chart
- Activity bell: new messages, @mentions and reactions, kept for 14 days

</details>

<details>
<summary><b>Messages and composer</b></summary>

- Send, edit, delete, react, quote-reply, forward, save, pin, @mentions
- Images, files, link previews, GIFs, stickers, Adaptive Cards
- Rich text with Markdown shortcuts, spell check, emoji picker, `:thumbsup:`-style shortcodes
- Scheduled send (`Ctrl+Shift+Enter`), drafts survive a restart
- Teams keyboard shortcuts, `Ctrl+.` lists them all

</details>

<details>
<summary><b>Calls and meetings</b> <i>(still unstable)</i></summary>

Expect dropped audio or video, failed joins and crashes. For an important call, keep Teams web or the official app at hand.

- 1:1 and group calls, incoming call toast, missed calls in Activity
- Join meetings from their chat: lobby, roster, speaking indicator
- Video, screen sharing, background blur, live captions
- Organizer controls: admit, mute, pin, spotlight, remove
- Mini window while you read other chats

</details>

<details>
<summary><b>Calendar</b></summary>

- Outlook calendars (including shared/group calendars), optionally merged with Google Calendar accounts

</details>

<details>
<summary><b>Agents (MCP)</b></summary>

- Local MCP server at `http://127.0.0.1:40615/mcp`, off by default: Settings > MCP
- Agents read allowed chats, channels, meetings and transcripts, and propose replies or reactions (agents never send automatically)
- One-click install for Claude Code, Codex CLI, Copilot CLI, VS Code and Cursor

</details>

<details>
<summary><b>App</b></summary>

- Dark theme, opens instantly from the cache
- **Built-in self-updater (Windows & macOS):** checks [`daniel-keen/rusty-teams-improved`](https://github.com/daniel-keen/rusty-teams-improved/releases) in the background (and on demand via **Settings → General → Check now** or macOS **Help → Check for Updates…**), shows an **`Update v...`** pill in the top bar when a newer release exists, verifies the SHA-256 digest, and replaces & relaunches the app when clicked. Linux under `~/.local` asks first; Flatpak does not check.
- Guest orgs: switch in place between your home and guest tenants, with unread counts
- Single instance, tray icon, unread Dock badge on macOS & Linux

</details>

After each call, a pseudonymized call report is saved to the app data folder `call-reports` (newest 30). Settings > Devices turns it off.

## Platforms

| | Windows | Linux | macOS |
|---|---|---|---|
| Support | Main target | Supported | Supported |
| Sign-in | Embedded WebView2 | Your browser, headless | Your browser, headless |
| Download | `.exe` | `.tar.gz`, self-installs to the app menu | `.app` (Apple Silicon, macOS 14+) |
| Tray icon | Yes | StatusNotifierItem | Menu bar |
| Unread badge | Taskbar badge | Dock badge (Unity D-Bus) | Dock badge (`1`–`99+`) |
| Updates | Top-bar `Update v...` pill: click to download, verify SHA-256, replace `.exe`, and relaunch | Asks when installed under `~/.local`; otherwise opens the release page | Top-bar `Update v...` pill: click to download, verify SHA-256, replace `.app`, and relaunch |

<details>
<summary><b>Sign-in on Linux and macOS</b></summary>

- Uses your default browser when it is Chromium- or Firefox-based, else the first one installed.
  - Chrome, Chromium, Edge, Brave, Helium, Vivaldi, Firefox, Zen, LibreWolf, Floorp
- Settings > General > Teams session browser picks another one.
- The browser runs headless with its own profile. It only shows a window when Teams asks you to sign in.
- `--endpoint` connects to a Chrome you started yourself.
- On macOS, if clicking Chrome in the Dock opens no window after Rusty Teams starts, quit both apps and run `open --env TEAMS_CHROME_FIRST=1 -a "Rusty Teams"`. For that run, Rusty Teams starts Google Chrome hidden before its own headless Chrome if Chrome is closed. This can restore personal tabs. The two profiles stay separate.
- On macOS, the Firefox Dock icon can activate the headless Teams session without opening a window. Run `open -n -a Firefox` to open your regular Firefox window, or pick a different Teams session browser under Settings > General.

</details>

<details>
<summary><b>Linux details</b></summary>

- **Install:** on first start the app offers to install itself to `~/.local/share/rusty-teams/teams` and add a menu entry. Settings > General can install, replace or remove it. A deb, rpm, Flatpak, Nix or AppImage install brings its own menu entry, so the app neither offers nor shows the install there; a copy installed before can still be removed.
- **Updates:** a release build installed under `~/.local` asks, then downloads and restarts. Other copies open the release page. Flatpak does not check.
- **Tray:** any StatusNotifierItem host, also from the Flatpak: KDE Plasma natively, GNOME with the AppIndicator extension, a Quickshell bar on Hyprland.
- **Window id:** `rusty-teams`, for window manager rules.
- **Emoji:** a bundled Noto Color Emoji font, so they look the same on every distro.

</details>

<details>
<summary><b>macOS details</b></summary>

- Screen share uses the ScreenCaptureKit system dialog.
- CoreGraphics font smoothing is disabled by default for sharper Retina text.
- CoreAudio playout automatically reinitializes when Bluetooth headsets switch output channel layouts.
- Live unread count badge on the Dock icon (`1`–`99`, `99+` above 99), including when the main window is closed to the tray.
- In-app self-updates work directly from `/Applications/Rusty Teams.app` (or any writable `.app` folder like `~/Applications`): click **`Update v...`** in the title bar to download, verify SHA-256, swap the bundle, and relaunch.
- Release builds in this fork are ad-hoc signed: unzip `rusty-teams-*-macos-arm64.zip`, move `Rusty Teams.app` to `/Applications`, and if Gatekeeper prompts on first launch, right-click → **Open** (or run `xattr -dr com.apple.quarantine "/Applications/Rusty Teams.app"`).

</details>

The remaining gaps are planned, see [ROADMAP.md](ROADMAP.md).

## Quick start

Download the latest macOS (Apple Silicon) or Windows (x64) build from [Releases](https://github.com/daniel-keen/rusty-teams-improved/releases) and sign in with your work account.

- **macOS (Apple Silicon, macOS 14+):** download `rusty-teams-*-macos-arm64.zip`, unzip it, and drag `Rusty Teams.app` into `/Applications`.
- **Windows (x86_64):** download and run `rusty-teams-*-windows-amd64.exe`.
- **Staying up to date:** once installed, both macOS and Windows builds automatically check for new releases and display a clickable **`Update v...`** pill in the top bar (or use **Settings → General → Check now**).

For upstream Linux packages and nightlies, see [danieldaeschle/rusty-teams](https://github.com/danieldaeschle/rusty-teams/releases).

Or build it yourself:

```bash
cargo run --release -p app
```

### Google Calendar (optional)

1. Settings > Calendar accounts > Connect Google.
2. Finish sign-in in the browser (if Google says the app is not verified, choose Advanced, then continue).
3. Choose the home calendar and optional dual-write targets.

Release builds bake in the project OAuth Desktop client, so those steps are enough when the client fields are empty. To use your own Desktop client, paste the client ID and client secret on that same page (the page has the short Google Cloud Console guide) and save. A saved pair is used instead of the built-in client and instead of `TEAMS_GOOGLE_CLIENT_ID` / `TEAMS_GOOGLE_CLIENT_SECRET`. Local builds without a built-in client stay Outlook-only until you save a pair or export those variables before `cargo run`:

```bash
export TEAMS_GOOGLE_CLIENT_ID="….apps.googleusercontent.com"
export TEAMS_GOOGLE_CLIENT_SECRET="…"
```

| Task | Command |
|---|---|
| Linux build needs clang 21+ (libwebrtc's hermetic libc++), mold (set in `.cargo/config.toml`) and the system libraries CI installs (`.github/actions/setup-linux`); sccache shares compiled deps across worktrees | `sudo apt install clang mold sccache pkg-config libclang-dev libglib2.0-dev libfontconfig-dev libasound2-dev libpulse-dev libva-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libxcb1-dev libxext-dev libxfixes-dev libxdamage-dev libxrandr-dev libxcomposite-dev libwayland-dev libpipewire-0.3-dev`, clang from [apt.llvm.org](https://apt.llvm.org) if the distro one is older than 21 |
| Against Chrome on a debug port | `cargo run -p app -- --endpoint http://127.0.0.1:9222` |
| Windows exe from WSL/Linux | `scripts/build-windows.sh crates/app teams` |
| macOS .app (Apple Silicon, macOS 14+), Xcode CLT only | `scripts/build-macos.sh crates/app teams` |
| Linux AppImage, deb, rpm and tar.gz in `dist/release` (needs [nfpm](https://nfpm.goreleaser.com) for deb/rpm) | `packaging/linux/package.sh` |
| Tests | `cargo test` |
| Headless screenshot (Xvfb, xdotool, xclip, mesa-vulkan-drivers) | `cargo build -p app && scripts/headless-shot.sh shot.png -- "mousemove 450 740" "click 1" "type hello"` |
| Layout sweep before every UI deploy: 8 screens at 640x480 and 1920x1080, PNGs in `target/layout-sweep` (look at each) | `cargo build -p app && scripts/layout-sweep.sh` |
| Layout guard: no overlapping or clipped elements, no negative offsets outside `widgets::corner_badge` | `cargo test -p app layout_guard` |

## How it works

Rusty Teams never sees your password and never stores a token.
It signs you in through a real Teams web page and lets that page make the API calls.

It never sees your password: the Microsoft session stays in the sign-in browser profile, and Google Calendar refresh tokens go to the OS keyring. The app starts from a local cache, then syncs live over the Teams realtime socket.

```text
┌─ Rusty Teams (Rust) ─────────────────────────────────────────────┐
│                                                                  │
│  app        window: sidebar, conversation, composer, calls       │
│  app-state  session that the window reads and writes             │
│  core       sync engine and the draft model                      │
│  store      SQLite cache and search                              │
│  calling    signaling and libwebrtc                              │
│  graph      Microsoft Graph                                      │
│  chatsvc    realtime, pins, folders, receipts                    │
│  session    requests inside the Teams page                       │
│  mcp        local MCP server                                     │
│                                                                  │
└─────────────────────────────────┬────────────────────────────────┘
                                  │
                                  │  DevTools protocol (CDP)
                                  ▼
┌─ Hidden browser page on teams.cloud.microsoft, own profile ──────┐
│                                                                  │
│  Windows        embedded WebView2 (crate webview)                │
│  Linux, macOS   your browser, headless, over a pipe (browser)    │
│                                                                  │
└─────────────────────────────────┬────────────────────────────────┘
                                  │
                                  │  HTTPS, sent from Rust with the page's MSAL tokens
                                  ▼
┌───────┐  ┌────────────────────┐  ┌──────────┐  ┌────────────────┐
│ Graph │  │ Chat service (ic3) │  │ Presence │  │ Trouter socket │
└───────┘  └────────────────────┘  └──────────┘  └────────────────┘
```

<details>
<summary><b>Sign-in and tokens</b></summary>

1. A hidden browser page loads Teams web with its own profile. On Windows this is WebView2, so single sign-on with the Windows account usually just works. On Linux with a Chromium browser, including the Flatpak, a sign-in of an account that an identity broker on the session bus holds (Microsoft's Intune broker or Himmelblau) carries the broker's SSO cookie, so device-based conditional access passes.
2. If Teams asks for a login, the login window shows itself. After that the page stays parked in the background.
3. Every API call is sent to that page over CDP. A small script (`crates/session/assets/fetch.js`) picks the matching token from the page's MSAL cache, refreshes it when needed, and runs the `fetch`.
4. The page only hands out access tokens. Rust sends the requests itself and keeps each token in memory until shortly before it expires, never stored or logged. Websocket exchanges and calls that need the app's cookies still run inside the page. `TEAMS_PAGE_FETCH=1` sends everything through the page again.
5. The Trouter socket is opened from Rust too, so the page can park even during a call.

</details>

<details>
<summary><b>Data flow</b></summary>

| Step | What happens |
|---|---|
| Start | The UI renders from the SQLite cache right away. A chat still syncing shows a progress line in its header. Skeleton bubbles only when the cache has no messages yet |
| Window | `app` draws. `app-state` holds the session on screen. `app-call-model` holds the call window |
| Sync | `core` fetches chats and channels from Graph with delta queries, pins and folders from the chat service |
| Live | `chatsvc` keeps the Trouter WebSocket open. An event only says "something changed", the content is then fetched fresh |
| Write | Sends, edits and reactions go out through Graph or the chat service, then the cache updates |
| Search | Local FTS5 index over cached messages, no server round trip |

</details>

<details>
<summary><b>Crates</b></summary>

| Crate | Job |
|---|---|
| `app` | GPUI desktop app, binary `teams` |
| `app-state` | Session the window reads and writes: chats, rows, call actions |
| `app-call-model` | Call window state: tiles, roster, stage, captions |
| `app-ui-kit` | Shared widgets: message text, layout, settings controls |
| `app-base` | Theme, formatting, diagnostics, images, updater |
| `agents` | Local coding-agent CLIs: profiles, actions, running a prompt |
| `core` | Sync engine, draft model, people ranking, cards |
| `store` | SQLite cache, migrations, search, image file cache |
| `calling` | Native calls: Teams signaling, SDP translation, libwebrtc audio and video |
| `mcp` | Local MCP server: read chats, propose a reply or a reaction |
| `graph` | Typed Microsoft Graph client with batching and paging |
| `chatsvc` | Teams chat service: Trouter realtime, pins, folders, receipts |
| `session` | `Transport` trait, CDP session, in-page fetch |
| `webview` | Hidden WebView2 host (Windows only) |
| `browser` | Chrome lifecycle and watchdog for the CDP transport |
| `cli` | `teams-probe`, a read-only end-to-end check |

</details>

<details>
<summary><b>Build and test commands</b></summary>

Building a macOS `.app` requires the Xcode Command Line Tools and [rustup](https://rustup.rs/). The build script uses `rustup` to add the Rust target for the selected Mac architecture.

| Task | Command |
|---|---|
| Tests | `cargo test` |
| Windows `.exe` from WSL or Linux | `scripts/build-windows.sh crates/app teams` |
| macOS `.app` for Apple Silicon | `scripts/build-macos.sh crates/app teams` |
| macOS `.app` for Intel Macs | `MACOS_TARGET=x86_64-apple-darwin scripts/build-macos.sh crates/app teams` |
| Linux packages in `dist/release` (deb and rpm need [nfpm](https://nfpm.goreleaser.com)) | `packaging/linux/package.sh` |
| Against Chrome on a debug port | `cargo run -p app -- --endpoint http://127.0.0.1:9222` |
| Sign-in Chrome with its debug port, for `scripts/*.mjs` (any program on the computer can then drive the session) | `TEAMS_DEBUG_PORT=1 cargo run -p app` |

</details>

## Contributors

Want to help? Start with [CONTRIBUTING.md](CONTRIBUTING.md). [AGENTS.md](AGENTS.md) maps each area to its files.

### Maintainers

<a href="https://github.com/danieldaeschle">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/assets/img/maintainers-danieldaeschle-dark.svg">
    <img src="site/assets/img/maintainers-danieldaeschle-light.svg" width="200" alt="Daniel Däschle, creator and maintainer">
  </picture>
</a><a href="https://github.com/d0dg3r">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/assets/img/maintainers-d0dg3r-dark.svg">
    <img src="site/assets/img/maintainers-d0dg3r-light.svg" width="200" alt="Joe Mild, maintainer">
  </picture>
</a>

### Everyone who contributed

<a href="https://github.com/danieldaeschle/rusty-teams/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=danieldaeschle/rusty-teams" alt="Contributors to Rusty Teams">
</a>

## License

[MIT](LICENSE)
