// The tray reads only the launch preferences and shortcut. Never put commands,
// paths, recording data or power state in the portable part of this value.
use windows_sys::{core::w, Win32::System::Registry::*};

pub const RELOAD: u32 = 0x8060;
pub const RESTORE: u32 = RELOAD + 1;
pub const OPTIONS: u32 = RELOAD + 2;
// Slot 0 held the language. It stays, so that saved settings and exports keep working.
pub const THEME: usize = 1;
pub const SIDE: usize = 2;
pub const SCALE: usize = 3;
pub const SIZE: usize = 4;
pub const FONT: usize = 5;
pub const MONO: usize = 6;
pub const OVERVIEW: usize = 7;
pub const SYSTEM: usize = 8;
pub const ACCENT: usize = 9;
pub const REGION: usize = 10;
/// Three kinds of byte units, then the same three with network speed in bits.
pub const UNITS: usize = 11;
pub const BACKDROP: usize = 12;
/// 0 opens the page used last. Processes, page 0 itself, comes after the others.
pub const START: usize = 13;
pub const REOPEN: usize = 14;
pub const MOTION: usize = 15;
pub const CHARTS: usize = 16;
pub const INTERVAL: usize = 17;
pub const CONNECTION: usize = 18;
pub const DETAIL: usize = 19;
pub const MODE: usize = 20;
pub const CLOCK: usize = 21;
pub const VISIBLE: usize = 22;
pub const TRAY_RATE: usize = 23;
pub const PORTABLE: usize = 24;
pub const ELEVATE: usize = 24;
pub const HIDE: usize = 25;
pub const MODS: usize = 26;
pub const KEY: usize = 27;
pub const SORT: usize = 28;
pub const FACES: usize = SORT + 8;
pub const COUNT: usize = FACES + 128;
const LIMIT: [u8; FACES] = [
  14, 2, 1, 7, 9, 5, 3, 2, 1, 5, 4, 5, 2, 8, 1, 2, 2, 3, 3, 1, 2, 2, 1, 3, 1, 1, 15, 255, 99, 1,
  20, 1, 20, 1, 20, 1,
];
pub const PATH: *const u16 = w!("Software\\TrayPulse Toolkit");
const NAME: *const u16 = w!("Preferences");
const VERSION: u8 = 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs(pub [u8; COUNT]);
impl Prefs {
  pub const fn defaults() -> Self {
    let mut a = [0; COUNT];
    a[SCALE] = 2;
    a[SIZE] = 2;
    a[INTERVAL] = 3;
    a[ELEVATE] = 1;
    Self(a)
  }
  pub fn face(&self, index: usize) -> [u16; 32] {
    let offset = FACES + 64 * (index - FONT);
    std::array::from_fn(|i| {
      u16::from_le_bytes(
        self.0[offset + 2 * i..offset + 2 * i + 2]
          .try_into()
          .unwrap(),
      )
    })
  }
  pub fn valid(&self) -> bool {
    self.0.iter().zip(LIMIT).all(|(&v, max)| v <= max)
      && [FONT, MONO].into_iter().all(|idx| {
        let name = self.face(idx);
        let Some(end) = name.iter().position(|&c| c == 0) else {
          return false;
        };
        name[end..].iter().all(|&c| c == 0)
          && char::decode_utf16(name[..end].iter().copied())
            .all(|c| c.is_ok_and(|v| !v.is_control() && !matches!(v, '/' | '\\' | ':')))
      })
      && ((self.0[MODS] == 0 && self.0[KEY] == 0) || shortcut(self.0[MODS], self.0[KEY]))
  }
  pub fn read() -> Self {
    let mut buf = [0u8; COUNT + 1];
    let mut n = buf.len() as u32;
    if unsafe {
      RegGetValueW(
        HKEY_CURRENT_USER,
        PATH,
        NAME,
        RRF_RT_REG_BINARY,
        std::ptr::null_mut(),
        buf.as_mut_ptr().cast(),
        &mut n,
      )
    } != 0
      || n as usize != buf.len()
      || buf[0] != VERSION
    {
      return Self::defaults();
    }
    let p = Self(buf[1..].try_into().unwrap());
    if p.valid() {
      p
    } else {
      Self::defaults()
    }
  }
  pub fn save(self) -> bool {
    if !self.valid() {
      return false;
    }
    let mut buf = [VERSION; COUNT + 1];
    buf[1..].copy_from_slice(&self.0);
    unsafe {
      RegSetKeyValueW(
        HKEY_CURRENT_USER,
        PATH,
        NAME,
        REG_BINARY,
        buf.as_ptr().cast(),
        buf.len() as u32,
      ) == 0
    }
  }
}
pub fn shortcut(m: u8, k: u8) -> bool {
  // Require Ctrl or Alt. Leave shell, input method, Task Manager and power keys alone.
  m & 3 != 0
    && m & !7 == 0
    && matches!(k,48..=57|65..=90|112..=122)
    && !matches!(
      (m, k),
      (1, 115) | (2, 67 | 86 | 88 | 90 | 70 | 65 | 48..=57) | (7, 77)
    )
}
#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn validate_preferences_and_shortcuts() {
    let mut p = Prefs::defaults();
    assert!(p.valid());
    for i in 0..FACES {
      if LIMIT[i] != 255 {
        p.0[i] = LIMIT[i] + 1;
        assert!(!p.valid());
        p = Prefs::defaults()
      }
    }
    assert!(shortcut(3, 75));
    assert!(!shortcut(0, 75));
    assert!(!shortcut(7, 77));
    assert!(!shortcut(6, 27));
    assert!(!shortcut(1, 115));
  }
}
