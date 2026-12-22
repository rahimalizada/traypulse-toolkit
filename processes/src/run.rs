//! "Run new task" and "Restart Explorer".
use super::*;
use std::{path::Path, process::Command};
use windows_sys::Win32::{
  System::{
    ApplicationInstallationAndServicing::*, Environment::ExpandEnvironmentStringsW,
    RestartManager::*, SystemInformation::GetSystemDirectoryW, Threading::*,
  },
  UI::{Controls::*, Shell::*},
};

const TEXT: i32 = 100;
const ADMIN: i32 = 101;
const BROWSE: i32 = 102;
// Missing from windows-sys: the assembly directory and the resource name are set.
const ACTCTX_FLAGS: u32 = 4 | 8;

/// Splits a command into program and arguments. A path with spaces needs no quotes
/// when the file exists.
fn split(command: &str, exists: impl Fn(&str) -> bool) -> (&str, &str) {
  let s = command.trim();
  if let Some((program, args)) = s.strip_prefix('"').and_then(|s| s.split_once('"')) {
    return (program, args.trim_start());
  }
  let s = s.trim_start_matches('"');
  if exists(s) {
    return (s, "");
  }
  let spaces = || s.match_indices(' ').map(|(i, _)| i);
  let end = spaces()
    .rev()
    .find(|&i| exists(&s[..i]))
    .or(spaces().next());
  end.map_or((s, ""), |i| (&s[..i], s[i..].trim_start()))
}
/// Starts it from the user's folder. Windows reports its own errors.
unsafe fn start(hwnd: HWND, command: &str, admin: bool) -> bool {
  let raw = wide(command);
  let mut buf = vec![0u16; 32768];
  if ExpandEnvironmentStringsW(raw.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) == 0 {
    return false;
  }
  let command = info::string(&buf);
  let (program, args) = split(&command, |p| {
    Path::new(p).is_absolute() && Path::new(p).exists()
  });
  let (program, args) = (wide(program), wide(args));
  let home = wide(&std::env::var("USERPROFILE").unwrap_or_default());
  let mut info = SHELLEXECUTEINFOW {
    cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
    fMask: SEE_MASK_NOASYNC,
    hwnd,
    lpVerb: if admin { w!("runas") } else { null() },
    lpFile: program.as_ptr(),
    lpParameters: args.as_ptr(),
    lpDirectory: home.as_ptr(),
    nShow: SW_SHOWNORMAL,
    ..zeroed()
  };
  ShellExecuteExW(&mut info) != 0
}
/// A dialog template: header, then each control on a 4-byte boundary.
fn template() -> Vec<u32> {
  let mut t: Vec<u16> = vec![];
  let long = |t: &mut Vec<u16>, v: u32| t.extend([v as u16, (v >> 16) as u16]);
  let child = WS_CHILD | WS_VISIBLE;
  let button = child | WS_TABSTOP;
  let items: [(u32, [u16; 4], i32, u16, &str); 6] = [
    (
      child,
      [10, 9, 240, 10],
      -1,
      0x82,
      "Program, folder, document or web address, with any arguments:",
    ),
    (
      button | WS_BORDER | ES_AUTOHSCROLL as u32,
      [10, 22, 184, 13],
      TEXT,
      0x81,
      "",
    ),
    (button, [198, 21, 52, 15], BROWSE, 0x80, "&Browse…"),
    (
      button | BS_AUTOCHECKBOX as u32,
      [10, 43, 240, 11],
      ADMIN,
      0x80,
      "Run as &administrator",
    ),
    (
      button | BS_DEFPUSHBUTTON as u32,
      [142, 62, 52, 15],
      IDOK,
      0x80,
      "Run",
    ),
    (button, [198, 62, 52, 15], IDCANCEL, 0x80, "Cancel"),
  ];
  let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER) as u32;
  long(&mut t, style);
  long(&mut t, 0);
  t.extend([items.len() as u16, 0, 0, 260, 85, 0, 0]);
  t.extend(wide("Run new task"));
  t.push(9);
  t.extend(wide("Segoe UI"));
  for (style, area, id, class, text) in items {
    if !t.len().is_multiple_of(2) {
      t.push(0)
    }
    long(&mut t, style);
    long(&mut t, 0);
    t.extend(area);
    t.extend([id as u16, 0xffff, class]);
    t.extend(wide(text));
    t.push(0);
  }
  t.push(0);
  t.as_chunks::<2>()
    .0
    .iter()
    .map(|c| c[0] as u32 | (c[1] as u32) << 16)
    .collect()
}
unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> isize {
  match msg {
    WM_INITDIALOG => {
      if launch::elevated() == Some(true) {
        // Whatever this window starts is an administrator program too.
        CheckDlgButton(hwnd, ADMIN, BST_CHECKED);
        EnableWindow(GetDlgItem(hwnd, ADMIN), 0);
      }
      return 1;
    }
    WM_COMMAND => match (wp & 0xffff) as i32 {
      BROWSE => {
        if let Some(path) = tools::file(hwnd, false) {
          SetDlgItemTextW(
            hwnd,
            TEXT,
            wide(&format!("\"{}\"", path.display())).as_ptr(),
          );
        }
      }
      IDOK => {
        let mut buf = vec![0u16; 32768];
        GetDlgItemTextW(hwnd, TEXT, buf.as_mut_ptr(), buf.len() as i32);
        let command = info::string(&buf);
        let admin = IsDlgButtonChecked(hwnd, ADMIN) == BST_CHECKED;
        if !command.trim().is_empty() && start(hwnd, &command, admin) {
          EndDialog(hwnd, 1);
        } else {
          SetFocus(GetDlgItem(hwnd, TEXT));
        }
      }
      IDCANCEL => {
        EndDialog(hwnd, 0);
      }
      _ => return 0,
    },
    _ => return 0,
  }
  1
}
pub unsafe fn new_task(hwnd: HWND) {
  // This exe has no manifest. Borrow the shell's, so the box gets the current button style.
  let mut dir = [0u16; 260];
  GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32);
  let context = CreateActCtxW(&ACTCTXW {
    cbSize: size_of::<ACTCTXW>() as u32,
    dwFlags: ACTCTX_FLAGS,
    lpSource: w!("shell32.dll"),
    lpAssemblyDirectory: dir.as_ptr(),
    lpResourceName: 124 as *const u16,
    ..zeroed()
  });
  let mut cookie = 0;
  let themed = context != INVALID_HANDLE_VALUE && ActivateActCtx(context, &mut cookie) != 0;
  if themed {
    InitCommonControls();
  }
  DialogBoxIndirectParamW(
    GetModuleHandleW(null()),
    template().as_ptr().cast(),
    hwnd,
    Some(dialog),
    0,
  );
  if themed {
    DeactivateActCtx(0, cookie);
  }
  if context != INVALID_HANDLE_VALUE {
    ReleaseActCtx(context);
  }
}

/// Closes a program through Restart Manager, which starts it again if it asked for that.
unsafe fn cycle(pid: u32) -> bool {
  let handle = info::Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid));
  let mut started = zeroed();
  if handle.0.is_null()
    || GetProcessTimes(
      handle.0,
      &mut started,
      &mut zeroed(),
      &mut zeroed(),
      &mut zeroed(),
    ) == 0
  {
    return false;
  }
  let mut session = 0;
  if RmStartSession(&mut session, 0, [0u16; 33].as_mut_ptr()) != 0 {
    return false;
  }
  let process = RM_UNIQUE_PROCESS {
    dwProcessId: pid,
    ProcessStartTime: started,
  };
  let ok = RmRegisterResources(session, 0, null(), 1, &process, 0, null()) == 0
    && RmShutdown(session, RmForceShutdown as u32, None) == 0;
  if ok {
    RmRestart(session, 0, None);
  }
  RmEndSession(session);
  ok
}
/// Restarts the desktop and taskbar, or starts them when Explorer is gone.
pub fn explorer() {
  std::thread::spawn(|| unsafe {
    let shell = GetShellWindow();
    let mut pid = 0;
    if !shell.is_null() {
      GetWindowThreadProcessId(shell, &mut pid);
    }
    let closed = pid == 0 || cycle(pid);
    if closed {
      // Windows usually brings the shell back itself. Give it a moment.
      for _ in 0..20 {
        if !GetShellWindow().is_null() {
          return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
      }
      if let Some(root) = std::env::var_os("SystemRoot") {
        if Command::new(Path::new(&root).join("explorer.exe"))
          .spawn()
          .is_ok()
        {
          return;
        }
      }
    }
    MessageBoxW(
      null_mut(),
      w!("Windows could not restart Explorer. Use Task Manager (Ctrl+Shift+Esc) instead."),
      w!("TrayPulse"),
      MB_OK | MB_ICONWARNING,
    );
  });
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  #[ignore = "opens the box on an interactive desktop and waits for an answer"]
  fn open_the_box() {
    unsafe {
      let owner = CreateWindowExW(
        0,
        w!("STATIC"),
        null(),
        WS_POPUP,
        2300,
        200,
        10,
        10,
        null_mut(),
        null_mut(),
        null_mut(),
        null(),
      );
      new_task(owner);
      DestroyWindow(owner);
    }
  }
  #[test]
  fn commands_split_into_program_and_arguments() {
    let exists = |p: &str| p == "C:\\Program Files\\a.exe";
    for (command, program, args) in [
      (" notepad ", "notepad", ""),
      ("ping -n 1 host", "ping", "-n 1 host"),
      (
        "\"C:\\My Apps\\b.exe\" /x \"y z\"",
        "C:\\My Apps\\b.exe",
        "/x \"y z\"",
      ),
      ("C:\\Program Files\\a.exe", "C:\\Program Files\\a.exe", ""),
      (
        "C:\\Program Files\\a.exe /q",
        "C:\\Program Files\\a.exe",
        "/q",
      ),
      ("\"unfinished", "unfinished", ""),
      ("https://example.com/a", "https://example.com/a", ""),
    ] {
      assert_eq!(split(command, exists), (program, args), "{command}");
    }
  }
  #[test]
  #[ignore = "restarts the desktop and taskbar"]
  fn restart_the_real_shell() {
    let shell = || unsafe {
      let mut pid = 0;
      GetWindowThreadProcessId(GetShellWindow(), &mut pid);
      pid
    };
    let (old, start) = (shell(), std::time::Instant::now());
    explorer();
    while [0, old].contains(&shell()) {
      assert!(start.elapsed().as_secs() < 60, "no new shell");
      std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!("{old} -> {} in {:?}", shell(), start.elapsed());
    // Leave the thread time to see it too.
    std::thread::sleep(std::time::Duration::from_secs(2));
  }
  #[test]
  #[ignore = "Windows takes 30 seconds to close a console program"]
  fn restart_manager_closes_only_the_given_process() {
    use std::os::windows::process::CommandExt;
    let start = || {
      Command::new("ping.exe")
        .args(["-n", "60", "127.0.0.1"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap()
    };
    let (mut a, mut b) = (start(), start());
    let ok = unsafe { cycle(a.id()) };
    let states = (
      a.try_wait().unwrap().is_some(),
      b.try_wait().unwrap().is_none(),
    );
    let _ = (a.kill(), b.kill(), a.wait(), b.wait());
    assert!(ok);
    assert_eq!(states, (true, true));
  }
}
