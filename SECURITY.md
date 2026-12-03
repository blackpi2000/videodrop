# Security policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

**Please do not open a public issue for a security problem.**

Use GitHub's private reporting: go to the **Security** tab of the repository and choose
**Report a vulnerability** (https://github.com/TON-NOM-GITHUB/videodrop/security/advisories/new).

Please include the version, your system, the steps to reproduce, and what you think the impact is.
You can expect an answer within about 7 days. This is a volunteer project: fixes are made on a
best-effort basis, and reporters are credited in the release notes unless they prefer otherwise.

## What is in scope

- The application code in this repository (Rust engine, interface, scripts, workflows).
- How the application downloads, verifies and runs third-party tools.

Out of scope: vulnerabilities in yt-dlp, FFmpeg, Deno, Tauri or an operating system — report
them to their own projects. VideoDrop will update to fixed versions of those tools.

## Design notes

- Only `http://` and `https://` links are accepted, and programs are started with an argument
  list, never through a shell.
- Downloaded tools are verified with the SHA-256 fingerprint published with each release. This
  detects corruption, not a compromised publication.
- The web view has a strict content security policy and minimal permissions.
- Installers are not code-signed yet: always download from this repository's Releases page and
  compare the checksum with `SHA256SUMS.txt`.
