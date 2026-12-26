# SSU — Screenshot Utility

Capture a region, window or desktop on Windows or Linux Wayland, mark it up, then press **Ctrl+C** to copy or **Ctrl+S** to save. SSU closes after a successful export. The editor is built with Rust and egui.

## Screenshots

Click any screenshot to see it at full size.

<table>
  <tr>
    <td align="center" width="25%"><a href="docs/screenshots/editor.png"><img src="docs/screenshots/editor.png" alt="SSU with a mountain illustration open"></a><br>Editor</td>
    <td align="center" width="25%"><a href="docs/screenshots/arrows.png"><img src="docs/screenshots/arrows.png" alt="Arrow pointing to the peak of a chart"></a><br>Arrows</td>
    <td align="center" width="25%"><a href="docs/screenshots/numbers.png"><img src="docs/screenshots/numbers.png" alt="Two numbered pointers on the playback controls"></a><br>Numbered steps</td>
    <td align="center" width="25%"><a href="docs/screenshots/text.png"><img src="docs/screenshots/text.png" alt="Typing a gate number on a boarding pass"></a><br>Inline text</td>
  </tr>
  <tr>
    <td align="center" width="25%"><a href="docs/screenshots/shapes.png"><img src="docs/screenshots/shapes.png" alt="Rectangle and circle around a song title and play button"></a><br>Shapes</td>
    <td align="center" width="25%"><a href="docs/screenshots/highlighter.png"><img src="docs/screenshots/highlighter.png" alt="Passenger name and seat highlighted in yellow"></a><br>Highlighter</td>
    <td align="center" width="25%"><a href="docs/screenshots/pen.png"><img src="docs/screenshots/pen.png" alt="Hand-drawn arrow pointing to Open map"></a><br>Freehand pen</td>
    <td align="center" width="25%"><a href="docs/screenshots/line.png"><img src="docs/screenshots/line.png" alt="Green trend line drawn over a chart"></a><br>Lines</td>
  </tr>
  <tr>
    <td align="center" width="25%"><a href="docs/screenshots/pixelate.png"><img src="docs/screenshots/pixelate.png" alt="Pixelated passenger name and barcode"></a><br>Pixelation</td>
    <td align="center" width="25%"><a href="docs/screenshots/redact.png"><img src="docs/screenshots/redact.png" alt="Solid black boxes covering the song and artist"></a><br>Redaction</td>
    <td align="center" width="25%"><a href="docs/screenshots/blur.png"><img src="docs/screenshots/blur.png" alt="Two blurred labels on a chart"></a><br>Blur</td>
    <td align="center" width="25%"><a href="docs/screenshots/auto-blur.png"><img src="docs/screenshots/auto-blur.png" alt="Local text detection results and review reminder"></a><br>Auto blur</td>
  </tr>
  <tr>
    <td align="center" width="25%"><a href="docs/screenshots/palette.png"><img src="docs/screenshots/palette.png" alt="Choosing a custom arrow color"></a><br>Color picker</td>
    <td align="center" width="25%"><a href="docs/screenshots/selection.png"><img src="docs/screenshots/selection.png" alt="A label and arrow selected together"></a><br>Group selection</td>
    <td align="center" width="25%"><a href="docs/screenshots/crop.png"><img src="docs/screenshots/crop.png" alt="Selecting the top of a boarding pass"></a><br>Crop</td>
    <td align="center" width="25%"><a href="docs/screenshots/spotlight.png"><img src="docs/screenshots/spotlight.png" alt="Playback controls in a spotlight"></a><br>Spotlight</td>
  </tr>
</table>

## Get started

### Windows 10 and 11 (x64)

Download [SSU-Setup-x64.exe](https://github.com/renantmagalhaes/ssu/releases/latest/download/SSU-Setup-x64.exe) and its [SHA-256 checksum](https://github.com/renantmagalhaes/ssu/releases/latest/download/SSU-Setup-x64.exe.sha256), or [build the installer from source](#windows-build). The installer is unsigned. To check the download, run `Get-FileHash .\SSU-Setup-x64.exe -Algorithm SHA256` in PowerShell and compare the hash with the checksum file.

Run the installer to install SSU for your account in `%LOCALAPPDATA%\Programs\SSU`. Setup starts the notification area app and adds a Startup shortcut for future sign-ins.

1. Press **Print Screen** and drag over the frozen desktop. Press **Esc** or right-click to cancel.
2. Annotate the selection, then press **Ctrl+C** to copy or **Ctrl+S** to save. The tray app stays ready for the next screenshot.
3. Right-click the SSU icon for full screen, a delayed window capture or **Quit SSU**. For a window capture, move the pointer over the window within three seconds.

SSU handles plain Print Screen while the tray app runs. It leaves modified shortcuts such as **Alt+Print Screen** and **Win+Print Screen** alone. Quitting releases the key immediately. Use **SSU - Enable Print Screen** in Start to resume. If another screenshot utility intercepts the same key, disable its competing shortcut.

To remove SSU, close any open editors and uninstall **SSU - Screenshot Utility** from **Settings → Apps**. The uninstaller stops the listener and removes its shortcuts. SSU leaves the Windows Print Screen preference untouched, so the existing behavior resumes. Your screenshots and `%APPDATA%\ssu\settings.toml` are retained.

For a one-off capture, run `ssu.exe` directly. Only `ssu.exe --listen` starts the tray app. For command-line use in PowerShell, pipe output to `Out-String` to wait for this GUI executable, for example `.\ssu.exe --fullscreen --save | Out-String`.

Window capture requests the window's own pixels first. Some applications can return a blank or partial image. If isolation fails, SSU can show the visible area for review. Direct window exports require `--allow-window-region` to permit this fallback.

**Auto blur** is optional on Windows. Install 64-bit Tesseract 5 with English data in `%ProgramFiles%\Tesseract-OCR`, or set `SSU_LIBRARY_DIR` to the absolute folder containing `libtesseract-5.dll` and its dependencies. The default model folder is `tessdata` inside that directory. Restart the tray app after changing environment variables.

### Linux Wayland

Download `SSU-x86_64.AppImage` and its checksum from the [latest release](https://github.com/renantmagalhaes/ssu/releases/latest). From the folder containing both files, verify the download and install it on your PATH.

```sh
sha256sum --check SSU-x86_64.AppImage.sha256 && \
  install -Dm755 SSU-x86_64.AppImage ~/.local/bin/ssu
```

You can also [build the AppImage](#portable-appimage) or [compile SSU from source](#build-and-test).

#### Assign a shortcut

1. Open your desktop’s keyboard shortcut settings or your compositor’s key binding configuration.
2. Add a custom shortcut that launches `ssu`. If the launcher cannot find it, use the full path printed by `command -v ssu`.
3. Assign **Print Screen** or another free key. If Print Screen already opens a screenshot tool, reassign that binding first.

Your desktop launches SSU on demand. No SSU background service is required.

#### Wayland capture

SSU checks the capture protocols available in your session. Where supported, it uses `slurp` to select a region and `grim` to capture it. Otherwise it asks your desktop’s [XDG Screenshot portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html) for a screenshot.

With `--window`, SSU uses `mmsg` to find the window under the pointer and asks `grim` to capture it in isolation. If isolation is unavailable, the editor can open a screenshot of the window’s visible area instead. **Check for overlapping windows** appears above the image when this happens. Anything covering the window, including notifications, may be visible in the screenshot.

When you skip the editor with `--window --copy` or `--window --save`, SSU disables this fallback by default. Add `--allow-window-region` to allow visible-area capture without review. Desktops without direct window capture need a version 3 Screenshot portal with an active-window or window-picker target.

The portal controls permission prompts and capture modes. You may need to choose the region or entire screen in its picker, even with `--fullscreen`. If it returns the whole screen, press **K** in the editor and drag to crop before exporting. Use the editor to review the capture before trying `--copy` or `--save`, which skip this step.

If neither capture method is available, open a screenshot from your desktop’s own tool with `ssu --edit` or pipe an image to `ssu --stdin`.

## Capture and edit

```sh
ssu                         # Select a region or open the desktop picker
ssu --window                # Capture the window under the pointer or the active window
ssu --fullscreen            # Request the entire screen
ssu --delay 3               # Wait three seconds before capture
ssu --edit image.png        # Open PNG, JPEG or WebP
ssu --stdin < image.png     # Read an image from standard input
ssu --copy                  # Copy the capture without opening the editor
ssu --fullscreen --save     # Save directly and print the saved path
```

| Shortcut | Action |
| --- | --- |
| Ctrl+C | Copy as PNG and close |
| Ctrl+S | Open Save As, or save directly if enabled |
| Ctrl+Shift+S | Always open Save As |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo |
| V | Select, move or resize an annotation by dragging its selection box corners |
| Shift while resizing | Keep the selection’s aspect ratio |
| Ctrl++ / Ctrl+- | Increase or decrease selected annotations, the current tool size when nothing is selected, or the active draft/text size while drawing or typing |
| Right-click an annotation | Switch to Select and select the topmost annotation under the pointer |
| Ctrl+A in Select mode | Select all annotations. Drag any selected item to move them together. |
| Delete / Ctrl+D | Remove / duplicate selection |
| A / L | Arrow / line |
| R / E | Rectangle / ellipse, with optional fill |
| P / H | Pen / highlighter |
| T | Click the image to type, click a label to edit it or drag it to move |
| Enter / Shift+Enter | Finish editing / insert a line break |
| N | Click for a numbered circle or drag from the number to the point you want to indicate |
| B / M / X | Blur / pixelate / opaque black redaction |
| O / K | Elliptical spotlight / crop |
| Shift while drawing | Snap lines and arrows to 45° or constrain a shape or crop to a square |
| Space+drag / middle drag | Pan |
| Scroll / Ctrl+0 | Zoom / fit |
| Esc | Cancel the current operation, clear selection or discard and exit |

In Select mode, drag any corner of the selection box to resize the selected annotations. Hold Shift while dragging to keep the aspect ratio. Selections containing text or numbered steps always resize proportionally. Ctrl++ and Ctrl+- scale selected annotations in place. With nothing selected they adjust the current tool size. The same keys resize the active annotation while you are still drawing it with the mouse held, and resize text while editing. Ctrl+D duplicates the selected annotations together. Delete removes them together. One undo reverses each group action. Click empty space or press Esc to clear the selection.

While editing, drag the purple handle to move the text box. Use the palette and size slider to change the label. Click away or press Enter to finish. Esc cancels the current edit. Ctrl+C copies selected characters when text is highlighted. With no text selected, it copies the whole screenshot and closes SSU. You can also double-click text with the Select tool to edit it.

Numbered circles and pointers use the same sequence. Dragging shows the pointer before release. For a very short drag, the circle shifts back just enough to keep the tip visible. Use Select to move the number and its tip together.

Use the gear to choose a folder and enable direct saving. Direct saves use timestamped filenames in the configured folder, initially Screenshots inside your Pictures directory if available. The native dialog starts with a suggested PNG filename. Cancelling leaves the editor open. Linux settings live in `$XDG_CONFIG_HOME/ssu/settings.toml`, normally `~/.config/ssu/settings.toml`. On either platform, set `SSU_CONFIG_DIR` to use a different folder for `settings.toml`.

## Privacy

The editor keeps its undo history in memory. When using the screenshot portal, your desktop may also save an unedited original. Redactions in SSU apply only to the exported image. Check your desktop’s screenshot folder before sharing it.

Finish dragging before you copy or save. SSU exports a flattened PNG without the original image metadata. It clears hidden color values in fully transparent input pixels. Newly saved screenshots and settings use owner-only permissions on filesystems that support them. Clipboard managers may keep a copy after SSU closes.

**Auto blur** detects text lines on the original crop locally with Tesseract. The AppImage ships only the English model. Each detection becomes a movable blur and the entire batch can be undone in one step. Review every result. OCR may miss text, and blur or pixelation can leave information readable. Use the solid redaction tool for secrets and check the exported image.

For other languages, install the desired Tesseract models locally and set `SSU_OCR_LANGUAGES` to their codes joined by `+`. The AppImage uses the system model directory for a custom language list. Set `TESSDATA_PREFIX` to a directory containing all requested `.traineddata` files if they are installed elsewhere. SSU does not download models or choose languages from the desktop locale.

## Build and test

### Windows build

Use Rust 1.95 or newer on Windows x64. For the GNU toolchain, add MinGW-w64 GCC and `windres` to PATH. For MSVC, use a Visual Studio x64 developer shell with the C++ build tools and Windows SDK. To build the installer, add NSIS 3's `makensis.exe` to PATH.

```powershell
cargo test --locked --release
cargo clippy --locked --release --all-targets -- -D warnings
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\packaging\build-windows.ps1
```

The script writes `ssu.exe`, `SSU-Setup-x64.exe` and its SHA-256 checksum to `target\release`. These local builds are unsigned. With Tesseract and English data installed, use `cargo test --locked --release -- --include-ignored` for the live OCR test.

To check installation in a clean Windows test account, run `packaging\test-windows.ps1` after packaging. It temporarily installs SSU, checks the listener, startup entry and single-instance behavior, then uninstalls it and checks cleanup. It skips existing installations. Add `-TestPrintScreen` to simulate one keypress and cancel the picker. If the listener fails, the normal screenshot tool may run or replace the clipboard.

### Linux build

Use Rust 1.95 or newer, Cargo, a C compiler, pkg-config, and the Wayland and xkbcommon development libraries. Install the portal backend recommended for your desktop. SSU uses `wl-copy` from wl-clipboard for copying and Tesseract 5 with English language data for local OCR. Direct window capture uses the compositor’s `mmsg` helper. Isolating a window requires grim 1.5 or later and the Wayland foreign toplevel capture protocols. Older grim versions can capture visible window areas, regions and screens through wlr-screencopy.

For example, on openSUSE Tumbleweed the following commands include the optional direct capture tools.

```sh
sudo zypper install gcc pkg-config wayland-devel libxkbcommon-devel \
  grim slurp wl-clipboard libtesseract5 tesseract-ocr-traineddata-eng \
  xdg-desktop-portal
cargo build --locked --release
target/release/ssu --help
cargo test --release -- --include-ignored
cargo clippy --release --all-targets -- -D warnings
```

Ordinary `cargo test` skips the live OCR test. The editor loads libtesseract 5 on demand, so the Tesseract command is unnecessary. The native Save As dialog uses the XDG desktop portal. Use a backend that supports FileChooser for saving and Screenshot for portal capture. A working graphics driver is required for the editor.

## Portable AppImage

Run `packaging/build-appimage.sh` on any x86-64 Linux host with Docker and BuildKit. It builds the release image inside the Debian 12 container defined by `packaging/Dockerfile` and writes `target/release/SSU-x86_64.AppImage`. Build artifacts are ignored by Git.

Debian 12 provides a glibc 2.36 baseline, so the same AppImage runs on Debian 12 and Debian 13, openSUSE Tumbleweed and other newer Wayland desktops. The container builds grim 1.5 from checksum-verified source with newer Wayland protocol definitions while retaining the Debian 12 runtime baseline.

`packaging/package-appimage.sh` runs inside the container. It compiles with Rust 1.95, remaps local source paths, checks the editor binary for the build user’s home directory, and bundles the editor, grim, slurp, wl-copy, cat, Tesseract 5, its English model and the non-glibc helper libraries from Debian 12. Bundled helpers and libraries use private `$ORIGIN` runpaths, and SSU loads the bundled OCR library explicitly instead of setting a global `LD_LIBRARY_PATH`, so host tools and the graphics stack keep using host libraries. It also records the Debian package inventory and available copyright notices under `usr/share/packages.txt` and `usr/share/licenses/`.

The AppImage does not bundle glibc or graphics drivers. The host must provide glibc 2.36 or newer, a Wayland compositor and client libraries, XKB keyboard data, a working graphics stack and a desktop portal backend. On minimal Debian systems, install `libwayland-client0`, `libwayland-cursor0`, `libxkbcommon0` and `xkb-data` alongside your graphics drivers. For systems older than glibc 2.36, rebuild against an older baseline that also provides Tesseract 5.

The packaging script downloads the upstream AppImage type 2 runtime on first use and verifies a pinned SHA-256 digest. If the upstream rolling asset changes, verify the new digest independently before updating the script. Normal AppImage mounting uses FUSE. Try `./target/release/SSU-x86_64.AppImage --appimage-extract-and-run` when FUSE is unavailable. For public distribution, validate on target distributions and review third-party licenses and source distribution obligations. The included package inventory and license files are a starting point.

## Code layout

- `src/platform/capture.rs` selects direct Wayland capture or the desktop portal.
- `src/platform/capture/window.rs` finds and captures the window under the pointer.
- `src/platform/windows.rs` and `src/platform/windows/` implement Windows capture, selection, clipboard and the Print Screen listener.
- `packaging/windows.nsi` installs and removes the Windows app and its shortcuts.
- `src/platform.rs` handles the clipboard, settings and file dialogs.
- `src/document.rs` stores annotations, crop and history in image coordinates.
- `src/render.rs` rasterizes edits for both preview and PNG export.
- `src/app/` contains the canvas interactions, toolbar and dialogs.
- `src/ocr.rs` isolates the Tesseract C interface.
