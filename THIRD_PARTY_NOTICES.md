# Third-party notices

VideoDrop's own code is licensed under the Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).
This file lists the other software VideoDrop uses, how it uses it, and under which license.
It is not legal advice; check the license of each component before redistributing.

## 1. Programs that VideoDrop runs

| Program | Used for | License | How it reaches the user |
|---|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | reading links, listing formats, downloading | Source code: Unlicense. **Release executables: GPLv3+** (yt-dlp states that the PyInstaller-bundled executables include GPLv3+ code, so the combined work is GPLv3+) | **Windows installer: bundled** (unpacked folder). Linux, macOS and Windows updates: downloaded by the app from yt-dlp's official GitHub releases |
| [FFmpeg](https://ffmpeg.org/) (+ ffprobe) | merging, converting, checking files | LGPL-2.1+ or **GPL-2+/3+** depending on the build; the builds the app downloads are the GPL builds of [yt-dlp/FFmpeg-Builds](https://github.com/yt-dlp/FFmpeg-Builds) (Windows, Linux) and of [ffmpeg.martin-riedl.de](https://ffmpeg.martin-riedl.de) (macOS) | Not bundled. Downloaded by the app on the user's computer, or installed with the system package manager (`apt`, `dnf`, `pacman`, `brew`), or already present |
| [Deno](https://deno.com/) | JavaScript runtime used by yt-dlp (needed for YouTube) | MIT | Not bundled. Downloaded by the app from Deno's official GitHub releases |

System programs called by the app, never shipped with it: `curl`, `unzip`, `tar`, `xz`,
`pkexec` (polkit), `apt-get` / `dnf` / `pacman` / `brew`, and on Windows PowerShell, `tar.exe`,
`curl.exe`, `taskkill.exe`.

### GPL obligations for the Windows installer (yt-dlp)

The Windows installer contains the yt-dlp program as separate files, started by VideoDrop as a
separate process. The license text is installed with the application
(`licenses/GPL-3.0.txt`) and is in this repository ([licenses/GPL-3.0.txt](licenses/GPL-3.0.txt)).
The **corresponding source code** of the bundled yt-dlp is available from yt-dlp's repository:
<https://github.com/yt-dlp/yt-dlp> — choose the tag that matches the version written in the
`VERSION` file next to `yt-dlp.exe` in the installed `tools` folder (the same version number is
the name of the release at <https://github.com/yt-dlp/yt-dlp/releases>). This is also a written
offer: if you cannot get it there, open an issue in this repository and the source will be provided.

## 2. Libraries compiled into VideoDrop

Direct dependencies of the Rust engine (`src-tauri/Cargo.toml`). All are available under
`MIT` and/or `Apache-2.0`:

| Crate | License |
|---|---|
| [tauri](https://github.com/tauri-apps/tauri), tauri-build | Apache-2.0 OR MIT |
| tauri-plugin-dialog, tauri-plugin-opener, tauri-plugin-single-instance | Apache-2.0 OR MIT |
| [serde](https://github.com/serde-rs/serde), [serde_json](https://github.com/serde-rs/json) | MIT OR Apache-2.0 |

These crates pull in many transitive dependencies (hundreds). Their licenses are permissive or
weak-copyleft ones that allow redistribution of a binary, but the complete list is **not**
reproduced here. Generate it for a given release with:

```bash
cargo install cargo-about          # once
cd src-tauri
cargo about init                   # once: creates about.toml and about.hbs
cargo about generate about.hbs > ../THIRD_PARTY_CRATES.html
```

(`cargo install cargo-license && cargo license` gives a shorter summary.)

The interface is plain HTML, CSS and JavaScript written for this project; it uses no JavaScript
library and no web font.

## 3. Web view used to display the interface

VideoDrop does not ship a browser: it uses the one of the system.

| System | Component | License / terms |
|---|---|---|
| Windows | Microsoft Edge WebView2 Runtime | Microsoft's proprietary Evergreen runtime. The installer downloads Microsoft's bootstrapper when the runtime is missing (it is already present on Windows 11 and on current Windows 10) |
| Linux | WebKitGTK 4.1 and GTK 3 (system libraries, dependencies of the `.deb` / `.rpm`) | LGPL-2.1+ |
| macOS | WKWebView (part of the system) | Apple |

## 4. Tools used to build the packages (not shipped)

| Tool | License |
|---|---|
| [Tauri CLI](https://github.com/tauri-apps/tauri) (`@tauri-apps/cli`) | Apache-2.0 OR MIT |
| Rust toolchain, Cargo | Apache-2.0 OR MIT |
| Node.js | MIT |
| NSIS (Windows installer), used by the Tauri bundler | zlib/libpng-style |
| linuxdeploy and its plugins (AppImage), downloaded by the Tauri bundler | MIT |

## 5. Trademarks

YouTube is a trademark of Google LLC. FFmpeg is a trademark of Fabrice Bellard. Windows and Edge
are trademarks of Microsoft. macOS is a trademark of Apple Inc. All other names belong to their
owners. VideoDrop is an independent project, not affiliated with or endorsed by any of them.
