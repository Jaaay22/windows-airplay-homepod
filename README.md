# HomePod Cast

Stream **all your Windows PC audio to a HomePod** (or any AirPlay 2 speaker) from a tiny
system-tray app.

Windows can't send AirPlay on its own, and a HomePod requires the encrypted AirPlay 2
handshake (HomeKit transient pairing) — which is why most "free" tools don't work with it.
HomePod Cast captures your system audio via WASAPI loopback and streams it over AirPlay 2.

## Source and attribution

This project uses source code from [Windows AirPlay HomePod by iakacer](https://github.com/iakacer/windows-airplay-homepod).
On 2026-11-21, I used AI assistance to modify the Windows app, including the control panel,
device scanning, system-tray menu, and startup preferences.

The original HomePod Cast project builds on the AirPlay 2 sender stack from
[airplay2-rs by Luke McGartland](https://github.com/lmcgartland/airplay2-rs), which provides
discovery, HomeKit pairing, encryption, audio transport, and timing. It adds the Windows
capture and tray app in `crates/homepod-cast` and Windows portability changes in
`crates/airplay-audio`.

## Features

- Dark Windows control panel with streaming status, device selection, and on-demand rescanning
- System-tray menu with device selection, streaming controls, and volume presets
- Live volume slider with a default of 25% and a saved volume preference
- Custom global shortcut to start or stop streaming (default **Ctrl+Alt+H**)
- Optional launch at sign-in and minimize-to-tray behavior
- Standalone Windows executable that starts with streaming off

## Requirements

- Windows 10/11
- The PC and the speaker on the **same Wi-Fi/LAN**
- A one-time **Windows Firewall** inbound rule (AirPlay 2 has the speaker connect *back*
  to the PC, which Windows blocks by default)

## Usage

1. Run `homepod-cast.exe` to open the control panel and add the system-tray icon.
   Left-click the tray icon to reopen the panel.
2. Select your speaker and click **开始串流 (Start)**. Click **重新搜索** to scan again.
3. Adjust the volume in the panel or use the tray menu presets. To change the global
   shortcut, enter a key combination and click **保存快捷键**.
4. Click **停止串流 (Stop)** or press your global shortcut to stop streaming.

If the speaker never appears or audio won't start, allow the app through the firewall
(run as admin, adjust the path):

```powershell
netsh advfirewall firewall add rule name="HomePod Cast" dir=in action=allow program="C:\path\to\homepod-cast.exe" enable=yes profile=any
```

## Build from source

Requires the Rust **GNU** toolchain and **MinGW-w64** (`gcc` + `dlltool`) on `PATH`:

```powershell
rustup default stable-x86_64-pc-windows-gnu
# install MinGW-w64 (e.g. from https://winlibs.com) and add its bin\ to PATH
cargo build -p homepod-cast --release
```

Output: `target/release/homepod-cast.exe` (no console window). `./build.ps1` does this and
copies it to `dist/HomePod Cast.exe`.

## Notes & limitations

- Best for **music and podcasts** — AirPlay buffers ~1–2 s, so it's not suited to video
  lip-sync or games.
- Audio is sent as ALAC over AirPlay 2 with NTP timing; a ~2 s keepalive keeps the session
  alive so playback doesn't drop.

## License

This project is distributed under the GNU General Public License, version 2 (GPL-2.0).
See [`LICENSE`](LICENSE) for the full license text.
