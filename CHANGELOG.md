# Changelog

All notable changes to VideoDrop are listed here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/) (while the major version is 0, minor
versions may contain breaking changes).

## [0.1.0] - 2026-12-03

First public release.

### Added
- Download videos and playlists (up to 500 items) from the sites supported by yt-dlp, with a
  choice of resolution, M4A, or MP3 (128–320 kb/s) and optional subtitles.
- Pause, resume, cancel and queue; downloads resume after a network cut or a restart.
- Automatic checking and repair of files already downloaded.
- Tool management: yt-dlp, FFmpeg/ffprobe and Deno are found, installed and updated by the
  application, with SHA-256 verification of downloads.
- Light and dark themes following the system; 10 interface languages.
- Installers: Windows x64 (NSIS), Windows ARM64 (NSIS, experimental), macOS universal (dmg),
  Linux x64 and ARM64 (deb, rpm, AppImage), built by GitHub Actions.
- Dual license MIT OR Apache-2.0, third-party notices, security policy and contribution guide.

### Changed
- Every log line and error message produced by the engine is in English; the interface keeps
  its 10 languages.
- Downloaded files are named `Title-videodrop.ext` (previously a `[videodrop]` tag).

### Fixed
- Process trees are now fully stopped when a download is cancelled.
- Race conditions around the analysis and installation locks.
- Case-insensitive check of the `http://` / `https://` scheme, folder opening hardened.
- `curl` is found in `/usr/bin` when the PATH is incomplete.

### Note on version numbers
Versions 0.1 to 0.8.x were private development builds. The public history restarts at 0.1.0.

[0.1.0]: https://github.com/TON-NOM-GITHUB/videodrop/releases/tag/v0.1.0
