# TrayPulse Toolkit

Memory and CPU usage as two small icons in the Windows taskbar tray.
Hover an icon to see the percentage. That is all it does, and it does it on
under 1.5 MB of memory.

![TrayPulse Toolkit's memory and CPU icons in the Windows tray](assets/store/screenshot-1.png)

- **Memory**: a pie that fills clockwise from 12 o'clock.
- **CPU**: an outlined bar that fills from the bottom.
- **Scale**: true from 25% up, so 50% fills half. Below 25%, the fill is
  stretched on a log curve inside the same quarter, so 1% and 5% look
  different.
- **Colour**: each icon takes the colour of its current level.
- **Tooltip**: `Memory 61%` or `CPU 23%`.
- **Left-click**: opens Task Manager, or brings it to the front if it is
  already open, hidden or minimized.
- **Right-click**: Quit TrayPulse Toolkit. On CPUs with more than one core type
  (performance, efficiency, low-power efficiency), also choose which types the
  CPU icon counts.

## Install

Get it from the Microsoft Store as
[TrayPulse Toolkit](https://apps.microsoft.com/detail/9NRCH48T6T99). The Store
keeps it up to date and starts it with Windows (turn that off in Task Manager →
Startup apps).

Or download `traypulse-toolkit-setup-vX.Y.Z-x64.exe` from the
[latest release](https://github.com/rahimalizada/traypulse-toolkit/releases/latest) and
run it. There are no pages to click through: a progress bar shows for a moment,
then TrayPulse Toolkit is in the tray. On a Windows on ARM PC, take
`traypulse-toolkit-setup-vX.Y.Z-arm64.exe` instead. The setup:

- installs to `%LOCALAPPDATA%\Programs\TrayPulse Toolkit`, for your user only, with no
  admin prompt;
- adds TrayPulse Toolkit to your Startup folder, so it starts with Windows (turn it off
  in Task Manager → Startup apps);
- adds a Start menu shortcut;
- quits a running TrayPulse Toolkit before an upgrade, then starts the new one.

Uninstall from Settings → Apps. For scripts, `/VERYSILENT` installs with no
window at all:

```powershell
.\traypulse-toolkit-setup-vX.Y.Z-x64.exe /VERYSILENT
```

Prefer a portable copy? Each release also has the bare `traypulse-toolkit.exe` and a
zip, plus `traypulse-toolkit-arm64.exe` and an ARM64 zip. `SHA256SUMS.txt` lists the hashes to check a download:

```powershell
Get-FileHash .\traypulse-toolkit-setup-vX.Y.Z-x64.exe -Algorithm SHA256
```

The files are not code-signed, so Windows SmartScreen may warn on first run.
Choose **More info**, then **Run anyway**. Changes per version are in
[CHANGELOG.md](CHANGELOG.md).

## Colour levels

Both icons use the same levels, so a colour means the same percentage on each.

| Colour   | Usage      |
| -------- | ---------- |
| Teal     | under 25%  |
| Green    | 25–50%     |
| Lime     | 50–60%     |
| Yellow   | 60–70%     |
| Amber    | 70–80%     |
| Orange   | 80–90%     |
| Red      | 90–97%     |
| Dark red | 97% and up |

The table is `LEVELS` in [src/main.rs](src/main.rs).

## Resource use

Measured over 3 minutes on Windows 11 next to a .NET tray monitor showing the
same data, with TrayPulse Toolkit refreshing every 250 ms. Memory, handles and GDI
objects stayed flat for the whole run. The program file is the release build
(MSVC toolchain), including its 23 KB app icon; a GNU build is about 250 KB.

| Measure                       | TrayPulse Toolkit | .NET tray monitor |
| ----------------------------- | ----------------- | ----------------- |
| CPU time over 3 minutes       | 0.19 s            | 0.62 s            |
| Private memory                | 1.4 MB            | 41.5 MB           |
| Handles                       | 130               | 634               |
| GDI objects                   | 0                 | 2082              |
| Threads                       | 1                 | 8                 |
| Program file                  | 135 KB            | 168 KB + .NET runtime |

How it stays small:

- Plain Win32 calls through `windows-sys`, no GUI framework and no runtime.
- One timer wakes it every 250 ms. An icon is redrawn only when its
  percentage changes.
- CPU comes from `GetSystemTimes`, memory from `GlobalMemoryStatusEx`.
- The release build is size-optimized, with link-time optimization, abort on
  panic and stripped symbols.

## Requirements

- Windows 10 or 11, 64-bit: x64, or ARM64 with the ARM64 build.
- To build: Rust (stable) with either toolchain:
  - **GNU** (`x86_64-pc-windows-gnu`): small install, nothing else needed.
  - **MSVC** (`x86_64-pc-windows-msvc`): needs Visual Studio Build Tools with
    the C++ workload.
- To build for ARM64: MSVC with the ARM64 build tools, and the Rust target
  `aarch64-pc-windows-msvc`. The output is
  `target\aarch64-pc-windows-msvc\release\traypulse-toolkit.exe`.

## Build and run

```powershell
cargo build --release
```

```powershell
.\target\release\traypulse-toolkit.exe
```

The program is the single file `target\release\traypulse-toolkit.exe`. Copy it
anywhere you like before first use (see [Tray order](#tray-order) for why
before first use).

To contribute, turn on the pre-commit hook once. It runs the same formatting
and lint checks as CI before each commit:

```powershell
git config core.hooksPath .githooks
```

To build the installer too, install [Inno Setup 6](https://jrsoftware.org/isinfo.php)
and run:

```powershell
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /DAppVersion=0.5.0 installer\traypulse-toolkit.iss
```

It writes `target\installer\traypulse-toolkit-setup-v0.5.0-x64.exe`. Add `/DArch=arm64`
for the ARM64 setup, `traypulse-toolkit-setup-v0.5.0-arm64.exe`.

## Start with Windows

The installer does this for you. For a portable copy, put a shortcut to
`traypulse-toolkit.exe` in your Startup folder. Open it with:

```powershell
explorer shell:startup
```

## Behaviour notes

- **One copy at a time**: a second start exits at once. The lock is per
  signed-in user, so two users on one PC each get their own.
- **Explorer restarts**: the icons come back by themselves.
- **No console window**: it runs as a Windows GUI program.

## Tray order

Windows 11 decides where tray icons sit, and new icons start in the hidden
area behind the `^` arrow. Drag both icons onto the taskbar in the order you
want, once. Each icon has a fixed GUID, so Windows treats it as the same icon
on every start and keeps your order.

Windows ties those GUIDs to the path of the exe it first saw them from. If you
move `traypulse-toolkit.exe` afterwards, its icons may stop appearing. Move it back,
or change `MEM_GUID` and `CPU_GUID` in [src/main.rs](src/main.rs) and rebuild.

## Privacy

TrayPulse Toolkit collects no data. It reads your PC's total CPU and memory usage to
draw its icons, keeps nothing, writes no files and never connects to the
internet. This applies to every version: the installer, the portable exe and
TrayPulse Toolkit from the Microsoft Store. The full policy is in
[PRIVACY.md](PRIVACY.md).

## Contributing

Bug reports, ideas and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).
Report a security problem privately, as [SECURITY.md](SECURITY.md) says.

## License

[MIT](LICENSE)
