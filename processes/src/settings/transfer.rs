use super::*;
use std::{
  fs::{File, OpenOptions},
  io::{Read, Write},
};
use windows_sys::Win32::UI::Controls::Dialogs::*;

const PREFIX: &[u8] = b"TrayPulse Settings\r\n";
fn encode(p: Prefs) -> Vec<u8> {
  let mut b = PREFIX.to_vec();
  b.push(3);
  b.extend_from_slice(&p.0[..PORTABLE]);
  b.extend_from_slice(&p.0[FACES..]);
  b.extend_from_slice(&checksum(&b).to_le_bytes());
  b
}
// Detect accidental damage. All values must pass independent range validation.
fn checksum(b: &[u8]) -> u32 {
  b.iter().fold(0u32, |s, &v| s.rotate_left(5) ^ v as u32)
}
fn decode(b: &[u8], mut current: Prefs) -> Result<Prefs, &'static str> {
  let corrupt = "Damaged or invalid settings file";
  let data = b
    .strip_prefix(PREFIX)
    .ok_or("Not a TrayPulse settings file")?;
  let len = match data.first() {
    Some(1) => 18,
    Some(2) => PORTABLE,
    Some(3) => PORTABLE + COUNT - FACES,
    Some(4..) => return Err("This file needs a newer version of TrayPulse"),
    _ => return Err(corrupt),
  };
  if data.len() != len + 5 || checksum(&b[..b.len() - 4]).to_le_bytes() != data[1 + len..] {
    return Err(corrupt);
  }
  current.0[..PORTABLE].copy_from_slice(&Prefs::defaults().0[..PORTABLE]);
  let n = len.min(PORTABLE);
  current.0[..n].copy_from_slice(&data[1..1 + n]);
  if len > PORTABLE {
    current.0[FACES..].copy_from_slice(&data[1 + n..1 + len]);
  } else {
    current.0[FACES..].fill(0);
  }
  current.valid().then_some(current).ok_or(corrupt)
}
pub(super) unsafe fn file(hwnd: HWND, save: bool, p: Prefs) -> Result<Option<Prefs>, &'static str> {
  let mut name = [0u16; 32768];
  let mut dlg = OPENFILENAMEW {
    lStructSize: size_of::<OPENFILENAMEW>() as u32,
    hwndOwner: hwnd,
    lpstrFile: name.as_mut_ptr(),
    nMaxFile: name.len() as u32,
    lpstrDefExt: w!("tpsettings"),
    lpstrFilter: w!("TrayPulse settings\0*.tpsettings\0"),
    Flags: OFN_EXPLORER
      | OFN_NOCHANGEDIR
      | OFN_PATHMUSTEXIST
      | if save {
        OFN_OVERWRITEPROMPT
      } else {
        OFN_FILEMUSTEXIST
      },
    ..zeroed()
  };
  if (if save {
    GetSaveFileNameW(&mut dlg)
  } else {
    GetOpenFileNameW(&mut dlg)
  }) == 0
  {
    return if CommDlgExtendedError() == 0 {
      Ok(None)
    } else {
      Err("Could not open the Windows file picker")
    };
  }
  let path = std::path::PathBuf::from(info::string(&name));
  if save {
    if !path
      .extension()
      .is_some_and(|ext| ext.eq_ignore_ascii_case("tpsettings"))
    {
      return Err("Use the .tpsettings file extension");
    }
    OpenOptions::new()
      .create(true)
      .truncate(true)
      .write(true)
      .open(path)
      .and_then(|mut f| f.write_all(&encode(p)))
      .map_err(|_| "Could not export settings")?;
    Ok(None)
  } else {
    let mut b = vec![];
    File::open(path)
      .and_then(|f| f.take(1025).read_to_end(&mut b))
      .map_err(|_| "Could not read settings")?;
    if b.len() > 1024 {
      return Err("Settings file too large");
    }
    let next = decode(&b, p)?;
    Ok(confirm(hwnd,"Replace appearance, navigation and refresh preferences? Shortcuts, sign-in, permissions, tray visibility, process lists and history are excluded.").then_some(next))
  }
}
#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn import_validates_and_preserves_private_state() {
    let mut source = Prefs::defaults();
    source.0[THEME] = 2;
    source.0[MODS] = 3;
    source.0[KEY] = 75;
    let mut target = Prefs::defaults();
    target.0[ELEVATE] = 0;
    target.0[HIDE] = 1;
    let b = encode(source);
    let output = decode(&b, target).unwrap();
    assert_eq!(output.0[THEME], 2);
    assert_eq!(output.0[PORTABLE..], target.0[PORTABLE..]);
    for n in 0..b.len() {
      assert!(decode(&b[..n], target).is_err())
    }
    for n in 0..b.len() {
      let mut bad = b.clone();
      bad[n] ^= 1;
      assert!(decode(&bad, target).is_err())
    }
    source.0[SIZE] = 255;
    assert!(decode(&encode(source), target).is_err());
    let mut old = PREFIX.to_vec();
    old.push(1);
    old.extend_from_slice(&output.0[..18]);
    old.extend_from_slice(&checksum(&old).to_le_bytes());
    assert_eq!(decode(&old, target).unwrap(), output)
  }
}
