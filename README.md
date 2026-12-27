# Allcade

All the games on your Windows PC in one place, wherever they were installed.

**[Download the installer](https://github.com/Firas443/Allcade/releases/latest/download/Allcade-Setup.exe)** (Windows 10 or 11, a few MB)

It adds Allcade to the Start menu, and you can uninstall it from Windows Settings. Prefer not to install anything? [Allcade.exe](https://github.com/Firas443/Allcade/releases/latest/download/Allcade.exe) is the same app in one file.

Windows may say "Windows protected your PC", because the app is not signed. Choose **More info**, then **Run anyway**.

## What it does

- Finds games from Steam, Epic, Xbox, Minecraft, Roblox, GOG, Ubisoft Connect, EA and Battle.net, and games in your own folders
- Scans the whole PC for games without a launcher
- Starts and stops games, and counts how long you play
- Shows how much space each game takes, and which ones you have twice
- Downloads the official art, or uses pictures you choose
- Two layouts, three sidebars, your own colors and six app icons
- Works with mouse, keyboard and controller

GOG, Ubisoft Connect, EA and Battle.net are new and have not been tried with real games yet. If something does not work, please [open an issue](https://github.com/Firas443/Allcade/issues).

## Good to know

- To find art, Allcade sends the names of your games to Steam and Microsoft.
- Settings, art and play time stay on your PC, in `%LOCALAPPDATA%\com.mygames.desktop`.
- Deleting a game sends its folder to the Recycle Bin, and always asks first.
- Allcade needs Microsoft's [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 already has it, and the installer adds it when it is missing.

## Build it yourself

Needs [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
cd src-tauri
cargo build --release
```

The app is then in `src-tauri/target/release`. It is made with Rust and [Tauri](https://tauri.app).

Game names, logos and art belong to their owners. Allcade is not connected to any of these stores.
