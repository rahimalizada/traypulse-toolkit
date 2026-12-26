# Privacy policy

TrayPulse Toolkit collects no personal information and no other data.

- The tray icons read your PC's total CPU and memory usage, and its battery
  state and power settings, for Keep monitor on and Turn off monitor.
- The TrayPulse window, while it is open, reads what Windows reports about your
  PC to show it to you: running programs with their paths, command lines and
  users, services, startup items, network connections and hardware.
- It saves its settings in the Windows registry, under
  `HKEY_CURRENT_USER\Software\TrayPulse Toolkit`. They include the names of
  programs you set a rule for and, while Keep monitor on or Turn off monitor has
  changed them, your original screen and sleep times, to put them back.
- It saves column layouts and lists you choose, such as focused programs, the
  devices that open on Details and the tab you used last, in
  `%LOCALAPPDATA%\TrayPulse Toolkit`.
- Machines in Settings is empty until you add one. TrayPulse then connects to that
  machine with Windows' own SSH client and your SSH config, while its window runs,
  and reads the processor's and system's name, load, memory, temperature and up
  time. Only the names you added are saved, in the same folder.
- History is off until you start it. A recording is saved in that same folder,
  or one you pick. It holds performance readings, program names, process IDs and
  start times. If you watch a program, it also holds that program's path.
  History → ••• deletes recordings.
- Files you export or copy hold what you chose to export or copy.
- All of this stays on your PC. Uninstalling removes the settings in the
  registry, and the setup's uninstaller asks whether to delete the
  `TrayPulse Toolkit` folder too. A silent uninstall, the portable exe and the
  Store version do not ask: delete that folder yourself. Any History folder you
  picked elsewhere is always kept until you delete it.
- Apart from the machines you add, it connects to nothing, and it sends your data
  to no one, the developer included. Links, such as Releases, open in your browser when you click them.
- It has no account, no ads, no analytics and no crash reporting.

This applies to every version: the Microsoft Store app, the installer and the
portable exe.

Questions: open an issue at
<https://github.com/rahimalizada/traypulse-toolkit/issues>.

Last updated: 2026-12-26.
