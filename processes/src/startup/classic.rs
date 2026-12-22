use super::*;
use ::windows::{
  core::{Interface, PCWSTR},
  Win32::{
    System::Com::*,
    UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH},
  },
};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows_sys::Win32::{
  System::{Com::CoTaskMemFree, Registry::*},
  UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup, SHGetKnownFolderPath},
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
struct Key(HKEY);
impl Drop for Key {
  fn drop(&mut self) {
    unsafe {
      RegCloseKey(self.0);
    }
  }
}
fn check(error: u32) -> Result<(), String> {
  if error == 0 {
    Ok(())
  } else {
    Err(std::io::Error::from_raw_os_error(error as i32).to_string())
  }
}
impl Key {
  fn open(machine: bool, path: &str, mode: u32, create: bool) -> Result<Option<Self>, String> {
    let mut k = null_mut();
    let root = if machine {
      HKEY_LOCAL_MACHINE
    } else {
      HKEY_CURRENT_USER
    };
    let path = info::wide(path);
    let rc = unsafe {
      if create {
        RegCreateKeyExW(
          root,
          path.as_ptr(),
          0,
          null(),
          0,
          mode,
          null(),
          &mut k,
          null_mut(),
        )
      } else {
        RegOpenKeyExW(root, path.as_ptr(), 0, mode, &mut k)
      }
    };
    if rc == ERROR_FILE_NOT_FOUND {
      return Ok(None);
    }
    check(rc)?;
    Ok(Some(Self(k)))
  }
  fn data(&self, name: &str, kind: u32, size: usize) -> Result<Option<Vec<u8>>, String> {
    let mut data = vec![0; size];
    let mut n = size as u32;
    let rc = unsafe {
      RegGetValueW(
        self.0,
        null(),
        info::wide(name).as_ptr(),
        kind | RRF_NOEXPAND,
        null_mut(),
        data.as_mut_ptr().cast(),
        &mut n,
      )
    };
    if rc == ERROR_FILE_NOT_FOUND {
      return Ok(None);
    }
    check(rc)?;
    data.truncate(n as usize);
    Ok(Some(data))
  }
  fn write(&self, name: &str, kind: u32, data: &[u8]) -> Result<(), String> {
    check(unsafe {
      RegSetValueExW(
        self.0,
        info::wide(name).as_ptr(),
        0,
        kind,
        data.as_ptr(),
        data.len() as u32,
      )
    })
  }
}
fn approval(group: &str) -> String {
  format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{group}")
}
fn state(data: Option<&[u8]>) -> State {
  match data {
    None => State::Enabled,
    Some([2 | 6, 0, 0, 0, ..]) => State::Enabled,
    Some([3 | 7, 0, 0, 0, ..]) => State::Disabled,
    _ => State::Unknown,
  }
}
fn approved(machine: bool, group: &str, name: &str) -> State {
  match Key::open(
    machine,
    &approval(group),
    KEY_QUERY_VALUE | KEY_WOW64_64KEY,
    false,
  ) {
    Ok(None) => State::Enabled,
    Ok(Some(k)) => k
      .data(name, RRF_RT_REG_BINARY, 12)
      .map_or(State::Unknown, |d| state(d.as_deref())),
    Err(_) => State::Unknown,
  }
}
fn view(group: &str) -> u32 {
  if group == "Run32" {
    KEY_WOW64_32KEY
  } else {
    KEY_WOW64_64KEY
  }
}
pub(super) fn registry(
  rows: &mut Vec<Entry>,
  machine: bool,
  group: &'static str,
) -> Result<(), String> {
  let Some(k) = Key::open(machine, RUN, KEY_QUERY_VALUE | view(group), false)? else {
    return Ok(());
  };
  let mut name = vec![0u16; 16384];
  let mut data = vec![0u16; 32768];
  for i in 0.. {
    let mut n = name.len() as u32;
    let mut bytes = data.len() as u32 * 2;
    let mut ty = 0;
    let rc = unsafe {
      RegEnumValueW(
        k.0,
        i,
        name.as_mut_ptr(),
        &mut n,
        null_mut(),
        &mut ty,
        data.as_mut_ptr().cast(),
        &mut bytes,
      )
    };
    if rc == ERROR_NO_MORE_ITEMS {
      break;
    }
    if rc == ERROR_MORE_DATA {
      continue;
    }
    check(rc)?;
    if !matches!(ty, REG_SZ | REG_EXPAND_SZ) {
      continue;
    }
    let Ok(raw) = String::from_utf16(&name[..n as usize]) else {
      continue;
    };
    let cmd = info::string(&data[..bytes as usize / 2]);
    let label = if group == "Run32" {
      "Registry (all users, 32-bit)"
    } else if machine {
      "Registry (all users)"
    } else {
      "Registry (current user)"
    };
    rows.push(Entry::new(
      Source::Run(machine, group),
      &raw,
      label,
      approved(machine, group, &raw),
      target(&cmd, ""),
      cmd,
    ));
  }
  Ok(())
}
fn shortcut(file: &Path) -> ::windows::core::Result<(PathBuf, String)> {
  unsafe {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    link
      .cast::<IPersistFile>()?
      .Load(PCWSTR(path.as_ptr()), STGM_READ)?;
    let mut b = vec![0u16; 32768];
    link.GetPath(&mut b, null_mut(), SLGP_RAWPATH.0 as u32)?;
    let exe = info::string(&b);
    b[0] = 0;
    link.GetArguments(&mut b)?;
    let args = info::string(&b);
    b[0] = 0;
    link.GetWorkingDirectory(&mut b)?;
    Ok((resolve(&exe, &info::string(&b)), command(&exe, &args)))
  }
}
pub(super) fn folder(rows: &mut Vec<Entry>, machine: bool) -> Result<(), String> {
  let mut ptr = null_mut();
  let id = if machine {
    FOLDERID_CommonStartup
  } else {
    FOLDERID_Startup
  };
  if unsafe { SHGetKnownFolderPath(&id, 0, null_mut(), &mut ptr) } < 0 {
    return Err("Startup folder unavailable".into());
  }
  let folder = unsafe {
    let mut n = 0;
    while *ptr.add(n) != 0 {
      n += 1
    }
    let p = PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
      ptr, n,
    )));
    CoTaskMemFree(ptr.cast());
    p
  };
  let files = match std::fs::read_dir(folder) {
    Ok(f) => f,
    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
    Err(e) => return Err(e.to_string()),
  };
  for item in files {
    let file = item.map_err(|e| e.to_string())?.path();
    let Some(name) = file.file_name().and_then(|s| s.to_str()) else {
      continue;
    };
    if name.eq_ignore_ascii_case("desktop.ini") || file.is_dir() {
      continue;
    }
    let (path, cmd) = if name.to_ascii_lowercase().ends_with(".lnk") {
      shortcut(&file).unwrap_or_else(|_| (PathBuf::new(), file.display().to_string()))
    } else {
      (file.clone(), file.display().to_string())
    };
    let label = if machine {
      "Startup folder (all users)"
    } else {
      "Startup folder (current user)"
    };
    rows.push(Entry::new(
      Source::Folder(machine, file.clone()),
      name,
      label,
      approved(machine, "StartupFolder", name),
      path,
      cmd,
    ));
  }
  Ok(())
}
fn app_key(family: &str, id: &str) -> String {
  format!(
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\{family}\{id}"
  )
}
pub(super) fn app_state(family: &str, id: &str, default: bool) -> State {
  let read = || {
    let Some(k) = Key::open(false, &app_key(family, id), KEY_QUERY_VALUE, false)? else {
      return Ok(None);
    };
    k.data("State", RRF_RT_REG_DWORD, 4)
  };
  match read() {
    Ok(Some(d)) => match d.as_slice() {
      [0 | 1, 0, 0, 0] => State::Disabled,
      [2, 0, 0, 0] => State::Enabled,
      [3, 0, 0, 0] => State::Blocked,
      [4, 0, 0, 0] => State::Managed,
      _ => State::Unknown,
    },
    Ok(None) if default => State::Enabled,
    Ok(None) => State::Disabled,
    Err(_) => State::Unknown,
  }
}
/// Starts a program at sign-in through the current user's Run key.
pub(super) fn add_run(name: &str, exe: &Path) -> Result<(), String> {
  let k = Key::open(false, RUN, KEY_SET_VALUE, true)?.ok_or("Run key unavailable")?;
  let cmd: Vec<u8> = info::wide(&format!("\"{}\"", exe.display()))
    .iter()
    .flat_map(|c| c.to_le_bytes())
    .collect();
  k.write(name, REG_SZ, &cmd)
}
pub(super) fn apply(row: &Entry, remove: bool) -> Result<(), String> {
  let name = &row.raw;
  let (machine, group) = match &row.source {
    Source::Package(family, default) if !remove => {
      if app_state(family, name, *default) != row.state || !row.editable() {
        return Err("Package startup status changed".into());
      }
      let k = Key::open(false, &app_key(family, name), KEY_SET_VALUE, true)?
        .ok_or("Package unavailable")?;
      return k.write(
        "State",
        REG_DWORD,
        &(if row.state == State::Enabled { 1u32 } else { 2 }).to_le_bytes(),
      );
    }
    Source::Folder(machine, file) => {
      if remove {
        remove_item(file)?
      }
      (*machine, "StartupFolder")
    }
    Source::Run(machine, group) => {
      if remove {
        let key = Key::open(*machine, RUN, KEY_SET_VALUE | view(group), false)?
          .ok_or("Run key unavailable")?;
        check(unsafe { RegDeleteValueW(key.0, info::wide(name).as_ptr()) })?;
      }
      (*machine, *group)
    }
    _ => return Err("Unsupported operation".into()),
  };
  let Some(k) = Key::open(
    machine,
    &approval(group),
    KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY,
    !remove,
  )?
  else {
    return Ok(());
  };
  let old = k.data(name, RRF_RT_REG_BINARY, 12)?;
  if remove {
    if old.is_some() {
      check(unsafe { RegDeleteValueW(k.0, info::wide(name).as_ptr()) })?
    }
    return Ok(());
  }
  k.write(name, REG_BINARY, &toggled(old.as_deref(), row.state)?)
}
fn remove_item(file: &Path) -> Result<(), String> {
  std::fs::remove_file(file).map_err(|e| e.to_string())
}
#[test]
fn disposable_shortcut_preserves_arguments_and_removes_only_link() {
  let _reader = Reader::new();
  let dir = std::env::temp_dir().join(format!("ai-traypulse-startup-{}", std::process::id()));
  std::fs::create_dir(&dir).unwrap();
  let target = dir.join("Sample target.txt");
  let path = dir.join("Sample.lnk");
  std::fs::write(&target, "sample").unwrap();
  let args = r#"--sample "one two""#;
  unsafe {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
    link
      .SetPath(PCWSTR(info::wide(&target.to_string_lossy()).as_ptr()))
      .unwrap();
    link
      .SetArguments(PCWSTR(info::wide(args).as_ptr()))
      .unwrap();
    link
      .cast::<IPersistFile>()
      .unwrap()
      .Save(PCWSTR(info::wide(&path.to_string_lossy()).as_ptr()), true)
      .unwrap();
  }
  let result = shortcut(&path);
  // The temp folder can be a short name such as RUNNER~1; the link holds the long one.
  let real = target.canonicalize().unwrap();
  let found = result.as_ref().ok().and_then(|r| r.0.canonicalize().ok());
  remove_item(&path).unwrap();
  let contents = std::fs::read_to_string(&target).unwrap();
  std::fs::remove_file(&target).unwrap();
  std::fs::remove_dir(dir).unwrap();
  assert_eq!(contents, "sample");
  let (actual, cmd) = result.unwrap();
  assert_eq!(found, Some(real));
  assert_eq!(cmd, command(&actual.to_string_lossy(), args));
}
fn toggled(old: Option<&[u8]>, current: State) -> Result<[u8; 12], String> {
  if !matches!(current, State::Enabled | State::Disabled) || state(old) != current {
    return Err("Startup status changed".into());
  }
  let mut data = [0u8; 12];
  data[0] = if old.is_some_and(|d| d[0] >= 6) { 6 } else { 2 };
  if current == State::Enabled {
    data[0] += 1;
    data[4..].copy_from_slice(&info::now().to_le_bytes())
  }
  Ok(data)
}

#[test]
fn approval_roundtrip_preserves_code_family_and_rejects_stale_state() {
  for code in [2, 6] {
    let mut initial = [0; 12];
    initial[0] = code;
    let off = toggled(Some(&initial), State::Enabled).unwrap();
    assert!(state(Some(&off)) == State::Disabled);
    assert_ne!(&off[4..], &[0; 8]);
    assert!(toggled(Some(&off), State::Enabled).is_err());
    assert_eq!(toggled(Some(&off), State::Disabled).unwrap(), initial);
  }
  assert!(toggled(Some(&[99; 12]), State::Unknown).is_err());
}
