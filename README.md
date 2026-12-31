<p align="center"><img src="icon/icon.png" width="128" alt="memreduct-rs icon"></p>

# memreduct-rs: free RAM cleaner for Windows 10 & 11

**memreduct-rs** is a free, tiny (about 330 KB) memory cleaner and RAM optimizer for Windows, written in Rust with no dependencies. It frees RAM by emptying working sets, the file cache, registry cache and the modified and standby page lists, runs from the system tray, can clean automatically on a timer, and can start with Windows.

This is a from-scratch Rust rebuild inspired by [Mem Reduct](https://github.com/henrypp/memreduct) by [Henry++](https://github.com/henrypp). Full credit to the original app and its author.

<p align="center"><img src="docs/app.png" width="546" alt="memreduct-rs main window: sidebar, memory usage cards and Clean memory button"></p>

## Download

Get the latest from the [Releases page](https://github.com/RocGod/memreduct-rs/releases/latest):

- `memreduct-rs-setup-*.exe`: installer
- `memreduct-rs.exe`: portable, no install needed

Windows may show a SmartScreen warning because the exe is unsigned. Choose **More info → Run anyway**.

## Features

- Sidebar window (Dashboard, Regions, Auto clean, Tray icon, General, About) in a dark theme with the Windows accent colour
- Live physical memory, page file and system cache usage with a one-click **Clean memory** button
- The same eight regions as Mem Reduct: working set, system file cache, modified file cache, modified page list, standby list, standby list (priority 0), registry cache, combine memory lists
- Auto clean when memory use reaches a threshold (default 90%, 30 s cooldown) and/or on a timer (1 minute to 24 hours); standby/modified lists are skipped unless allowed
- Tray icon shows the percentage and turns orange at the warning level and red at the danger level; the tooltip shows all three usages
- Result notification (with optional sound), confirmation prompt, log file (`clean.log`), always on top, start in the tray
- Global hotkey (Ctrl+F1 to F12), middle-click to clean, start with Windows, single-instance protection
- Updates: checks GitHub releases at start and every 24 hours (optional, under General), asks before installing, then downloads the new `memreduct-rs.exe`, swaps it in and restarts. Declining remembers that version; **Check for updates** on the About page always asks
- Languages: English, 简体中文, 繁體中文 and Français. It follows the Windows display language by default; change it under General, Language
- Command line: `-clean`, `-clean:full`, `-minimized`, `-help`
- Settings saved to `%APPDATA%\memreduct-rs\settings.txt`

## Requirements

- Windows 10/11, 64-bit
- Administrator rights. The app relaunches itself elevated (UAC prompt) because cleaning memory lists needs them.

## Build

Needs Rust (the `x86_64-pc-windows-gnu` toolchain) and MinGW's `windres` and `ar` on `PATH`, which `build.rs` uses to embed the icon.

```
cargo build --release
```

The executable is `target\release\memreduct-rs.exe` (about 320 KB).

## Icon

`icon/icon.ico` is embedded as the exe and window icon. `icon/icon.svg` is the source; the PNG and ICO are rendered from it.

## Credits

Based on the idea and feature set of the original [Mem Reduct](https://github.com/henrypp/memreduct) by Henry++ (GPL-3.0).

## License

GPL-3.0, see [LICENSE](LICENSE).
