<div align="center">

# VideoDrop

**Paste a link. Pick a quality. Get the video or the audio.**

A light desktop downloader for Windows, macOS and Linux, built on
[yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/) and
[Deno](https://deno.com/).

[![CI](https://github.com/blackpi2000/videodrop/actions/workflows/ci.yml/badge.svg)](https://github.com/blackpi2000/videodrop/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/blackpi2000/videodrop?include_prereleases)](https://github.com/blackpi2000/videodrop/releases)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

</div>

> **Early version (0.1.0).** VideoDrop is young: it has not yet been tested on every system
> and every site. Expect rough edges and please
> [open an issue](https://github.com/blackpi2000/videodrop/issues/new/choose)
> when you meet one.

## Contents

- [Features](#features) · [Installation](#installation) · [System requirements](#system-requirements)
- [Supported sites](#supported-sites) · [The tools VideoDrop uses](#the-tools-videodrop-uses) · [Usage](#usage)
- [Building from source](#building-from-source) · [Making a release](#making-a-release)
- [Security](#security) · [Known limits](#known-limits) · [Legal notice](#legal-notice)
- [Contributing](#contributing) · [License](#license)

## Features

- Automatic analysis of the pasted link: title, duration, thumbnail.
- Videos and **playlists** (500 items at most), with thumbnails and a selection of the videos.
- Choice of quality: every resolution offered for a video, **M4A**, or **MP3** (128 to 320 kb/s).
  For a playlist, one choice applies to the whole selection.
- Live progress: percentage, size, speed, time left.
- Pause, resume and cancel each download; several downloads can be queued.
- Downloads resume after a network cut or after the application is closed.
- File names: `Full title-videodrop.ext`.
- Checks files already downloaded and **repairs** incomplete or damaged ones automatically.
- **Tool management at launch**: yt-dlp, FFmpeg and Deno are checked, installed when missing,
  and updates are offered (with progress and time left).
- Light or dark theme that **follows the system setting**.
- **10 languages**: English, Chinese, Hindi, Spanish, French, Arabic (right-to-left),
  Portuguese, Russian, Japanese and German. The language of the computer is chosen
  automatically; the round button at the bottom right changes it.
- **Subtitles**: choose languages (published or automatic), saved as `.srt` files next to the
  video or embedded in it (video only).
- Stays light: yt-dlp and FFmpeg run at reduced priority, and only one download runs at a time
  on a dual-core processor.

## Installation

Download the file for your system from the
[**Releases** page](https://github.com/blackpi2000/videodrop/releases/latest).

| System | File | Notes |
|---|---|---|
| Windows 10 / 11, 64-bit (Intel, AMD) | `VideoDrop_<version>_x64-setup.exe` | Installer. yt-dlp is included. |
| Windows 11 on ARM | `VideoDrop_<version>_arm64-setup.exe` | **Experimental**, see [Windows on ARM](#windows-on-arm). |
| macOS 10.15 or newer, Intel **and** Apple Silicon | `VideoDrop_<version>_universal.dmg` | One file for both processors. |
| Debian, Ubuntu, Mint… 64-bit | `VideoDrop_<version>_amd64.deb` | `sudo apt install ./VideoDrop_*_amd64.deb` |
| Debian, Ubuntu, Raspberry Pi OS (64-bit)… ARM64 | `VideoDrop_<version>_arm64.deb` | `sudo apt install ./VideoDrop_*_arm64.deb` |
| Fedora, openSUSE, RHEL family | `VideoDrop-<version>-1.x86_64.rpm` / `.aarch64.rpm` | `sudo dnf install ./VideoDrop-*.rpm` |
| Any Linux | `VideoDrop_<version>_amd64.AppImage` / `_aarch64.AppImage` | `chmod +x` then run. Needs `libfuse2`. |

**32-bit systems are not supported** (32-bit Windows, 32-bit Linux, ARMv7 / Raspberry Pi OS 32-bit):
Deno and the FFmpeg builds VideoDrop relies on are not published for them. See
[Known limits](#known-limits).

Check a download against `SHA256SUMS.txt` from the same release:

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing        # Linux
shasum -a 256 -c SHA256SUMS.txt --ignore-missing    # macOS
```
```powershell
Get-FileHash .\VideoDrop_0.1.0_x64-setup.exe -Algorithm SHA256   # Windows: compare by eye
```

### Windows

1. Run the installer. SmartScreen may say "Windows protected your PC" because the installer is
   not code-signed yet: click **More info → Run anyway**.
2. If the WebView2 runtime is missing (Windows 10 only), the installer downloads it.

### macOS

The application is ad-hoc signed but **not notarized**, so macOS blocks it at first launch:

1. Open the `.dmg` and drag VideoDrop to **Applications**.
2. Try to open it once, then go to **System Settings → Privacy & Security** and click
   **Open Anyway** (older macOS: right-click the app → **Open**).
3. If macOS says the app is "damaged", run
   `xattr -dr com.apple.quarantine /Applications/VideoDrop.app` in a terminal.

### Linux

- `.deb` / `.rpm`: your package manager installs the dependencies (WebKitGTK, `curl`, `unzip`,
  `tar`, `xz`).
- `.AppImage`: install `libfuse2` (`libfuse2t64` on Ubuntu 24.04 and Debian 13) and make the
  file executable. Without FUSE: `./VideoDrop*.AppImage --appimage-extract-and-run`.
- The first time FFmpeg is missing, VideoDrop asks for your password (through `pkexec`) to
  install it with `apt`, `dnf` or `pacman`; if you refuse, it downloads its own copy.

### Windows on ARM

The ARM64 installer is cross-compiled and has **not been tested on real hardware by the author**.
It includes the native ARM64 yt-dlp when one is published, and downloads the ARM64 FFmpeg build
and Deno for ARM64 Windows. The 64-bit Intel installer also runs on Windows 11 ARM through
Microsoft's emulation, and is the safer choice if the ARM64 build gives you trouble.

## System requirements

| | Minimum | Recommended |
|---|---|---|
| **Windows** | Windows 10 version 1709 (build 16299) or newer, 64-bit, with the WebView2 runtime (included in Windows 11 and in current Windows 10 updates) | Windows 10 22H2 / Windows 11 |
| **macOS** | macOS 10.15 Catalina | macOS 12 Monterey or newer (Apple Silicon or Intel) |
| **Linux** | 64-bit (x86-64 or ARM64), glibc 2.35 or newer, GTK 3, WebKitGTK 4.1 (`libwebkit2gtk-4.1`) | A current desktop distribution |
| **Processor** | Dual-core | Quad-core |
| **Memory** | 2 GB | 4 GB |
| **Disk** | About 500 MB for the application and its tools, plus room for your downloads | |
| **Network** | Internet access (HTTPS) | |

Why these numbers:

- **Windows 10 1709+**: Deno 2 requires it, and the current yt-dlp Windows build requires
  Windows 10. (Tauri itself runs on older versions, but VideoDrop's tools do not.)
- **macOS 10.15**: the minimum of the Tauri 2 runtime. The FFmpeg build VideoDrop downloads for
  Intel Macs stops receiving new versions in January 2027.
- **Linux glibc 2.35**: the Linux packages are built on Ubuntu 22.04. This covers
  **Ubuntu 22.04+, Debian 12+, Linux Mint 21+, Fedora 36+, openSUSE Leap 15.5+**, Raspberry Pi OS
  based on Debian 12 or newer (64-bit), and most current rolling distributions.
  CentOS / RHEL 8 and Ubuntu 20.04 are too old.
- **yt-dlp** itself needs a recent version (2025.11.12 or newer, which VideoDrop checks) and
  **Deno 2.3.0 or newer** to solve the challenges some sites present.

Tested by the author on Debian 13 "trixie" (x86-64) during development.

## Supported sites

VideoDrop uses yt-dlp, which supports a very large number of sites
([official list](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md)).
No site is guaranteed: sites change often, and updating yt-dlp (the **Tools** window) often fixes
a problem. Private videos and videos that need a login (VideoDrop has no account login) and
DRM-protected content do not work.

## The tools VideoDrop uses

No tool is compiled into the program. Except for the Windows installer, which contains yt-dlp as
separate files, the tools are found on the computer or installed at launch.

| Tool | Role | License | Where it comes from |
|---|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Analyses links and downloads | Unlicense (source); release executables GPLv3+ | Windows: inside the installer. Linux, macOS: downloaded from the official releases. |
| [FFmpeg + ffprobe](https://ffmpeg.org/) | Merging, conversion to MP3 / M4A, subtitles | GPL builds (LGPL/GPL) | Used if already installed; otherwise `apt` / `dnf` / `pacman` on Linux, or a static build downloaded into the `tools` folder. |
| [Deno](https://deno.com/) | JavaScript runtime used by yt-dlp for some sites | MIT | Downloaded from the official releases into `tools`. |
| `curl`, `unzip`, `tar`, `xz`, `pkexec` / PowerShell | Downloading and unpacking | Various | Part of the system (dependencies of the Linux packages). |

Full details, licenses of the Rust libraries and the GPL source offer:
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

| System | `tools` folder |
|---|---|
| Windows | `%LOCALAPPDATA%\VideoDrop\tools` |
| Linux | `~/.local/share/VideoDrop/tools` |
| macOS | `~/Library/Application Support/VideoDrop/tools` |

- Tools are searched in `tools`, in the PATH and in a few usual places (WinGet, Scoop, Homebrew…).
- Downloads use HTTPS, and the SHA-256 fingerprint is compared with the one published with the
  release.
- The `tools` folder is added to the user's PATH after an installation.
- An installation or update is refused while a download is active.

## Usage

1. Launch VideoDrop. The first time, let the installation of the tools finish.
2. Paste a link: the analysis starts (abandoned after 3 minutes).
3. Click **Download** and choose the quality.
4. Follow the progress in the list; finished downloads move to **Downloads**.

Partial files are kept in a hidden `.videodrop-tmp` folder inside the destination folder until
the download is finished.

## Building from source

### Prerequisites

- [Node.js](https://nodejs.org/) 20 or newer
- [Rust](https://rustup.rs/) 1.77 or newer
- The [Tauri system prerequisites](https://v2.tauri.app/start/prerequisites/)

On Debian or Ubuntu:

```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf xdg-utils
```

### Run in development

```bash
git clone https://github.com/blackpi2000/videodrop.git
cd videodrop
npm install
npm run icons      # makes the icons from app-icon.png
npm run dev
```

### Check the project without compiling

```bash
npm run check      # JSON, JavaScript syntax, languages, versions, accidental secrets
cargo check --manifest-path src-tauri/Cargo.toml
```

### Create the installers for your own system

```bash
npm run package            # every format your system can make → installers/
npm run package -- deb     # a single format
```

| Build system | Formats |
|---|---|
| Linux | `.deb`, `.AppImage`, `.rpm` |
| Windows | `.exe` (NSIS) |
| macOS | `.dmg` |

A system builds only its own packages; for the others use [GitHub Actions](#making-a-release).
On Windows, `npm run dev`, `npm run build` and `npm run package` first run
`scripts/fetch-ytdlp.mjs`, which prepares yt-dlp for the installer — do not call `tauri build`
directly before that.

`src-tauri/target/` is the Rust build cache and can weigh several GB: `npm run clean` removes it.

### Build for other processors

Install the Rust target, then pass it to `npm run package`:

```bash
rustup target add aarch64-unknown-linux-gnu      # example: ARM64 Linux built on x86-64 (needs a cross toolchain)
npm run package -- deb --target aarch64-unknown-linux-gnu
```

Cross-compiling Linux packages needs the target's libraries and linker and is easier on a native
ARM64 machine or runner — which is what the release workflow does. On macOS,
`--target universal-apple-darwin` makes one app for Intel and Apple Silicon (add both Rust
targets first: `aarch64-apple-darwin` and `x86_64-apple-darwin`). On Windows,
`--target aarch64-pc-windows-msvc` with `VD_TARGET_ARCH=arm64` builds the ARM64 installer
(add the "ARM64 build tools" component to Visual Studio).

| Platform | Rust target | Built by the release workflow |
|---|---|---|
| Windows x64 | `x86_64-pc-windows-msvc` | yes |
| Windows ARM64 | `aarch64-pc-windows-msvc` | yes (experimental) |
| macOS Intel + Apple Silicon | `universal-apple-darwin` | yes |
| Linux x64 | `x86_64-unknown-linux-gnu` | yes |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | yes (native ARM64 runner) |
| Windows 32-bit, Linux 32-bit, ARMv7 | — | **no** (the tools do not exist for them) |

## Making a release

Releases are built by [`release.yml`](.github/workflows/release.yml) on GitHub's own machines:

```bash
# 1. set the same version in package.json, src-tauri/Cargo.toml and src-tauri/tauri.conf.json
# 2. describe the changes in CHANGELOG.md, then
npm run check
git commit -am "Release 0.1.0"
git tag v0.1.0
git push && git push --tag
```

The tag starts the build of all installers and fills a **draft** release, followed by
`SHA256SUMS.txt`. Test the files, edit the notes if you want, then press **Publish release**.
A manual run (**Actions → Release → Run workflow**) builds everything as downloadable workflow
artifacts without touching the releases.

## Project structure

```
src/                 interface (HTML, CSS, JavaScript, no bundler)
  i18n.js, lang/       interface languages (one file per language)
  engine.js            translation of the messages coming from the Rust engine
src-tauri/src/       Rust engine
  downloader.rs        analysis and download commands
  job.rs               how a download proceeds, automatic repair
  library.rs           names, checking and registry of the files
  installer.rs         checking, installing and updating the tools
  tools.rs             finding and launching the tools
  progress.rs          percentage, speed, time left
  setup.rs, theme.rs   commands of the "Tools" window and desktop theme
  checksum.rs, memo.rs SHA-256 fingerprints and startup memory
scripts/             yt-dlp preparation (Windows), installers, checks
.github/             workflows, issue and pull request templates
licenses/            license texts shipped with the Windows installer
```

## Security

- Only `http://` and `https://` links are accepted; programs are started with an argument list,
  never through a command interpreter.
- Strict content security policy and minimal permissions for the window.
- A SHA-256 fingerprint detects a damaged file or one different from the published one; it
  cannot detect a compromised publication itself.
- No independent security audit has been done.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Known limits

- No account login, no DRM-protected content.
- Playlists are limited to 500 items.
- After closing, unfinished downloads come back paused.
- "Best quality" may produce a format some players cannot play (try VLC).
- No 32-bit support (see [Installation](#installation)).
- macOS: the FFmpeg builds for Intel Macs stop receiving new versions in January 2027
  (source: [ffmpeg.martin-riedl.de](https://ffmpeg.martin-riedl.de)).
- Installers are not code-signed (Windows) or notarized (macOS) yet.
- Subtitles: no download of subtitles alone (without the video); embedding has not been tested
  with every site.
- A few rare engine messages are not translated and appear in English.

## Legal notice

VideoDrop is a general-purpose tool. **Only download content you have the right to save**:
your own, content under a license that allows it, public domain, or where the law of your country
and the terms of the site allow it. The terms of many sites, including YouTube, restrict
downloading, and some countries restrict copying even for private use. You alone are responsible
for what you download.

VideoDrop does not host, provide or index any content and does not remove protections (DRM).
The software is provided "as is", without warranty (see [LICENSE](LICENSE)).

VideoDrop drives third-party programs that have their own licenses; the Windows installer
redistributes yt-dlp, whose executables are under GPLv3+. See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). All product names are trademarks of their
owners; VideoDrop is not affiliated with or endorsed by them.

## Contributing

Bug reports, translations and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md)
and the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Copyright 2026 blackpi2000 — see
[NOTICE](NOTICE). Unless you say otherwise, any contribution you submit is licensed the same way,
with no extra terms.

## Support the project

VideoDrop is free and open source. If it is useful to you, you can support its development with a
donation in cryptocurrency. It is completely optional, and thank you!

| Network | Address |
|---|---|
| TRON (TRX, USDT-TRC20) | `TWRU7PWEamv4ysdHKZYW4QySwJrqUifq2j` |
| Ethereum and compatible networks (ETH, USDT-ERC20, BNB Smart Chain, Polygon…) | `0xb0b83ee6e0db825d57a4b8f9c808ede3f6f103c6` |
| Bitcoin (BTC) | `1BiXAkkjM7cBApWdye7yg4EF5LUX8E6zd2` |

**Send only on the network shown.** A transfer on the wrong network is lost for good. If you are
unsure, send a very small test amount first. These addresses appear only in this README: ignore any
other address claiming to be VideoDrop's.
