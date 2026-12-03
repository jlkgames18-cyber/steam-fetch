# SteamDock

Small desktop app written in Rust (Tauri 2) that takes a Steam App ID or store
link, reads the game page and downloads the game through Valve's SteamCMD.
The interface is available in Arabic, English and French.

## What it does

- Accepts `730`, `https://store.steampowered.com/app/570/` or `steam://run/440`
- Shows name, price, genres and artwork from the public store API
- Free games are fetched with an anonymous SteamCMD login
- Paid games need a Steam account that owns them, Steam checks the licence
- Live progress, speed and the raw SteamCMD log
- Library with launch, open folder and remove
- A reminder is shown before every launch: do not use this to get paid games for free

## Build

Requirements: Rust 1.80+, and on Windows the WebView2 runtime (already in Windows 11).

```
cargo install tauri-cli --version "^2"
cd src-tauri
cargo tauri build
```

The installer and the `.exe` end up in `src-tauri/target/release/bundle/`.
For development use `cargo tauri dev`.

## Layout

```
src-tauri/src/main.rs     window setup and command registration
src-tauri/src/store.rs    App ID parsing and store API lookup
src-tauri/src/steam.rs    SteamCMD install, download and progress parsing
src-tauri/src/games.rs    executable discovery, launching, opening folders
src-tauri/src/storage.rs  settings and library persistence
ui/                       HTML, CSS and JS of the interface
```

## Notes

SteamCMD is downloaded from Valve on first use (Windows). On Linux and macOS
install it yourself and make sure `steamcmd` is on your PATH.
