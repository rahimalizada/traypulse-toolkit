use windows_sys::{core::w, Win32::System::Registry::*};

pub const APPLY: u32 = 0x8050;
pub const PANEL: u32 = APPLY + 1;
pub const HOVER: u32 = APPLY + 2;
pub const MENU: u32 = APPLY + 3;
pub const SETTINGS: u32 = APPLY + 4;
pub const CPU_ICON: usize = 0;
pub const RAM_ICON: usize = 1;
pub const STYLE: usize = 2;
pub const CARD: usize = 3;
pub const RIGHT: usize = 4;
pub const KEY: usize = 5;
pub const HOLD: usize = 6;
pub const HIGH: usize = 7;
#[cfg(test)]
pub const CRITICAL: usize = 8;
pub const METRICS: usize = 13;
pub const DESK: usize = HIGH + 2 * METRICS;
pub const BAR: usize = DESK + 15 + METRICS;
pub const LOCK: usize = BAR + 15 + METRICS;
pub const COUNT: usize = LOCK + 1;
pub const PATH: *const u16 = w!("Software\\TrayPulse Toolkit");
pub const VALUE: *const u16 = w!("ComponentsV1");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config(pub [u8; COUNT]);

impl Default for Config {
  fn default() -> Self {
    let mut a = [0; COUNT];
    a[CPU_ICON] = 1;
    a[RAM_ICON] = 1;
    for base in [DESK, BAR] {
      a[base + 1] = u8::from(base == BAR);
      a[base + 3] = 1;
      a[base + 5] = 1;
      a[base + 6] = 1;
      a[base + 7] = 1;
      a[base + 8] = 1;
      a[base + 9] = 1;
      a[base + 15] = 1;
      a[base + 16] = 1;
    }
    Self(a)
  }
}
impl Config {
  pub fn read() -> Self {
    let mut c = Self::default();
    let mut len = COUNT as u32;
    if unsafe {
      RegGetValueW(
        HKEY_CURRENT_USER,
        PATH,
        VALUE,
        RRF_RT_REG_BINARY,
        std::ptr::null_mut(),
        c.0.as_mut_ptr().cast(),
        &mut len,
      )
    } != 0
      || !c.upgrade(len as usize)
      || !c.valid()
    {
      return Self::default();
    }
    c
  }
  /// Makes room for drive temperature in a choice saved by 0.13.1 or earlier.
  fn upgrade(&mut self, len: usize) -> bool {
    if len == COUNT {
      return true;
    }
    let old = std::mem::replace(&mut self.0, [0; COUNT]);
    let (mut from, mut to) = (0, 0);
    // Everything up to the last limit, each monitor, then the position lock.
    for (size, new) in [(HIGH + 24, 2), (27, 1), (27, 1), (1, 0)] {
      self.0[to..to + size].copy_from_slice(&old[from..from + size]);
      from += size;
      to += size + new;
    }
    len == from
  }
  pub fn valid(&self) -> bool {
    let a = self.0;
    a[..7]
      .iter()
      .zip([1, 1, 5, 1, 1, 4, 4])
      .all(|(v, max)| *v <= max)
      && a[LOCK] <= 1
      && a[HIGH..DESK]
        .as_chunks::<2>()
        .0
        .iter()
        .all(|pair| pair[1] == 0 || pair[1] > pair[0])
      && a[HIGH..DESK].iter().all(|v| *v <= 100)
      && [DESK, BAR].iter().all(|&b| {
        a[b..b + 15]
          .iter()
          .zip([1, 1, 1, 1, 3, 3, 3, 1, 1, 1, 4, 8, 4, 20, 2])
          .all(|(v, max)| *v <= max)
          && a[b + 15..b + 15 + METRICS].contains(&1)
          && a[b + 15..b + 15 + METRICS].iter().all(|v| *v <= 1)
      })
  }
  pub fn save(&self) -> bool {
    unsafe {
      RegSetKeyValueW(
        HKEY_CURRENT_USER,
        PATH,
        VALUE,
        REG_BINARY,
        self.0.as_ptr().cast(),
        COUNT as u32,
      ) == 0
    }
  }
}

#[derive(Default, Clone, Copy)]
pub struct Warning {
  level: u8,
  pending: u8,
  since: u64,
}
impl Warning {
  pub fn update(&mut self, c: &Config, i: usize, value: f64, now: u64) -> u8 {
    let hold = [0, 1000, 3000, 5000, 10000][c.0[HOLD] as usize];
    let mut level = 0;
    for n in 1..=2 {
      let limit = c.0[HIGH + i * 2 + n - 1] as f64;
      let margin = if hold > 0 && self.level >= n as u8 {
        if matches!(i, 0..=4) {
          3.
        } else {
          limit * 0.1
        }
      } else {
        0.
      };
      if limit > 0. && value >= limit - margin {
        level = n as u8
      }
    }
    if level != self.pending {
      self.pending = level;
      self.since = now
    }
    if level <= self.level || now.saturating_sub(self.since) >= hold {
      self.level = level
    }
    self.level
  }
}
#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn defaults_keep_only_existing_icons() {
    let mut c = Config::default();
    assert!(c.valid());
    assert_eq!(&c.0[..7], &[1, 1, 0, 0, 0, 0, 0]);
    assert_eq!(c.0[DESK] + c.0[BAR], 0);
    c.0[HOLD] = 255;
    assert!(!c.valid());
  }
  #[test]
  fn choices_from_earlier_releases_are_kept() {
    let mut c = Config([0; COUNT]);
    c.0[..86].copy_from_slice(&std::array::from_fn::<u8, 86, _>(|i| i as u8 + 1));
    assert!(c.upgrade(86));
    assert_eq!(c.0[HIGH..HIGH + 2], [8, 9]);
    assert_eq!(c.0[DESK - 3..DESK + 1], [31, 0, 0, 32]);
    assert_eq!(c.0[BAR - 2..BAR + 1], [58, 0, 59]);
    assert_eq!(c.0[LOCK - 2..], [85, 0, 86]);
    assert!(!c.upgrade(40));
  }
  #[test]
  fn sustained_and_recovered() {
    let mut c = Config::default();
    c.0[HIGH] = 80;
    c.0[CRITICAL] = 90;
    c.0[HOLD] = 2;
    let mut w = Warning::default();
    for (now, v, expected) in [
      (0, 80., 0),
      (2999, 85., 0),
      (3000, 80., 1),
      (3200, 78., 1),
      (4000, 95., 1),
      (7000, 96., 2),
      (7300, 85., 1),
      (7600, 70., 0),
    ] {
      assert_eq!(w.update(&c, 0, v, now), expected)
    }
  }
}
