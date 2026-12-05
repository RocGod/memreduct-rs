<p align="center"><img src="icon/icon.png" width="128" alt="memreduct-rs icon"></p>

# memreduct-rs: free RAM cleaner for Windows 10 & 11

**memreduct-rs** is a free, tiny (about 330 KB) memory cleaner and RAM optimizer for Windows, written in Rust with no dependencies. It frees RAM by emptying working sets and the modified and standby page lists, runs from the system tray, can clean automatically on a timer, and can start with Windows.

This is a from-scratch Rust rebuild inspired by [Mem Reduct](https://github.com/henrypp/memreduct) by [Henry++](https://github.com/henrypp). Full credit to the original app and its author.

<p align="center"><img src="docs/app.png" width="346" alt="memreduct-rs main window: memory usage cards, Clean memory button and options"></p>

## Download

Get the latest from the [Releases page](https://github.com/RocGod/memreduct-rs/releases/latest):

- `memreduct-rs-setup-*.exe`: installer
- `memreduct-rs.exe`: portable, no install needed

Windows may show a SmartScreen warning because the exe is unsigned. Choose **More info → Run anyway**.

## Features

- Live memory usage cards with a one-click **Clean memory** button
- Choose what to clean: working sets, modified page list, standby list, low-priority standby list
- Auto-clean on a timer (1 minute to 24 hours, default 30)
- Middle-click to clean
- Start with Windows option and single-instance protection (launching it twice just shows the running window)
- Tray icon with Show / Clean memory / Start with Windows / Exit
- Dark UI; settings saved to `%APPDATA%\memreduct-rs\settings.txt`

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

`icon/icon.ico` is embedded as the exe and window icon. `icon/draw.py` regenerates the PNG and ICO (needs Pillow); `icon/icon.svg` is a scalable version.

## Credits

Based on the idea and feature set of the original [Mem Reduct](https://github.com/henrypp/memreduct) by Henry++ (GPL-3.0).

## License

GPL-3.0, see [LICENSE](LICENSE).
