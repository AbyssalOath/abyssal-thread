# Installing Abyssal Thread

Download the file for your system from the
[latest release](https://github.com/AbyssalOath/abyssal-thread/releases/latest).
File names follow `Abyssal-Thread_<version>_<arch>.<ext>`:

| System | File | How to install |
|---|---|---|
| Windows | `..._x64-setup.exe` (or `..._x64_en-US.msi`) | Run it and click through the installer. |
| macOS, Apple Silicon (M1 and later) | `..._aarch64.dmg` | Open it and drag Abyssal Thread into Applications. |
| macOS, Intel | `..._x64.dmg` | Same as above. |
| Linux, any distro | `..._amd64.AppImage` | `chmod +x` it, then run it. No installing needed. |
| Linux, Debian/Ubuntu | `..._amd64.deb` | `sudo apt install ./Abyssal-Thread_..._amd64.deb` |

## The first-launch warning

Abyssal Thread is free and made by one person, and the installers aren't
code-signed. Signing costs money every year: Apple charges $99 a year, and
Windows certificates cost similar amounts. So Windows and macOS don't
recognize the publisher and warn you the first time. That's expected. It
doesn't mean anything is wrong with the file, and you only have to get
past it once. If you'd like to be sure the file is the real one, see
[Verifying your download](#verifying-your-download).

### Windows

SmartScreen says **"Windows protected your PC"**. Click **More info**, then
**Run anyway**.

Some browsers also flag the download as "not commonly downloaded". Choose
**Keep** (in Edge: the **...** menu next to the download, then **Keep**,
then **Show more**, then **Keep anyway**).

### macOS

macOS says Abyssal Thread **"can't be opened"** or that Apple **"could not
verify"** it. Dismiss the message (don't move it to the Bin), then:

1. Open **System Settings > Privacy & Security**.
2. Scroll down to the message about Abyssal Thread and click **Open
   Anyway**.
3. Confirm with your password or Touch ID.

On macOS 14 (Sonoma) and earlier there's a shortcut: right-click (or
Control-click) the app in Applications, choose **Open**, then **Open**
again.

If macOS instead says the app **"is damaged"**, it's the same warning in a
harsher form. In Terminal, run:

```bash
xattr -dr com.apple.quarantine "/Applications/Abyssal Thread.app"
```

### Linux

No warning. The AppImage needs to be made executable first, either with
`chmod +x Abyssal-Thread_*.AppImage` or under the file's Properties >
Permissions in your file manager. On distros without FUSE 2 (such as
Ubuntu 22.04 and later), install `libfuse2` (Ubuntu: `sudo apt install
libfuse2t64`, or `libfuse2` on older releases).

## Verifying your download

Every release lists a `SHA256SUMS.txt` with a fingerprint of each file.
Compare it with your download:

- **Linux:** `sha256sum Abyssal-Thread_*`
- **macOS:** `shasum -a 256 Abyssal-Thread_*`
- **Windows (PowerShell):** `Get-FileHash .\Abyssal-Thread_*`

The line for your file should match exactly.

Releases are also signed with [minisign](https://jedisct1.github.io/minisign/).
Each file has a `.minisig` next to it, and the public key is
[`crates/app/update-signing.pub`](../crates/app/update-signing.pub) in this
repository. With minisign installed:

```bash
minisign -V -p update-signing.pub -m Abyssal-Thread_<version>_<arch>.<ext>
```

"Signature and comment signature verified" means the file is exactly what
was released. The in-app updater runs this same check before it opens
anything it downloads.

## Updating

The app checks for a new version when it starts; you can also use
**Help > Check for Updates**. **Download & Install** fetches the installer
for your system, checks its signature, and then opens it. If a release
isn't signed, or the check fails, the app doesn't open the file and offers
the release page instead.

## Uninstalling

- **Windows:** Settings > Apps > Abyssal Thread > Uninstall.
- **macOS:** drag Abyssal Thread from Applications to the Bin.
- **Linux:** delete the AppImage, or `sudo apt remove abyssal-thread`.

Your settings and crash-recovery copy live in the per-user config and
data folders (`~/.config` and `~/.local/share` on Linux,
`~/Library/Application Support` on macOS, `%APPDATA%` and `%LOCALAPPDATA%`
on Windows), in a folder named after the app.
