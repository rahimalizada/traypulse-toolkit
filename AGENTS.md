# AGENTS.md

Guidance for AI coding agents and contributors working in this repository.
Read [README.md](README.md) first for what the app does.

## The project

- The optional Processes window lives in `processes/`, a separate native Win32
  executable. Its dependencies and sampling stay out of the tray app.
- One small Windows tray app: memory and CPU usage as two tray icons, and a
  badge above the taskbar while Keep monitor on is on.
- Three source files for the app. Add another only when one clearly stops being
  readable:
  - [src/main.rs](src/main.rs): the tray app, its icons, menus and messages.
  - [src/overlay.rs](src/overlay.rs): the Turn off monitor countdown window, which
    runs in its own process.
  - [src/power.rs](src/power.rs): every read and write of the power plan and of the
    saved copies that restore it. Both others change the same screen timeout, so
    the save and restore order lives here only.
- [src/preview.rs](src/preview.rs) is a developer-only icon preview window,
  compiled only with `--features preview`. It reuses the drawing code and the
  `LEVELS` table from `main.rs`; when those change, check the preview still
  builds.
- [build.rs](build.rs) embeds the static app icon
  [assets/traypulse-toolkit.ico](assets/traypulse-toolkit.ico) and version info (name
  "TrayPulse Toolkit", publisher "Rahim Alizada") into the exe. It needs a resource
  compiler: RC.EXE on MSVC, which CI and releases use, or `windres` on GNU.
  Without one the build still succeeds, with a warning and no icon.
- Goal above all: smallest binary, lowest memory, near-zero idle CPU.

## Rules for the resident tray app

- **No new runtime dependencies.** The exe uses only `windows-sys`; the one
  build dependency, `embed-resource`, runs at build time and adds nothing to
  the exe. Add a Win32 feature to
  [Cargo.toml](Cargo.toml) when a new API needs it (for example
  `Win32_Security` for `CreateMutexW`, `Win32_Graphics_Gdi` for `WNDCLASSW`).
- **No GUI frameworks, async runtimes or allocations in the timer path** beyond
  what an icon redraw needs.
- **Redraw only on change.** The timer fires every 250 ms; an icon is rebuilt
  only when its percentage changes.
- **Free what you create.** Every `CreateIcon` has a `DestroyIcon`, every
  `CreatePopupMenu` a `DestroyMenu`.
- **Keep the icon GUIDs** (`MEM_GUID`, `CPU_GUID`).
  Changing them resets the tray order users have set.
- Match the existing style: 2-space indent ([rustfmt.toml](rustfmt.toml)), short
  doc comments that say why.

## Build and check

```powershell
cargo build --release
```

CI runs these on every push and pull request:

```powershell
cargo fmt --check
```

```powershell
cargo clippy --release -- -D warnings
```

```powershell
cargo test
```

- Unit tests sit at the end of the file they test, in a `#[cfg(test)] mod tests`
  block, and cover the logic that needs no Windows state: icon colour levels,
  fill share, counted cores, DPI scaling, and when Keep monitor on changes a
  timeout, puts it back and ends. Code that calls Windows (tray, power
  plan, shortcut) is checked by hand.

The pre-commit hook in [.githooks/pre-commit](.githooks/pre-commit) runs both
before each commit and stops the commit when one fails. It needs the `rustfmt`
and `clippy` components. Turn it on once per clone:

```powershell
git config core.hooksPath .githooks
```

- Either Rust toolchain works. Local builds may use GNU
  (`x86_64-pc-windows-gnu`); CI uses MSVC.
- `windows-sys` stays on 0.59: newer Microsoft `windows-*` crates need
  `dlltool` on the GNU toolchain.
- To try a build, quit the running copy first (right-click → Quit). One copy
  runs at a time, so a second start exits at once and the exe stays locked.

## Icon preview

A developer-only window for checking the icons by eye: every colour level at
real icon size on light and dark backgrounds, and one percentage slider that
drives both icons, in the window and in the tray. Not documented in the README.

```powershell
cargo run --release -p traypulse-toolkit --features preview --target-dir target\preview
```

The separate target folder lets it build while the normal app is running.

## Git and GitHub

- The repository uses **SHA-256 object IDs**. A SHA-1 clone cannot push to it.
- `actions/checkout` cannot fetch SHA-256 repositories, so the workflows check
  out with plain `git`. Keep that step until checkout supports SHA-256.
- Commit messages follow Conventional Commits with one scope:
  `type(scope): subject`, for example `fix(app): redraw the CPU icon after
  sleep`. Scopes: `app`, `installer`, `store`, `repo`. Types: `feat`, `fix`,
  `perf`, `revert` (shown in the release notes), `chore` (dependency updates,
  shown as Dependencies), `docs`, `test`, `refactor`, `build`, `ci` (hidden).
- `main` is protected: every change reaches it through a pull request from its
  own branch, squash-merged once CI passes. The pull request title becomes the
  commit subject; the `PR title` workflow refuses a title without a scope or
  with another type.
- Never edit [CHANGELOG.md](CHANGELOG.md) or the `version` in `Cargo.toml` by
  hand: the release pull request writes both.

## Releasing

The release workflow keeps one release pull request open, worked out from the
commit titles: the next version in `Cargo.toml`, `Cargo.lock` and
[.release-please-manifest.json](.release-please-manifest.json), and its
changelog section. Merging it is the decision to publish: the workflow creates
a draft release, builds the installer, the exe and a zip for x64 and for
ARM64, the MSIX bundle and SHA-256 sums, attaches them, publishes the release
and sends the bundle to the Microsoft Store. The release pull request is
opened by the release GitHub App (`RELEASE_APP_CLIENT_ID` variable,
`RELEASE_APP_PRIVATE_KEY` secret), so its checks run.

## Installer

- [installer/traypulse-toolkit.iss](installer/traypulse-toolkit.iss) is an Inno Setup 6 script.
  CI and the release workflow build it after `cargo build --release`, passing
  the version as `/DAppVersion=X.Y.Z`, once per architecture: `/DArch=arm64`
  makes the ARM64 setup from the `aarch64-pc-windows-msvc` build. Both setups
  share the `AppId` and install path.
- It installs per user (no admin), shows no wizard pages, adds a Startup folder
  and Start menu shortcut, and starts the app. Keep it that minimal.
- Never change its `AppId`: upgrades and the uninstaller find the install by it.
- The install path must stay fixed: the tray icon GUIDs are tied to the exe path.
- It finds a running TrayPulse Toolkit by its window class `TrayPulseToolkit` to close it. If
  the class name in `main.rs` changes, change it in the script too.

## Microsoft Store package

- [installer/msix/AppxManifest.xml](installer/msix/AppxManifest.xml) and its
  logos make the MSIX package; [installer/pack-msix.ps1](installer/pack-msix.ps1)
  stages it in `target\msix` and packs it with the Windows SDK's `makeappx`. CI
  builds it on every push, and the release workflow attaches it to the release.
- The Store name is "TrayPulse Toolkit". Never change the `Identity` values or
  the display names: they must match Partner Center → Product Identity.
- The manifest keeps `Version="0.0.0.0"` and `ProcessorArchitecture="x64"`;
  the script sets the real version, packs one package per architecture (x64,
  arm64) and bundles them into `traypulse-toolkit-vX.Y.Z.msixbundle`. Once a bundle is
  published the Store takes only bundles, so keep shipping one.
- Tested on 2026-12-05: the tray icons and their order survive an MSIX upgrade
  to a new install folder, so the fixed GUIDs work for the Store version too.
- The release workflow publishes the bundle to the Store (Store ID
  `9NRCH48T6T99`) with `msstore` when the `PARTNER_CENTER_*` secrets exist, and
  skips that step otherwise. The Store only accepts API updates after the first
  submission was published by hand.
- [assets/store](assets/store) holds the listing images; they are uploaded in
  Partner Center by hand, not by the workflow.
- Every logo and Store image comes from the SVGs in [assets/logo](assets/logo):
  the app icon `.ico`, the MSIX logos and the listing art. After changing an
  SVG, run `.\assets\logo\render.ps1` (needs Node.js) and commit the outputs.
  The screenshot is taken by hand.
