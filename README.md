<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/syncta.svg">
    <img src="assets/syncta-on-light.svg" alt="SyncTa logo: a paper plane seen from behind, its wings and keel forming a T" width="120">
  </picture>
</p>

<h1 align="center">SyncTa</h1>

<p align="center">
  <b>Share files and clipboard between Windows and your iPhone, iPad and Mac.</b><br>
  No app to install on Apple devices: just four Shortcuts.
</p>

<p align="center">
  <a href="https://github.com/Vapor-ex/SyncTa/releases/latest"><img src="https://img.shields.io/github/v/release/Vapor-ex/SyncTa?color=475569" alt="Latest release"></a>
  <a href="https://github.com/Vapor-ex/SyncTa/actions/workflows/ci.yml"><img src="https://github.com/Vapor-ex/SyncTa/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-475569" alt="MIT license"></a>
</p>

<p align="center">
  <img src="docs/images/how-it-works.svg" width="860" alt="Copy on iPhone, tap CopyTa, paste on Windows. Share a photo with DropTa and it lands in Downloads. Right-click a file on Windows, choose DropTa to iPhone / Mac, then tap GetTa on the iPhone.">
</p>

## What you can do

| On your… | Do this | What happens |
|---|---|---|
| iPhone, iPad, Mac | Share sheet → **DropTa** | Photos, videos, PDFs and text land in **Downloads** on Windows, with their original names. |
| iPhone, iPad, Mac | Run **CopyTa** (tip: [double Back Tap](#extras)) | Your clipboard is ready to paste on Windows. |
| Windows | Right-click files → **DropTa to iPhone / Mac** | The files wait for your device… |
| iPhone, iPad, Mac | Run **GetTa** | …and arrive. Photos and videos go to **Photos**, other files to **iCloud Drive › Shortcuts › SyncTa › Inbox**, with a preview. GetTa also brings over the Windows clipboard. |

Windows shows a notification when something arrives; click it to open the file's folder. Everything travels directly over your Wi-Fi (or your iPhone's hotspot), encrypted, without any cloud service or account.

## Get the shortcuts

On your iPhone, iPad or Mac, tap each one: the Shortcuts app opens, tap **Add Shortcut**. Or scan the small QR code in the pairing window, which opens [this list on your phone](https://vapor-ex.github.io/SyncTa/).

| | Shortcut | What it does |
|---|---|---|
| 🔗 | **[SyncTa Pair](https://www.icloud.com/shortcuts/b6493dc5e687486ea444b2ca707ca23b)** | Scans the pairing code (once) |
| 🔗 | **[DropTa](https://www.icloud.com/shortcuts/b30cb6517871431ba362ec077ecd5955)** | Sends photos and files to Windows |
| 🔗 | **[CopyTa](https://www.icloud.com/shortcuts/f62123e835374b29ba5ee653523d40cb)** | Sends your clipboard to Windows |
| 🔗 | **[GetTa](https://www.icloud.com/shortcuts/dbcb400e76f84bc89c3be515c0fa1a54)** | Gets the Windows clipboard and files |

Then follow [the setup](#set-up-about-5-minutes) below. The signed `.shortcut` files are also attached to every [release](https://github.com/Vapor-ex/SyncTa/releases/latest).

## Set up (about 5 minutes)

### 1. On Windows

1. Install with **winget**: `winget install VaporEx.SyncTa`, then run `syncta` once.
   Or download **`SyncTa-<version>-windows-x64.zip`** from the [latest release](https://github.com/Vapor-ex/SyncTa/releases/latest), unzip it into a folder you'll keep (e.g. `Documents\SyncTa`) and double-click **`SyncTa.exe`**.
2. On first launch:
   - *"Windows protected your PC"*: click **More info → Run anyway** ([why?](#windows-asks-is-this-app-safe)).
   - *Windows Firewall*: tick **Private networks** and click **Allow**.
3. The pairing window opens. Leave it open for the next step.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/windows-pair-dark.png">
    <img src="docs/images/windows-pair-light.png" width="480" alt="SyncTa pairing window: a QR code to get the shortcuts, the pairing QR code, and the certificate steps">
  </picture>
</p>

SyncTa now lives in the **tray** (the paper plane near the clock), starts when you sign in, and adds a Start menu entry. To show the pairing window again, click the tray icon → **Pair a device…**

### 2. On your iPhone or iPad

1. **Get the shortcuts.** Scan the small QR code on the left of the pairing window with the **Camera** app (it opens [vapor-ex.github.io/SyncTa](https://vapor-ex.github.io/SyncTa/)), or use the links in [Get the shortcuts](#get-the-shortcuts). Tap **Add** next to each shortcut; the Shortcuts app opens, tap **Add Shortcut** and come back for the next one.

<p align="center">
  <img src="docs/images/ios-1-install-page.png" width="200" alt="The install page with an Add button for each shortcut">
  <img src="docs/images/ios-2-add-shortcut.png" width="200" alt="The Add Shortcut screen">
</p>

2. **Pair.** Run **SyncTa Pair** and scan the large QR code. Allow it to open your computer's address, tap **OK** on *Paired with …*, and when Safari asks about a configuration profile, tap **Allow**.

<p align="center">
  <img src="docs/images/ios-3-allow-open.png" width="200" alt="Allow SyncTa Pair to open your computer's address">
  <img src="docs/images/ios-4-paired.png" width="200" alt="Paired with your computer">
  <img src="docs/images/ios-5-allow-profile.png" width="200" alt="Safari asks to download a configuration profile: Allow">
</p>

3. **Install the certificate.** Open **Settings → General → VPN & Device Management**, tap **SyncTa Local CA (*your computer's name*)** under *Downloaded Profile*, then **Install** twice and enter your passcode. *Not Verified* is expected: the certificate was made by your own computer.

<p align="center">
  <img src="docs/images/ios-6-downloaded-profile.png" width="200" alt="Downloaded Profile in VPN & Device Management">
  <img src="docs/images/ios-7-install-profile.png" width="200" alt="Install Profile">
  <img src="docs/images/ios-8-install-warning.png" width="200" alt="Unmanaged root certificate warning: Install">
</p>

4. **Trust it.** **Settings → General → About → Certificate Trust Settings**, turn on **SyncTa Local CA**, and tap **Continue**. It can only vouch for your own computer's local addresses, never real websites ([details](#privacy-and-security)).

<p align="center">
  <img src="docs/images/ios-9-trust.png" width="200" alt="Certificate Trust Settings: turn on SyncTa Local CA, then Continue">
</p>

5. **Try it.** Copy some text, run **CopyTa**, and paste on Windows (Ctrl+V).

Your **other Apple devices** signed in to the same Apple Account get the pairing through iCloud automatically. Each still needs the certificate once: on a **Mac**, open `http://<your-pc>.local:47231` in Safari (the address is at the bottom of the pairing window), download the certificate, then in **Keychain Access** set *SyncTa Local CA → Trust → Always Trust*.

### Extras

- **Windows 11 right-click menu.** By default *DropTa to iPhone / Mac* is under **Show more options** (or Shift + right-click). To put it in the main menu, click the tray icon → **Right-click "DropTa" (Windows 11 menu)** and approve the administrator prompt once. If it shows up inside **App extensions**, turn on **SyncTa** in **Settings → Personalization → Context menu**.
- **Back Tap: no shortcut taps at all.** On iPhone: **Settings → Accessibility → Touch → Back Tap**, set **Double Tap → CopyTa** and **Triple Tap → GetTa**. Double-tap the back of your phone to send its clipboard, triple-tap to get the Windows clipboard and your right-clicked files. DropTa is already in the share sheet, and SyncTa Pair is a one-time step.
- **On a Mac.** Right-click files in Finder → **Quick Actions → DropTa**, and find **CopyTa** and **GetTa** in the Shortcuts menu in the menu bar. If DropTa is missing from Quick Actions, turn it on in **System Settings → General → Login Items & Extensions → Finder**.
- **Automatic GetTa.** In the Shortcuts app: **Automation → + → Wi-Fi → your home network → Run Immediately → GetTa**. Files you right-clicked arrive when you get home.

<p align="center">
  <img src="docs/images/windows-right-click.png" width="260" alt="Windows 11 right-click menu with DropTa to iPhone / Mac">
</p>

## First run: what to expect

### iPhone and iPad ask for permission (once per shortcut)

The first time each shortcut runs, iOS asks before it **connects to your Windows computer**, **reads its settings** in iCloud Drive, **reads the clipboard** or **saves to Photos**. Expect two to four prompts per shortcut, the first time only.

- Some prompts show raw, technical-looking data: your computer's name (like `my-pc.local`) and an access token. That's normal, it's the connection settings.
- Check that the name is your own computer, then tap **Always Allow**. *Allow Once* means it asks again next time.
- Sending big videos? Also turn on **Settings → Shortcuts → Advanced → Allow Sharing Large Amounts of Data**.

<p align="center">
  <img src="docs/images/ios-share-dropta.png" width="200" alt="Share sheet with DropTa">
  <img src="docs/images/ios-always-allow.png" width="200" alt="Allow DropTa to send to your computer: Always Allow">
</p>

### Windows asks "is this app safe?"

SyncTa is free and open source but not yet signed with a paid code-signing certificate, so Windows is cautious about it:

- **SmartScreen** (*Windows protected your PC*): click **More info → Run anyway**. You'll only see this once.
- **Firewall**: allow **Private networks** so your iPhone can reach SyncTa. Missed it? **Windows Security → Firewall & network protection → Allow an app through firewall → SyncTa →** tick **Private**.
- **Windows 11 menu**: turning it on shows one administrator prompt, to trust the certificate the menu entry is signed with.

### Microsoft Defender says SyncTa is a threat

New versions of small unsigned apps sometimes trigger a generic machine-learning detection (for example `Trojan:Win32/Bearfoos.A!ml`) until Microsoft has seen enough copies. To check and restore your copy:

1. **Make sure your download is genuine.** In PowerShell, `Get-FileHash SyncTa.exe` must match `SHA256SUMS.txt` from the release. Or, with the GitHub CLI, `gh attestation verify SyncTa.exe -R Vapor-ex/SyncTa` proves the file was built by this repository's GitHub Actions.
2. **Restore it.** **Windows Security → Virus & threat protection → Protection history**, open the SyncTa entry, then **Actions → Allow on device** (and **Restore** if the file is gone).
3. **Optional:** report the false positive at [microsoft.com/wdsi/filesubmission](https://www.microsoft.com/wdsi/filesubmission). It helps everyone.

## Everyday use

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/windows-tray-menu-dark.png">
    <img src="docs/images/windows-tray-menu-light.png" width="330" alt="SyncTa tray menu">
  </picture>
</p>

Click the **tray icon** for:

- **Pair a device…**: show the QR code again (for a new iPhone or iPad).
- **Open received files**: your Downloads folder.
- **Share clipboard with Apple devices**: turn off to keep your Windows clipboard to yourself. Clipboard content that password managers mark as private is never shared anyway.
- **Show notifications**, **Start at sign-in**, the right-click entries and the Start menu shortcut.
- **Remove from Windows…**: undoes everything SyncTa set up, so you can delete its folder.

The window and menu follow Windows' light or dark mode. You can move the SyncTa folder at any time: launch it from the new place and everything follows.

## Troubleshooting

| Problem | Fix |
|---|---|
| *Could not connect* | Both devices must be on the **same network** (Wi-Fi, or your iPhone's hotspot), and SyncTa must be running (paper plane in the tray). Make sure the Windows network is **Private**: **Settings → Network & internet → Wi-Fi → your network → Private network**. Hotel and guest Wi-Fi often block devices from seeing each other; use your iPhone's hotspot there. |
| *The certificate for this server is invalid* | The certificate is installed but not trusted: **Settings → General → About → Certificate Trust Settings → SyncTa Local CA**. |
| *Not a SyncTa code* or *401 Unauthorized* | Run **SyncTa Pair** again and scan the code from the pairing window. |
| *DropTa to iPhone / Mac* missing from the right-click menu | Windows 11: it's under **Show more options**, or turn on the [Windows 11 menu](#extras). If you just turned it on, sign out and back in. |
| GetTa brings nothing | Right-clicked files wait on Windows until GetTa runs; check they were sent with **DropTa to iPhone / Mac**. For clipboard text, check that **Share clipboard** is on in the tray menu. |

More in [docs/shortcuts.md](docs/shortcuts.md#troubleshooting).

## Uninstall

- **Windows:** tray icon → **Remove from Windows…**, then delete the SyncTa folder. To also forget pairings and certificates, delete `%APPDATA%\SyncTa`.
- **iPhone, iPad:** delete the four shortcuts, then **Settings → General → VPN & Device Management → SyncTa Local CA → Remove Profile**.

## Privacy and security

- **Local only.** SyncTa talks directly between your devices on your own network. No cloud server, no account, no analytics.
- **Encrypted.** Every transfer uses HTTPS with a certificate created on your computer. That certificate is restricted to local network names, so trusting it can't be used to impersonate real websites.
- **Your QR code is a key.** It contains a secret token: only devices that scanned it can talk to your computer. Don't share screenshots of it.

How releases are built and signed: **[code signing policy](CODE_SIGNING_POLICY.md)**. Technical details, the API, commands and build instructions: **[docs/technical.md](docs/technical.md)**.

## Roadmap

- [x] Windows tray app: clipboard, file transfer, right-click menu, QR pairing, notifications
- [x] Signed Shortcuts in releases; GetTa saves photos to Photos and previews what arrived
- [x] Native Windows 11 right-click menu entry
- [x] Light and dark mode, acrylic pairing window
- [ ] Code signing by a public certificate authority (SignPath Foundation)
- [x] Mac: Finder Quick Action and menu bar for the shortcuts
- [ ] Folder sending, images on the clipboard

## Support SyncTa

SyncTa is free, with no ads, accounts or tracking. If it saves you time, you can [sponsor its development on GitHub](https://github.com/sponsors/Vapor-ex) ♥. Starring the repository and telling a friend help too.

## License

[MIT](LICENSE). SyncTa is not affiliated with Apple Inc. iPhone, iPad, Mac and AirDrop are trademarks of Apple Inc.
