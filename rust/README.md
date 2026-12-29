# Native host (Rust)

A second Windows host for AsciiLive, written in Rust. It runs the same wallpapers, the same gallery and the same settings file as the .NET app, but **without a browser engine for the wallpapers**. The files in `wallpapers/` and `ui/` are used unchanged.

Created by [Benaboud Mohammed Islam](https://github.com/eng-Islam-Mohamed), with the help of Claude Code.

[Numbers](#numbers) · [How it works](#how-it-works) · [Differences](#differences-from-the-net-app) · [Build](#build) · [Structure](#structure) · [Tests](#tests) · [Licences](#licences)

## Numbers

Measured on one PC: Windows 11 (build 26300), Core i7-11800H, two monitors (3440 × 1440 and 1920 × 1080), profile *Balanced* (24 FPS), gallery closed.

| | .NET app 1.8.1 | Native host |
|---|---|---|
| Processes | 8 | 1 |
| Private memory (*Black hole*, both monitors) | 769 MB | 29 MB |
| Working set | 201 MB | 21 MB |
| CPU time | 24 % of one core | 34–39 % of one core |
| GPU engines | about 37 % | none |
| Download (ZIP) | 55 MB | 6 MB |

The memory is the point of this version. **The CPU time is higher**, because the grid is drawn by the processor and no longer by the graphics chip. While windows cover the desktop it is 0 %, and the working set falls to about 1 MB.

Other cases with the native host, both monitors: *Matrix* 26 MB private, *Lava lamp* (WebGL) 116 MB private, 67 % of one core and 11 % of the graphics chip. While the gallery is open, WebView2 runs and everything together takes 350–650 MB; after closing it about 37 MB. Imported videos take 100–150 MB for one monitor.

## How it works

- **JavaScript:** `Chakra.dll`, the engine that is part of Windows. If it is missing or does not know the syntax of a page, QuickJS takes over, which is built in.
- **The page:** `js/shim.js` gives the scripts the small part of a browser that they use: timers, canvas, `fetch`, `<video>`, events. There is no HTML layout and no CSS. Pages that draw on a canvas work, pages made of HTML elements do not.
- **The character grid:** `src/grid.rs` draws only the cells that changed, glow included, straight into the window. Text looks like in Chrome (ClearType shapes, averaged to grey).
- **Hot loops:** a few pieces of the shared scripts are replaced by native code while loading them (`src/patches.rs`). The files stay as they are. A test fails if a piece is not found any more after a script was edited.
- **WebGL:** goes through ANGLE to Direct3D 11. The graphics driver is only loaded for wallpapers that need it.
- **Gallery:** the existing HTML gallery in WebView2, which only runs while the window is open.

## Differences from the .NET app

- **No sandbox.** The .NET app runs wallpapers in the sandbox of Chromium. Here they run inside the program. They only see what `js/shim.js` offers: files of their own folder and the shared scripts, no other files and no processes. Community wallpapers get no network and only run in QuickJS, which has no just-in-time compiler. Own wallpapers get the network only if it is allowed in the settings. Built-in ones can only reach the weather service and the website of the project. An error in one of the engines would still be more serious than in a browser. The previews in the gallery run in WebView2 as before.
- **Chakra** still comes with Windows, but Microsoft develops it no further. QuickJS can run all built-in wallpapers, too, but heavy scenes then need five to ten times as long for a frame (40 to 70 ms).
- The update check only offers releases with the files `AsciiLive-native-win-x64.zip` or `AsciiLive-native-Setup-win-x64.exe`. Until a release has them, it says that there is nothing newer.
- The *Test window* mode does not react to the mouse.
- Videos are decoded by Windows without the graphics chip. A 4500 × 3000 video took 1 GB; the import therefore converts large videos to 720 lines, as in the .NET app.

Both programs use `%APPDATA%\AsciiLive\settings.json` and `Documents\AsciiLive`, so only one of them should run at a time.

**Not tested yet:** Windows 10 and Windows 11 up to 23H2 (their way to the desktop is there, but was never run), display scaling other than 100 % on the real desktop, a restart of Explorer, *Set as lock screen*, *Now playing* with real music, location, pausing on battery, and other PCs than the one above.

## Build

Needs [Rust](https://rustup.rs) (built with 1.101), Python 3 for the pack script, and a C compiler for QuickJS: either the Visual C++ build tools, or the target `x86_64-pc-windows-gnu` with [MinGW-w64](https://winlibs.com). It was only built with the second one so far.

```powershell
python rust/tools/pack.py --libs                  # once: fetches ANGLE and copies the WebView2 loader
cd rust
cargo run --release                               # start, uses ../wallpapers and ../ui
cargo run --release -- --data C:\temp\test        # with its own settings, next to an installed AsciiLive
python tools/pack.py                              # dist/AsciiLive-native and the ZIP
```

| Switch | |
|---|---|
| `--tray` | starts without the gallery |
| `--data <folder>` | own settings, wallpapers and WebView2 data; never touches autostart, screen saver or lock screen |
| `--exit` | ends the running copy (the one with the same `--data`) |
| `--dev` | developer tools in the gallery |
| `/s` | screen saver |
| `--render <wallpaper folder>` | runs a page without a window and prints times and memory |

`--render` knows `--size 1920x1080`, `--seconds 5`, `--png file.png`, `--query "still=1"`, `--real` (real time, for videos) and `--quick` (QuickJS).

## Structure

| | |
|---|---|
| `main.rs`, `app.rs` | start, main loop, tray, monitors, playlist, day and night, pausing |
| `desktop.rs`, `host.rs` | the place behind the icons, one window and one thread per wallpaper |
| `page.rs`, `js.rs`, `rewrite.rs`, `patches.rs` | a page, the two JavaScript engines, what is changed in scripts |
| `grid.rs`, `text.rs`, `canvas.rs`, `cells.rs`, `webgl.rs` | drawing |
| `video.rs`, `image.rs`, `import.rs` | videos, animated and still pictures, import |
| `gallery.rs`, `server.rs` | gallery window, files for WebView2 |
| `audio.rs`, `media.rs`, `stats.rs`, `clock.rs`, `net.rs` | sound spectrum, now playing, system data, sun times, downloads |
| `settings.rs`, `library.rs`, `loc.rs`, `community.rs`, `updates.rs`, `saver.rs`, `system.rs`, `hotkeys.rs`, `tray.rs`, `win.rs` | settings, wallpapers, texts and the connection to Windows |

`assets/texts.json` holds the texts of the program. `tools/texts.py` makes it from `src/AsciiLive/Settings/Loc.cs`; run it after changing a text there.

## Tests

`cargo test` runs the unit tests. Two more need the internet or a video file and are described where they are (`net.rs`, `import.rs`). To compare drawings, render a wallpaper with `--query still=1` and put the picture next to the `?still=1` page in Chrome. Scenes with random numbers from the graphics chip differ between two PCs, and here, too.

## Licences

The code of this folder is under the licence of the project, [CC BY-NC-SA 4.0](../LICENSE). The ZIP also contains ANGLE (BSD-3-Clause, the build of the Avalonia project), the WebView2 loader (BSD-3-Clause), QuickJS (MIT) and Rust packages under MIT, Apache-2.0 and similar licences. `tools/pack.py` writes all of them into `THIRD-PARTY.txt`.
