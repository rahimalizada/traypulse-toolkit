//! Only the companion may request elevation: after a denied counter, or from its menu.
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{
  Security::{GetTokenInformation, TokenElevation, TOKEN_QUERY},
  System::Threading::{GetCurrentProcess, OpenProcessToken},
  UI::Shell::ShellExecuteW,
};

pub(crate) fn elevated() -> Option<bool> {
  unsafe {
    let mut token = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
      return None;
    }
    let token = info::Handle(token);
    let mut flag = 0u32;
    let ok = GetTokenInformation(
      token.0,
      TokenElevation,
      (&mut flag as *mut u32).cast(),
      4,
      &mut 0,
    );
    (ok != 0).then_some(flag != 0)
  }
}

// A separate elevated guard lets the approved child start before the parent exits.
pub struct Instance {
  _guard: info::Handle,
}
pub fn start() -> Option<Instance> {
  let name = "TrayPulseProcesses";
  let title = "TrayPulse Toolkit — Processes";
  let admin = elevated() == Some(true);
  let suffix = if admin { ".Admin" } else { "" };
  let guard = info::wide(&format!("Local\\{name}{suffix}"));
  unsafe {
    let handle = CreateMutexW(null(), 0, guard.as_ptr());
    let duplicate = handle.is_null() || GetLastError() == ERROR_ALREADY_EXISTS;
    let hwnd = FindWindowW(null(), info::wide(title).as_ptr());
    if duplicate || (!admin && !hwnd.is_null()) {
      if !handle.is_null() {
        CloseHandle(handle);
      }
      if !hwnd.is_null() {
        if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
          ShowWindowAsync(hwnd, SW_RESTORE);
        }
        if let Some(page) = match std::env::args().nth(1).as_deref() {
          Some("--components") => Some(6),
          Some("--settings") => Some(7),
          _ => None,
        } {
          PostMessageW(hwnd, super::preferences::OPTIONS, page, 0);
        } else {
          PostMessageW(hwnd, super::preferences::RESTORE, 0, 0);
        }
        SetForegroundWindow(hwnd);
      }
      return None;
    }
    Some(Instance {
      _guard: info::Handle(handle),
    })
  }
}

/// Open a fresh window. Call it once this one is gone and its `Instance` released.
pub fn reopen() {
  if let Ok(exe) = std::env::current_exe() {
    let kept = std::env::args().filter(|arg| arg == "--standard");
    let _ = std::process::Command::new(exe).args(kept).spawn();
  }
}

/// Asks Windows to open an administrator copy. False when the user declines.
pub(crate) fn elevate() -> bool {
  let Ok(exe) = std::env::current_exe() else {
    return false;
  };
  let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
  unsafe {
    ShellExecuteW(
      GetActiveWindow(),
      w!("runas"),
      path.as_ptr(),
      w!("--elevated-restart"),
      null(),
      SW_SHOWNORMAL,
    ) as isize
      > 32
  }
}

#[derive(Default)]
pub(crate) struct Elevation {
  attempted: bool,
}
impl Elevation {
  fn request(
    &mut self,
    error: Option<u32>,
    token: impl FnOnce() -> Option<bool>,
    run: impl FnOnce() -> bool,
  ) -> bool {
    if self.attempted || error != Some(ERROR_ACCESS_DENIED) {
      return false;
    }
    self.attempted = true;
    token() == Some(false) && run()
  }
  pub fn restart(&mut self, error: Option<u32>) -> bool {
    if super::settings::pref(super::preferences::ELEVATE) == 0 {
      return false;
    }
    self.request(error, elevated, || {
      if std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--standard" || arg == "--elevated-restart")
      {
        return false;
      }
      elevate()
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn only_denied_activity_requests_consent() {
    let mut state = Elevation::default();
    for reason in [
      None,
      Some(ERROR_ALREADY_EXISTS),
      Some(ERROR_INVALID_PARAMETER),
    ] {
      assert!(!state.request(reason, || panic!(), || panic!()));
    }
    assert!(state.request(Some(ERROR_ACCESS_DENIED), || Some(false), || true));
  }
  #[test]
  fn cancellation_and_already_elevated_are_terminal() {
    for token in [None, Some(true), Some(false)] {
      let mut state = Elevation::default();
      assert!(!state.request(
        Some(ERROR_ACCESS_DENIED),
        || token,
        || {
          assert_eq!(token, Some(false));
          false
        }
      ));
      assert!(!state.request(Some(ERROR_ACCESS_DENIED), || panic!(), || panic!()));
    }
  }
}
