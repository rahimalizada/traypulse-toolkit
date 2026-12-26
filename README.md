# TrayPulse Toolkit

Memory and CPU usage as two small icons in the Windows taskbar tray.
Hover an icon to see the percentage. It can also turn the monitor off, or keep it
on while you are away from it, all on about 1.5 MB of memory.

![TrayPulse Toolkit's memory and CPU icons in the Windows tray](assets/store/screenshot-1.png)

- **Memory**: a pie that fills clockwise from 12 o'clock.
- **CPU**: an outlined bar that fills from the bottom.
- **Scale**: true from 25% up, so 50% fills half. Below 25%, the fill is
  stretched on a log curve inside the same quarter, so 1% and 5% look
  different.
- **Colour**: each icon takes the colour of its current level.
- **Tooltip**: `Memory 61%` or `CPU 23%`.
- **Left-click** opens Processes or brings its window to the front. With the
  standalone tray exe alone, it opens Windows Task Manager.
- **Right-click** offers Windows Task Manager, Keep monitor on, Turn off monitor (both below) and Quit
  TrayPulse Toolkit. On CPUs
  with more than one core type (performance, efficiency, low-power efficiency),
  also choose which types the CPU icon counts.

## Processes

The installer, Store package and portable zips include `traypulse-processes.exe`.
It uses native Windows controls. While minimized or closed to the tray, only the
Performance charts go on recording.
A tab opens with what it last showed, including its search, and then updates.
Closing the window exits the companion and leaves the tray app running.

The first start shows a welcome page with three choices (theme, start with
Windows, close to tray) and a few tips. **About → Welcome page** shows it again.

The window opens on **Processes**, with **Performance**, **Services**, **Startup**,
**Connections**, **History**, **Components**, **Settings** and **About** tabs.
Click **Processes** to choose Apps, Tree, List or Users.
The first three toolbar buttons switch directly between Apps, Tree and
List. The fourth opens Columns. The three-dot button opens Tools.

The following mouse and keyboard instructions describe the Win32 window.
Expand an app to see its processes, or a process to see its windows and hosted services.
Press Ctrl+F to search by
name, PID prefix, window title, browser role, path, session user or service.
Separate alternatives with `|`. Press Esc in the field to clear it.
Click a heading to sort. Drag headings to reorder or drag their left edges to
resize. Use Shift+wheel to page through columns. To filter the Columns menu,
choose Search columns, type a keyword and reopen Columns. Hover over
a heading for its units or sampling limits.

Select a process for details or select it again for the PC summary. Ctrl+click
adds or removes a selection and Shift+click selects a range. Ctrl+click a
group to add its members. Right-click for window controls, inspection, focus
and confirmed process actions. Space pauses updates and F5 refreshes once.
The up and down arrows select, the right and left arrows open and close a row,
Delete ends the selection after asking, and Ctrl+N runs a new task.
In Inspect process, F5 refreshes the same process and Esc closes the report.
**Hide this program** leaves every process with that file name out of the list
and its totals. Search still finds it. Click **Processes → Hidden programs** to
show it again.
The column layout, focus list and hidden programs are saved under LocalAppData.
Command lines can contain sensitive data. Check selected columns before
copying rows or exporting CSV.

Drop a file or folder to check owners reported by Windows Restart Manager.
Folder checks cover up to 256 files at the top level. Retry repeats the check.
The three-dot menu opens Task Manager, Resource Monitor and Task Scheduler.
**Run new task…** there starts a program, folder, document or web address,
as administrator if you choose. **Restart Explorer…** asks first, then restarts
the taskbar and desktop. Open folder windows may close.
**Restart as administrator** reopens the window with administrator rights after
the Windows prompt. A running recording stops. The tray app keeps normal rights.
Growth alerts are local hints based on repeated increases or prolonged idle
time with a missing parent. They never change a process automatically.
The charts keep the latest 60 readings in memory. Disk and network charts
show system activity. The I/O columns include all reads and writes attributed
to a process, including non-disk I/O. GPU usage shows the busiest engine.
When a disk or network column is enabled, the companion requests a real-time
Windows event tracing session. It aggregates byte and operation counts in
memory without writing a trace file. Totals start with this session. Disk
activity from threads that exit between samples may be missing.

If Windows denies access to these counters, either companion can request
administrator access through Windows User Account Control once per launch.
Approval restarts that companion with administrator rights, including its
process controls. The tray app stays at its original privilege level.
Cancel to continue with limited counters. Start either companion directly
with `--standard` to suppress the request. The default layout falls back to
general I/O read and write. A dash means unavailable or warming up.
Power impact is an estimate based on the higher of CPU and GPU utilization.
Power trend uses a one-minute exponential average. Neither measures watts.

## Performance (Win32)

Click **Performance** to switch from process sampling to device charts.
They record from the moment the window opens, also while another tab is open or
the window is minimized or closed to the tray, and keep the last 5 minutes.
This takes about 1% of one CPU core at the 500 ms interval.
Select a device on the left or use the up and down arrows. Search filters
devices and their details, including adapter addresses. Scroll the list and
the details separately. **All devices**, first in the list, compares them. Click
a chart there to inspect that device. **Overview** or **Details** is remembered
for each device, also after a restart.

- Click the period button to cycle through 60 seconds, 2 minutes and 5 minutes.
  Hover over a chart to read a sample. **Fixed** uses a 100% ceiling for
  percentages and rounded ranges for other units. **Auto** fits recent values.
- Performance, efficiency and low-power efficiency cores each have their own
  chart color.
- Right-click the CPU and choose **Show kernel time** to add it as a dashed line.
  It is off at first, and the choice is remembered.

### Other machines

Performance can also show Linux computers you reach over SSH, such as test
machines, so you need no `htop` window for each.

1. Give the machine a `Host` entry in `%USERPROFILE%\.ssh\config` that signs in with
   a key. Connect to it once in a terminal to accept its host key.
2. Choose **Settings → Machines → Add…** and pick its name.

**Machines** in the Performance list then shows CPU and memory of this PC and each
machine together. Each machine also has its own entry: Overview adds load,
temperature, up time and swap, and Details shows every core. Nothing is installed on the
machine. TrayPulse keeps one connection with Windows' own `ssh.exe` and reads once
a second while its window runs, also when closed to the tray. A machine that is
off or asleep says **Not answering** and comes back by itself.
- Right-click for core filters, ordering, hiding and restoring devices.
  Ctrl+C copies the current details or the visible overview. Adapter details
  can include IP addresses.
- Space pauses or resumes collection. F5 requests a sample. Esc returns to
  Processes when the search field is inactive. Leaving Performance keeps
  the charts and the view. No separate service is required.

NVMe drives show their temperature, read every 10 seconds. History records it,
and the desktop and taskbar monitors can show the warmest drive.

Windows and hardware support determine the counters, firmware details and
drive health data available. A dash means unavailable or still warming up.
Charge and power describe the system aggregate. Per-battery health is the
reported full-charge capacity divided by design capacity and can exceed 100%.
A missing SMART result does not establish drive health.

## Services (Win32)

Press Ctrl+F to search by display name, internal name, PID, state, startup
type or description. Search for `packaged` or `protected` to find those
services. Click a header to sort, use the arrow beside Status for Running
or Stopped, or right-click a header to restrict search to one column.
Esc clears filters when the table has focus. Drag a divider to resize a
column or double-click it to reset its width.

With the list focused, type a letter or digit repeatedly to cycle through
matching display names. Enter opens the host in Processes. Ctrl+C copies a
row. Right-click for details, dependencies, copying the service name,
Windows Services and service controls. Space pauses updates. F5 reloads
configuration and status.

Start, stop, restart, startup changes and deletion require confirmation.
Windows controls access. TrayPulse does not stop dependent services or
override launch protection. Deletion removes the service registration
and configuration, leaving the executable in place. Windows can defer
removal until the service stops and open handles close.

## Startup (Win32)

Startup checks the current user's and all users' Run values and Startup
folders, including 32-bit machine Run values, current-user app packages
and scheduled tasks triggered at logon or boot outside the Windows task
folder. It refreshes while visible every 10 seconds. Space pauses updates
and F5 refreshes immediately.

Search for an item, publisher, command or original registration name.
Click a header to sort or use the Location arrow to filter by source.
Drag a column divider to resize it or double-click to reset it.
Select an item and press Enter to locate its file or Ctrl+C to copy its
command. File missing means Windows reported the target was absent.

Click the switch to enable or disable an item. The context menu also
offers removal (Delete). Confirm the exact source before continuing.
Removal deletes the Run value, the file or shortcut in the Startup folder,
or the entire scheduled task including its other triggers. Packaged apps
can only be toggled. Unknown and policy-managed states are read-only.
Windows may require administrator rights for changes affecting other users.

## Connections (Win32)

Connections shows local and remote addresses, ports, protocol, status and
the owning process. It refreshes every second while visible. Space
pauses updates and F5 refreshes immediately.

Search for an exact port or process ID, a process name, address or note.
Use `|` for alternatives. The Protocol and Status arrows filter together.
Click a column to sort. Use the toolbar to hide system and unowned rows
or group by app. Enter or the arrow keys expand and collapse groups.
TrayPulse remembers the view, expanded apps and column widths.

Double-click an endpoint to inspect its process. Right-click to copy an
address, pin an endpoint or add a note. Ctrl+C copies the row. F2 edits
a note in the search box. Enter saves and Escape cancels. Notes and pins
last while the endpoint remains on the open tab.

Closing a connection requires confirmation and administrator rights.
Only established IPv4 TCP connections with a verified non-system owner
are eligible. TrayPulse checks the endpoints and creation times again
before asking Windows to disconnect. Ending the owning process is a
separate confirmed action that can interrupt other work.

## History (Win32)

Recording starts off. In **History → •••**, choose **Start local recording**.
The companion samples while open, including when minimized. Closing it stops
recording. The tray app never records. Gaps remain visible after interruptions and
say why: the PC was off or asleep, TrayPulse was closed, or recording was off.

- Click a metric to display it, use **+** for another lane or drag it onto
  a chart to overlay it. **More readings** lists recorded device metrics.
  Drag titles to reorder lanes and separators to resize them.
- Open the duration menu for presets, custom local dates or recorded peaks
  and gaps. Wheel over a chart to zoom. Drag the overview to pan.
  Click a moment or drag a range, then choose **Zoom to selection**.
  Arrow keys step through samples. End follows live and Escape clears.
- **Moment** lists sampled instances. **Range** reports averages, peaks,
  recorded duration and transfer totals. Search by name or PID. Click a
  column to sort, use Shift+wheel for more columns and double-click to
  inspect a still-running process. Right-click to copy or overlay its curve.
- Right-click a process in **Processes** and choose **Watch process**.
  One program can be watched independently of system recording, including
  later launches from the same path. If Windows withholds the path, only
  that instance is eligible. **Process observation** lets you inspect runs,
  stop, resume or delete. Resume is explicit after restarting the companion.

**Storage and recording** controls the folder, recording detail, precision,
retention and quota. The default is `%LOCALAPPDATA%\TrayPulse Toolkit\History`.
Folder changes leave previous files in place. Recordings contain process
names, IDs and start times. Observations also store the executable path.
Choose a private local folder.

A reading is taken every 500 ms and every one is saved, in groups of ten
behind a five-second summary with averages and peaks. Short ranges show each
reading and long ranges use the summaries. Up to ten minutes stay in memory,
capped at 6 MiB per stream. Each reading holds up to 20 busy processes by
default. Missing readings display a dash. A stopped or interrupted interval
may have a partial group. Default retention is 30 days and 2 GiB, whichever
comes first, with minute compaction after seven days. On a busy PC, 2 GiB
holds about five days. Observations have a seven-day, 32 MiB sublimit.
Retention evicts whole file segments. Queries limit chart resolution and
report incomplete results after 2,048 instances. Recordings from earlier
releases stay readable. Earlier releases cannot read new recordings.

## Components (Win32)

Press **Ctrl+7** or launch `traypulse-processes.exe --components`. Use Left and
Right to switch sections, Up and Down to select a setting, and Enter to change
it. Ctrl+F searches the current section. Changes save per Windows user and
apply to the matching tray executable. Restart an older tray with the new
executable to pick them up.

- **Tray** controls CPU and memory icon visibility, style, hover card,
  right-click behavior and the optional quick panel shortcut. Launch the tray
  again to open its menu if both icons are hidden.
- **Quick panel** shows CPU, memory, GPU and network charts and the three busiest executable
  names by CPU. Use Tab, Enter and Escape. The classic tray menu still has the
  core filters and monitor power controls.
- **Desktop monitor** and **Taskbar monitor** start off. The latter floats just
  inside the display's work area so Windows keeps its taskbar buttons. A missing
  display falls back to primary. Drag an unlocked desktop monitor to move it
  for this session. Click to open the panel or right-click for controls.
  Disable click-through in Components to interact with the monitor again.
- **Thresholds** shows available readings and lets you select high and critical
  limits, a hold time, and individual or global resets. A dash means no reading.
  Warning colors apply to displayed values. They do not start recording.

The panel and monitors share one on-demand Win32 companion. Closing the panel
releases its process snapshots. The companion exits when no cards or monitors
remain open, or when the tray exits.

## Settings (Win32)

Press **Ctrl+8** or run `traypulse-processes.exe --settings`. Ctrl+1 through
Ctrl+9 switch pages and Ctrl+Tab goes to the next one. Search with Ctrl+F, use Tab and the arrow keys to move
between settings, and press Enter to choose. F1 shows keyboard help.

- Choose regional date and time formats, byte units (or bits for network speed), theme, accent, interface
  size and installed fonts. The automatic date format follows the Windows region
  settings. TrayPulse is in English only. Windows controls high contrast,
  graphics adapter selection and backdrop availability.
- The window opens on the tab, section and device you used last. To always open the
  same page, choose it under **Startup page**.
- Choose the tray return behavior and refresh rates. The global
  shortcut and optional close-to-tray mode use the matching tray executable.
  The default closes the companion and releases its resources. A hidden
  companion keeps its state and pauses normal sampling. Elevated windows exit
  on close. Explicit recording and watches have their own lifecycle.
- To record a shortcut, choose **Keyboard shortcuts → Global shortcut** and
  press Ctrl or Alt with a letter, number or F1–F11. Esc cancels and Delete
  clears it. Windows reserves some combinations.
- Import and export use a versioned `.tpsettings` file. Import validates the
  file before asking to replace portable preferences. Sign-in registration,
  privilege requests, global shortcuts, tray icon configuration, process
  lists, machines, history, notes and rules stay local. Resetting Settings keeps sign-in
  registration, Components, saved column layouts, machines, history and rules.
- **Rules** set a program's priority or efficiency mode each time it starts.
  Choose **Add…** and pick the program's file, or right-click a process and
  choose **Rule for this program**. A rule covers every program with that file
  name. The tray app applies rules within about a second, also when this window
  is closed. It checks for new programs only while a rule is on. Windows can
  refuse protected programs and programs running as administrator. Pausing or
  deleting a rule leaves running programs as they are until they restart.
- **Machines** picks the Linux computers that Performance shows.
- **Data and history** opens the History controls.
  **Updates** opens the project releases page on demand.

## Keep monitor on

For work that goes on while you do not touch the PC. Right-click a tray icon →
**Keep monitor on**. The screen then goes off, and the PC to sleep, only after
1 hour without mouse or keyboard input when plugged in, or 30 minutes on battery.
It raises the power plan's screen and sleep timeouts and puts yours back when it
ends. Timeouts that are already longer, or "never", stay as they are.

Turned on while plugged in, it stays on when you unplug. While it is on, a small dim
badge with a blue cup shows above the taskbar on the main display, also over most
full-screen apps. Beside the cup are the minutes left until the screen goes off; any
mouse or keyboard input starts them again. Hover the badge for the **Stop** button.
A playing video can keep the screen on after they run out. Keep monitor on also ends
when:

- you plug in. Turn it on again for the 1 hour;
- the battery is at 20% or less while unplugged;
- Turn off monitor turns the displays off;
- you switch to another power plan;
- TrayPulse Toolkit quits. It is always off after a start.

A Windows notification tells you why when the charger, the battery or the power plan
ended it.

After a crash or a power cut, your settings come back the next time TrayPulse
Toolkit starts. The setup's uninstaller puts them back too. The Microsoft Store
version cannot, and neither can deleting a portable copy: turn Keep monitor on off
first. Closing the lid, the power button and Start → Sleep work as always.

## Turn off monitor

Right-click a tray icon → **Turn off monitor**, or press **Ctrl+Alt+Shift+M**
anywhere. A dark overlay dims every
display and counts down 10 seconds, then all displays turn off. Move the mouse
or press a key to turn them back on. Only the displays go off: the PC keeps
running, also on laptops with Modern Standby, where turning the displays off
directly would put them to sleep. For that, TrayPulse Toolkit sets the power
plan's "turn off the screen" timeout to 1 second until the displays are off,
then puts yours back. A video that keeps the screen on stops it. If Keep monitor
on is on, it ends when the countdown does; cancelling leaves it on.

- **Enter**: turn them off now.
- **Esc** or a mouse click: cancel.

The menu starts `traypulse-toolkit.exe` a second time, as its own process, and
that copy shows the countdown and exits. The system components a window needs
load into that short-lived copy only, so the tray app stays at 1.4 MB. Run it
yourself, or from a shortcut, with another count in seconds:

```powershell
.\traypulse-toolkit.exe --turn-off-monitor 5
```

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

Uninstall from Settings → Apps. The uninstaller asks whether to delete your History
recordings, column layouts and lists too; without a yes they stay. For scripts, `/VERYSILENT` installs with no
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

Windows 10 or 11, 64-bit: x64, or ARM64 with the ARM64 build.

## Build

Run every command below in PowerShell, in the repository folder. Quit a
running TrayPulse Toolkit first (right-click → Quit): a second copy exits at
once, and a running exe cannot be overwritten.

### What to install

| What | Needed for | Install with |
| --- | --- | --- |
| Git | getting the code | `winget install Git.Git` |
| Rust (rustup) | every build | `winget install Rustlang.Rustup` |
| A C toolchain | the app icon and version info in the exe; with MSVC also the linker | GNU or MSVC, below |
| Inno Setup 6 | the setup exe (optional) | `winget install JRSoftware.InnoSetup` |

Open a new terminal after installing, so the new commands are on `PATH`.

You do not install a Rust version yourself: [rust-toolchain.toml](rust-toolchain.toml)
pins it, and the first `cargo` command in this folder downloads that version
with `rustfmt` and `clippy`. The repository uses SHA-256 object IDs, so use a
current Git.

### Pick a toolchain

**GNU: smaller download, x64 only.** Rust brings its own linker. The icon needs
`windres`, which comes with WinLibs (about 260 MB download):

```powershell
rustup set default-host x86_64-pc-windows-gnu
```

```powershell
winget install BrechtSanders.WinLibs.POSIX.UCRT
```

**MSVC: what releases use, needed for ARM64.** Visual Studio Build Tools with
the C++ workload brings the linker, the resource compiler `RC.EXE` and the
Windows SDK (several GB). The ARM64 component is needed only for the ARM64
build:

```powershell
winget install Microsoft.VisualStudio.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --add Microsoft.VisualStudio.Component.VC.Tools.ARM64 --includeRecommended"
```

```powershell
rustup set default-host x86_64-pc-windows-msvc
```

Without `windres` or `RC.EXE` the build still succeeds, but prints
`no app icon or version info embedded` and the exe has no icon.

### Build and run

```powershell
cargo build --release
```

```powershell
.\target\release\traypulse-toolkit.exe
```

Keep `traypulse-toolkit.exe` and `traypulse-processes.exe` together. To build only
the tray app, use `cargo build --release -p traypulse-toolkit`. Copy the tray app
anywhere you like before first use (see [Tray order](#tray-order) for why
before first use).

ARM64, with MSVC only:

```powershell
rustup target add aarch64-pc-windows-msvc
```

```powershell
cargo build --release --target aarch64-pc-windows-msvc
```

It writes `target\aarch64-pc-windows-msvc\release\traypulse-toolkit.exe`.

### Setup exe

Needs Inno Setup 6 and the release build above. The version comes from
`Cargo.toml`:

```powershell
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
& $iscc /DAppVersion=$version installer\traypulse-toolkit.iss
```

It writes `target\installer\traypulse-toolkit-setup-vX.Y.Z-x64.exe`. Add
`/DArch=arm64` after the ARM64 build for
`traypulse-toolkit-setup-vX.Y.Z-arm64.exe`.

### Before you commit

Turn on the pre-commit hook once. It runs the same formatting and lint checks
as CI before each commit:

```powershell
git config core.hooksPath .githooks
```

Releases are not built by hand: merging the release pull request builds and
publishes them on GitHub ([CONTRIBUTING.md](CONTRIBUTING.md)).

## Start with Windows

The installer and the Store version do this for you. To change it, use
**Settings → Startup and tray → Start with Windows** in the TrayPulse window, or
Task Manager → Startup apps. Both change the same entry. For a portable copy,
the switch adds one.

## Behaviour notes

- **One copy at a time**: a second start exits at once. The lock is per
  signed-in user, so two users on one PC each get their own.
- **Explorer restarts**: the icons come back by themselves.
- **No console window**: it runs as a Windows GUI program.

## Tray order

Windows 11 decides where tray icons sit, and new icons start in the hidden
area behind the `^` arrow. Drag the icons onto the taskbar in the order you
want, once. Each icon has a fixed GUID, so Windows treats it as the same icon on
every start and keeps your order.

Windows ties those GUIDs to the path of the exe it first saw them from. If you
move `traypulse-toolkit.exe` afterwards, its icons may stop appearing. Move it back,
or change `MEM_GUID` and `CPU_GUID` in
[src/main.rs](src/main.rs) and rebuild.

## Privacy

TrayPulse Toolkit collects no data. It connects to nothing except, over SSH, the
machines you add yourself. What it reads stays on your PC: its settings, column layouts and, only if you start
recording, History files with program names. This applies to every version:
the installer, the portable exe and TrayPulse Toolkit from the Microsoft Store. The
full policy is in [PRIVACY.md](PRIVACY.md).

## Contributing

Bug reports, ideas and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).
Report a security problem privately, as [SECURITY.md](SECURITY.md) says.

## License

[MIT](LICENSE)
