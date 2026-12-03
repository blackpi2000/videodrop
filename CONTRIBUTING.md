# Contributing to VideoDrop

Thank you for helping! Bug reports, translations, documentation and code are all welcome.

## Before you start

- Search the [issues](https://github.com/TON-NOM-GITHUB/videodrop/issues) first.
- For a big change, open an issue to discuss it before writing code.
- Everyone must follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- **Do not ask for, or post, help to download content you have no right to download, and do
  not propose features whose purpose is to bypass DRM or access controls.** Such requests are
  closed.

## Setting up

```bash
git clone https://github.com/TON-NOM-GITHUB/videodrop.git
cd videodrop
npm install
npm run icons
npm run dev          # starts the application
npm run check        # quick checks, no compiler needed
cargo check --manifest-path src-tauri/Cargo.toml
```

System requirements for building are in the [README](README.md#building-from-source).

## Guidelines

- **English first.** Log lines, errors and documentation are written in English. The interface
  is translated through `src/lang/<code>.js`; `src/engine.js` maps the engine's English
  messages to those translations.
- Every language file must have exactly the same keys as `src/lang/en.js` (`npm run check`
  verifies it). Add new texts to `en.js` first, then to the others — a rough translation is
  better than none, and native speakers can polish it in a later pull request.
- Keep the Rust engine free of shell interpolation: build argument lists, never command strings.
- Keep it light: no front-end framework, no bundler, few dependencies. A new dependency needs
  a good reason.
- Run `cargo fmt` and `cargo clippy` before sending Rust code.
- Do not commit generated files (`src-tauri/icons`, `src-tauri/bundled`, `installers`, `target`).

## Pull requests

1. Fork the repository and create a branch (`fix-playlist-order`, `add-italian`…).
2. Make a focused change and describe **what** and **why** in the pull request.
3. Make sure `npm run check` passes (the CI runs it, plus `cargo check`).
4. Update `CHANGELOG.md` under an "Unreleased" heading for user-visible changes.

## License of contributions

VideoDrop is dual-licensed under `MIT OR Apache-2.0`. By submitting a contribution you agree
that it is licensed under both licenses, without additional terms or conditions
(this is the same wording as Apache-2.0 section 5).
