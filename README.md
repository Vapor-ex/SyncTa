<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/syncta.svg">
    <img src="assets/syncta-on-light.svg" alt="SyncTa logo: a paper plane seen from behind, its wings and keel forming a T" width="140">
  </picture>
</p>

<h1 align="center">SyncTa</h1>

<p align="center">
  <a href="https://github.com/Vapor-ex/SyncTa/actions/workflows/ci.yml"><img src="https://github.com/Vapor-ex/SyncTa/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-475569" alt="MIT license"></a>
</p>

Share files and clipboard between **Windows** and your **iPhone, iPad and Mac** on the same Wi-Fi or hotspot — with **no app to install on Apple devices**. The Apple side is a handful of Shortcuts.

- **Tiny Windows background app** — one 3 MB executable, ~17 MB of RAM, no Docker, no runtime.
- **iPhone/iPad/Mac → Windows:** share sheet → *DropTa* (photos, files, text), or Back Tap → *CopyTa*.
- **Windows → iPhone/iPad/Mac:** right-click a file → *CopyTa to iPhone / Mac*, then *GetTa* (or let an automation fetch it when you get home). *GetTa* also copies the Windows clipboard to the device.
- **Encrypted** with HTTPS from a local certificate authority that is restricted to `.local` names and private IP ranges, plus a per-computer secret token.
- **No typing addresses** — pair by scanning a QR code; pairing on one Apple device syncs to the others through iCloud.
- **Private clipboard respected** — content that password managers mark as private is never shared.

> Status: **v0.1**, tested end to end on Windows 11 and iOS/macOS 27. The four shortcuts (**SyncTa Pair**, **DropTa**, **CopyTa**, **GetTa**) are attached to each [release](https://github.com/Vapor-ex/SyncTa/releases/latest) as signed, tap-to-install files; see [docs/shortcuts.md](docs/shortcuts.md).

## How it works

```
 iPhone / iPad / Mac                         Windows
┌────────────────────┐   HTTPS (LAN/hotspot)   ┌──────────────────────────┐
│ Shortcuts:         │ ──────────────────────▶ │ SyncTa.exe (background)  │
│  DropTa            │   pc-name.local:47230   │  • clipboard  ⇄          │
│  CopyTa            │ ◀────────────────────── │  • received files        │
│  GetTa             │                         │  • queue (right-click)   │
│  SyncTa Pair       │ ── http :47231 ───────▶ │  • CA certificate        │
└────────────────────┘   (certificate only)    └──────────────────────────┘
```

Apple devices can't run background listeners without an app, so delivery to them is **pull-based**: the *GetTa* shortcut fetches the queue and clipboard when you tap it, use Back Tap, or when an automation fires (for example *When I join my home Wi-Fi*).

## Install (Windows)

SyncTa is a **portable app**: one `SyncTa.exe`, no installer.

1. Download `SyncTa.exe` from the [latest release](https://github.com/Vapor-ex/SyncTa/releases/latest) into a folder of your choice (e.g. `D:\Apps\SyncTa`).
2. **Double-click it.** The first launch adds a **SyncTa** Start menu shortcut, starts SyncTa at sign-in, adds **CopyTa to iPhone / Mac** to the right-click menu, and opens the pairing window. When Windows Firewall asks, allow **Private networks**.
3. Scan the QR code with the **SyncTa Pair** shortcut on your iPhone.

SyncTa then lives in the **tray** (the paper plane). Its menu has *Pair a device*, *Open received files*, *Copy address*, and toggles for *Start at sign-in*, *Share clipboard*, *Notifications*, the right-click entry and the Start menu shortcut. *Remove from Windows* undoes everything, after which you can delete the folder. If you move the folder, launch SyncTa from its new place and the shortcuts follow.

> The executable is not code-signed yet, so SmartScreen may warn on first run. On Windows 11 the right-click entry is in the full menu (**Shift + right-click**) until the native Windows 11 menu entry lands.

## Set up your Apple devices

See **[docs/shortcuts.md](docs/shortcuts.md)**: build the four shortcuts (≈10 minutes, once), scan the QR code with *SyncTa Pair*, and trust the certificate. Because the settings live in iCloud Drive, your other Apple devices are paired automatically.

## Commands

| Command | What it does |
|---|---|
| *(none)* / double-click | Start the tray app (or, if it is running, show the pairing window) |
| `SyncTa run` | Start the tray app quietly (used at sign-in) |
| `SyncTa pair` | Show the pairing window |
| `SyncTa send <files…>` | Queue files for your Apple devices |
| `SyncTa status` | Addresses, settings and queued files |
| `SyncTa serve` | Server only, no tray or windows (scripts, CI) |
| `SyncTa install` / `uninstall` | Start menu shortcut, sign-in startup and right-click menu (per user, no admin) |

Files from Apple devices are saved to `Downloads`. Settings: `%APPDATA%\SyncTa`. Logs: `%LOCALAPPDATA%\SyncTa\logs`.

## Security model

- The API listens on your local networks only and requires a 256-bit bearer token, shared through the pairing QR code.
- TLS uses a CA generated on your Windows computer. Its certificate carries **X.509 name constraints** — it can only vouch for `.local`, this computer's name and private IP ranges — so trusting it on your iPhone cannot let anyone impersonate real websites.
- Port 47231 is plain HTTP and serves only the CA certificate and an instructions page. The pairing page (which contains the token) is only served to the Windows computer itself.
- Clipboard content flagged by password managers (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`) is never sent.

## API

All routes require `Authorization: Bearer <token>`. Base URL: `https://<pc-name>.local:47230/api/v1`.

| Method | Path | Description |
|---|---|---|
| GET | `/ping` | Name and version |
| GET | `/clipboard` | Windows clipboard text (`204` + `X-SyncTa-Reason: empty \| private` when nothing to share) |
| POST | `/clipboard` | Set the Windows clipboard — `text/plain` body or JSON `{"text": "…"}` |
| POST | `/files` | Upload — `multipart/form-data` (any file fields) or raw body with `?name=` |
| GET | `/queue` | Files queued for Apple devices: `[{"name", "size"}]` |
| GET | `/queue/{name}` | Download a queued file |
| DELETE | `/queue/{name}` | Remove it after downloading |

## Roadmap

- [x] Windows background app: HTTPS API, clipboard, file receive, send queue, right-click menu, QR pairing
- [x] Signed Shortcuts in releases; GetTa saves photos to Photos and previews what arrived
- [x] Portable Windows app: tray icon with settings, native pairing window, notifications, Start menu shortcut
- [ ] Native Windows 11 right-click menu entry
- [ ] Mac launch agent for fully automatic clipboard sync (and Universal Clipboard on to iPhone)
- [ ] Folder sending, images on the clipboard
- [ ] Optional: offer AirPlay mirroring ([UxPlay](https://github.com/FDH2/UxPlay)) when an iPhone is plugged in

## Building

```powershell
cargo build --release      # target\release\SyncTa.exe
cargo test
```

Requires Rust (stable) and the MSVC build tools (the Windows SDK's resource compiler embeds the icon).

The logo lives in `assets/` as SVG. After changing it, regenerate the icon, PNG and social preview with `python tools/make-icons.py` (needs Pillow).

## License

[MIT](LICENSE). SyncTa is not affiliated with Apple Inc. iPhone, iPad, Mac and AirDrop are trademarks of Apple Inc.
