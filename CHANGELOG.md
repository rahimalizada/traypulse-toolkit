# Changelog

All notable changes to TrayPulse Toolkit are listed here. The release pull
request writes each new version from the commit titles; versions follow
[Semantic Versioning](https://semver.org/). Versions up to 0.7.0 were
released as TrayPulse.

## [0.11.0](https://github.com/rahimalizada/traypulse-toolkit/compare/v0.10.0...v0.11.0) (2026-12-13)


### Features

* **app:** keep the monitor on while on battery, from the tray menu ([#13](https://github.com/rahimalizada/traypulse-toolkit/issues/13)) ([9c7c15d](https://github.com/rahimalizada/traypulse-toolkit/commit/9c7c15d85f470cc5c4e26cfeb8badce078f8975edfb06b2de808113d76ce16a0))

## [0.10.0](https://github.com/rahimalizada/traypulse-toolkit/compare/v0.9.0...v0.10.0) (2026-12-11)


### Features

* **app:** start Turn off monitor with Ctrl+Alt+Shift+M ([#11](https://github.com/rahimalizada/traypulse-toolkit/issues/11)) ([4cdb238](https://github.com/rahimalizada/traypulse-toolkit/commit/4cdb238deb5b0e2290cdc277a50e4384b6efaa329309571b1cf47998a26d2b4f))


### Bug Fixes

* **app:** turn off only the displays, without Modern Standby sleep ([#9](https://github.com/rahimalizada/traypulse-toolkit/issues/9)) ([2d62bda](https://github.com/rahimalizada/traypulse-toolkit/commit/2d62bdab6410d770a67ff9c8cfb762aca2abe195bf84dd4e0c1c42b79daeee78))

## [0.9.0](https://github.com/rahimalizada/traypulse-toolkit/compare/v0.8.0...v0.9.0) (2026-12-10)


### Features

* **app:** add Turn off monitor, a countdown overlay started from the tray menu ([#6](https://github.com/rahimalizada/traypulse-toolkit/issues/6)) ([6f33324](https://github.com/rahimalizada/traypulse-toolkit/commit/6f33324d180f004054785d3306012edf4f71ea50a43272ec332660844bd3b42e))

## [0.8.0](https://github.com/rahimalizada/traypulse-toolkit/compare/v0.7.0...v0.8.0) (2026-12-10)


### Features

* **app:** TrayPulse Toolkit, with a new icon and Store app ([b5adcd5](https://github.com/rahimalizada/traypulse-toolkit/commit/b5adcd5a6c5ffc1c0c7c86322b4ac60eb00ec8e4a180e28da215be5a234476ba))

## 0.7.0 - 2026-12-08

### Added

- On CPUs with more than one core type, the right-click menu chooses which
  types the CPU icon counts: performance, efficiency and low-power efficiency
  cores. The choice is saved.

### Changed

- Both icons turn dark red from 97% up; red now covers 90–97%.

## 0.6.1 - 2026-12-07

### Changed

- The x64 setup is now `traypulse-setup-vX.Y.Z-x64.exe`, so both setups name
  their architecture.

## 0.6.0 - 2026-12-07

### Added

- Native ARM64 build for Windows on ARM PCs: its own setup
  (`traypulse-setup-vX.Y.Z-arm64.exe`), exe and zip on each release, and an
  ARM64 package in the Microsoft Store next to the x64 one.

### Changed

- The release carries the Store package as one `.msixbundle` for x64 and ARM64,
  instead of an x64 `.msix`.

## 0.5.0 - 2026-12-05

### Added

- MSIX package for the Microsoft Store, where the app is called TrayPulse
  Monitor. Each release carries it next to the installer.

## 0.4.0 - 2026-12-04

### Added

- The right-click menu shows the running version.

## 0.3.1 - 2026-12-04

### Fixed

- After an upgrade, Task Manager, Start and Explorer show the new app icon at
  once instead of a cached blank one: the installer tells Windows icons changed.

## 0.3.0 - 2026-12-04

### Added

- App icon and version info in the exe and the installer, so Explorer, Start
  and Task Manager's Startup apps show "TrayPulse", its publisher and its icon.

## 0.2.0 - 2026-12-04

### Added

- MIT license.
- Installer: one progress bar, no admin prompt. Installs per user, starts with
  Windows from the Startup folder, adds a Start menu shortcut, then starts
  TrayPulse. Upgrades close the running copy first.

### Changed

- Icons refresh every 250 ms instead of every second.
- CPU uses the same colour levels as memory; the grey-blue and blue levels
  under 5% are gone.
- Low usage is easier to read: below 25%, both icons stretch their fill on a
  log curve, so 1% and 5% look different. From 25% up the fill is true to
  scale. The bar's top row blends partly filled pixels.

## 0.1.0 - 2026-12-04

### Added

- Memory and CPU usage as two tray icons, with the percentage in each tooltip.
- Memory as a smooth pie that fills clockwise from 12 o'clock.
- CPU as an outlined bar with a transparent empty part.
- Colour levels per icon: fine-grained at the low end for CPU, at the high end
  for memory.
- Fixed icon GUIDs, so Windows keeps the tray order you set by dragging.
- Left-click brings Task Manager to the front, or starts it when it is not open.
- Right-click menu with Quit.
- One copy at a time per signed-in user.
- Icons come back by themselves after Explorer restarts.
- CI build and tagged GitHub releases with the exe, a zip and SHA-256 sums.
