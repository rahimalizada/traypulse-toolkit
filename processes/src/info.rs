use super::*;
use std::{collections::HashMap, sync::Arc};
use windows_sys::{
  Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessCommandLineInformation, ProcessIoPriority,
  },
  Win32::{
    Security::*,
    Storage::FileSystem::*,
    System::{RemoteDesktop::*, Services::*, SystemInformation::*, Threading::*},
  },
};

pub fn wide(s: &str) -> Vec<u16> {
  s.encode_utf16().chain([0]).collect()
}
pub fn string(s: &[u16]) -> String {
  String::from_utf16_lossy(s.split(|&v| v == 0).next().unwrap_or_default())
}
pub fn ticks(t: FILETIME) -> i64 {
  ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64
}
pub fn now() -> i64 {
  unsafe {
    let mut t = zeroed();
    GetSystemTimeAsFileTime(&mut t);
    ticks(t)
  }
}

pub fn session(id: u32) -> Arc<str> {
  if id == 0 {
    return "System services".into();
  }
  unsafe {
    let mut b = null_mut();
    let mut size = 0;
    if WTSQuerySessionInformationW(null_mut(), id, WTSUserName, &mut b, &mut size) != 0
      && !b.is_null()
    {
      let s = string(std::slice::from_raw_parts(b, size as usize / 2));
      WTSFreeMemory(b.cast());
      if !s.is_empty() {
        let mut status = null_mut();
        if WTSQuerySessionInformationW(null_mut(), id, WTSConnectState, &mut status, &mut size) != 0
          && !status.is_null()
        {
          let state = match std::slice::from_raw_parts(status.cast::<i32>(), size as usize / 4) {
            [] => "unknown",
            [n, ..] if *n == WTSActive => "active",
            [n, ..] if *n == WTSDisconnected => "disconnected",
            [n, ..] if *n == WTSConnected => "connected",
            [n, ..] if *n == WTSIdle => "idle",
            _ => "other",
          };
          WTSFreeMemory(status.cast());
          return format!("{s} · {state}").into();
        }
        return s.into();
      }
    }
  }
  format!("Session {id}").into()
}
pub fn services() -> HashMap<u32, String> {
  let mut map = HashMap::new();
  unsafe {
    let h = OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE);
    if h.is_null() {
      return map;
    }
    let mut buf = vec![0u64; 32768];
    let mut count = 0;
    if EnumServicesStatusExW(
      h,
      SC_ENUM_PROCESS_INFO,
      SERVICE_WIN32,
      SERVICE_ACTIVE,
      buf.as_mut_ptr().cast(),
      262144,
      &mut 0,
      &mut count,
      null_mut(),
      null(),
    ) != 0
    {
      for service in std::slice::from_raw_parts(
        buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
        count as usize,
      ) {
        let names = map
          .entry(service.ServiceStatusProcess.dwProcessId)
          .or_insert_with(String::new);
        for p in [service.lpServiceName, service.lpDisplayName] {
          if p.is_null() {
            continue;
          }
          let mut n = 0;
          while *p.add(n) != 0 {
            n += 1;
          }
          if !names.is_empty() {
            names.push_str(if p == service.lpServiceName {
              "\n"
            } else {
              " · "
            });
          }
          names.push_str(&String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
        }
      }
    }
    CloseServiceHandle(h);
  }
  map
}

pub struct Handle(pub HANDLE);
impl Drop for Handle {
  fn drop(&mut self) {
    unsafe {
      CloseHandle(self.0);
    }
  }
}
pub fn open(key: (u32, i64), rights: u32) -> Option<Handle> {
  unsafe {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, 0, key.0);
    if h.is_null() {
      return None;
    }
    let handle = Handle(h);
    let mut start = zeroed();
    if GetProcessTimes(h, &mut start, &mut zeroed(), &mut zeroed(), &mut zeroed()) == 0
      || ticks(start) != key.1
    {
      return None;
    }
    Some(handle)
  }
}

#[derive(Default)]
pub struct Extra {
  pub role: &'static str,
  pub arch: String,
  pub elevated: String,
  pub efficiency: String,
  pub io: String,
  pub priority: String,
  pub command: String,
  pub version: [String; 3],
}
pub fn extra(key: (u32, i64), path: &str, mask: u64) -> Extra {
  let mut e = Extra::default();
  if mask & ((15 << 52) | (15 << 57) | (1 << 63)) == 0 {
    return e;
  }
  if mask & (7 << 57) != 0 && !path.is_empty() {
    e.version = version(path);
  }
  let Some(h) = open(key, 0) else { return e };
  unsafe {
    let (mut a, mut native) = (0, 0);
    if mask & (1 << 52) != 0 && IsWow64Process2(h.0, &mut a, &mut native) != 0 {
      e.arch = match if a == 0 { native } else { a } {
        0x8664 => "x64",
        0x14c => "x86",
        0xaa64 => "ARM64",
        _ => "Other",
      }
      .into();
    }
    let mut token = null_mut();
    if mask & (1 << 53) != 0 && OpenProcessToken(h.0, TOKEN_QUERY, &mut token) != 0 {
      let mut elevated = 0u32;
      if GetTokenInformation(
        token,
        TokenElevation,
        (&mut elevated as *mut u32).cast(),
        4,
        &mut 0,
      ) != 0
      {
        e.elevated = if elevated != 0 { "Yes" } else { "No" }.into();
      }
      CloseHandle(token);
    }
    let mut power: PROCESS_POWER_THROTTLING_STATE = zeroed();
    power.Version = 1;
    if mask & (1 << 54) != 0
      && GetProcessInformation(
        h.0,
        ProcessPowerThrottling,
        (&mut power as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
        size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
      ) != 0
    {
      e.efficiency = if power.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0 {
        "Throttled"
      } else {
        "Normal"
      }
      .into();
    }
    let mut priority = 0u32;
    if mask & (1 << 55) != 0
      && GetProcessInformation(
        h.0,
        ProcessMemoryPriority,
        (&mut priority as *mut u32).cast(),
        4,
      ) != 0
    {
      e.priority = priority.to_string();
    }
    if mask & (1 << 63) != 0
      && NtQueryInformationProcess(
        h.0,
        ProcessIoPriority,
        (&mut priority as *mut u32).cast(),
        4,
        null_mut(),
      ) == 0
    {
      e.io = match priority {
        0 => "Very low",
        1 => "Low",
        2 => "Normal",
        3 => "High",
        4 => "Critical",
        _ => "Unknown",
      }
      .into();
    }
    if mask & (1 << 60) != 0 {
      let mut needed = 0;
      NtQueryInformationProcess(
        h.0,
        ProcessCommandLineInformation,
        null_mut(),
        0,
        &mut needed,
      );
      if (size_of::<UNICODE_STRING>() as u32..=131072).contains(&needed) {
        let mut data = vec![0u64; (needed as usize).div_ceil(8)];
        if NtQueryInformationProcess(
          h.0,
          ProcessCommandLineInformation,
          data.as_mut_ptr().cast(),
          needed,
          &mut needed,
        ) == 0
        {
          let text = &*data.as_ptr().cast::<UNICODE_STRING>();
          if !text.Buffer.is_null() {
            e.command = String::from_utf16_lossy(std::slice::from_raw_parts(
              text.Buffer,
              text.Length as usize / 2,
            ));
          }
        }
      }
    }
  }
  e
}

pub fn role(command: &str) -> &'static str {
  for arg in command.split_ascii_whitespace() {
    match arg {
      "--type=renderer" | "-contentproc" => return "Renderer",
      "--type=gpu-process" => return "GPU process",
      "--type=utility" => return "Utility",
      "--type=crashpad-handler" => return "Crash handler",
      _ => {}
    }
  }
  ""
}

pub fn identity(h: HANDLE) -> (String, String) {
  let mut owner = String::from("Unavailable");
  let mut integrity = owner.clone();
  unsafe {
    let mut raw = null_mut();
    if OpenProcessToken(h, TOKEN_QUERY, &mut raw) != 0 {
      let token = Handle(raw);
      let mut buf = [0u64; 128];
      if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), 1024, &mut 0) != 0 {
        let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut name = [0; 256];
        let mut domain = [0; 256];
        if LookupAccountSidW(
          null(),
          sid,
          name.as_mut_ptr(),
          &mut 256,
          domain.as_mut_ptr(),
          &mut 256,
          &mut 0,
        ) != 0
        {
          owner = format!("{}\\{}", string(&domain), string(&name));
        }
      }
      if GetTokenInformation(
        token.0,
        TokenIntegrityLevel,
        buf.as_mut_ptr().cast(),
        1024,
        &mut 0,
      ) != 0
      {
        let sid = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let n = *GetSidSubAuthorityCount(sid);
        if n > 0 {
          integrity = match *GetSidSubAuthority(sid, u32::from(n - 1)) {
            0..4096 => "Untrusted",
            4096..8192 => "Low",
            8192..12288 => "Medium",
            12288..16384 => "High",
            16384..20480 => "System",
            _ => "Protected",
          }
          .into();
        }
      }
    }
  }
  (owner, integrity)
}

pub(super) fn version(path: &str) -> [String; 3] {
  let path = wide(path);
  unsafe {
    let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
    if size == 0 || size > 4_194_304 {
      return Default::default();
    }
    let mut buf = vec![0u8; size as usize];
    if GetFileVersionInfoW(path.as_ptr(), 0, size, buf.as_mut_ptr().cast()) == 0 {
      return Default::default();
    }
    let mut ptr = null_mut();
    let mut n = 0;
    if VerQueryValueW(
      buf.as_ptr().cast(),
      w!("\\VarFileInfo\\Translation"),
      &mut ptr,
      &mut n,
    ) == 0
      || ptr.is_null()
    {
      return Default::default();
    }
    let [lang, page, ..] = std::slice::from_raw_parts(ptr.cast::<u16>(), n as usize / 2) else {
      return Default::default();
    };
    let prefix = format!("\\StringFileInfo\\{lang:04x}{page:04x}\\");
    ["FileDescription", "CompanyName", "FileVersion"].map(|field| {
      if VerQueryValueW(
        buf.as_ptr().cast(),
        wide(&(prefix.clone() + field)).as_ptr(),
        &mut ptr,
        &mut n,
      ) != 0
        && n > 0
      {
        string(std::slice::from_raw_parts(ptr.cast(), n as usize))
      } else {
        String::new()
      }
    })
  }
}
pub fn hardware() -> Vec<(&'static str, String)> {
  let mut cards = Vec::new();
  unsafe {
    let mask = GetLogicalDrives();
    for i in 0..26 {
      if mask & (1 << i) == 0 {
        continue;
      }
      let drive = format!("{}:\\", char::from(b'A' + i));
      let path = wide(&drive);
      if GetDriveTypeW(path.as_ptr()) != windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED
      {
        continue;
      }
      let (mut total, mut free) = (0, 0);
      if GetDiskFreeSpaceExW(path.as_ptr(), null_mut(), &mut total, &mut free) != 0 {
        cards.push((
          "Storage",
          format!(
            "{}   {} free of {}",
            drive,
            draw::bytes(free as f64),
            draw::bytes(total as f64)
          ),
        ));
      }
    }
    let mut adapter = DISPLAY_DEVICEW {
      cb: size_of::<DISPLAY_DEVICEW>() as u32,
      ..zeroed()
    };
    let mut i = 0;
    while EnumDisplayDevicesW(null(), i, &mut adapter, 0) != 0 {
      if adapter.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0 {
        let name = string(&adapter.DeviceString);
        if !cards.iter().any(|(_, s)| s == &name) {
          cards.push(("Graphics", name));
        }
      }
      i += 1;
    }
  }
  cards
}
