// Process rules, one registry value each: the program's file name and its packed
// choices. The companion edits them and the tray applies them.
use windows_sys::{
  core::w,
  Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE},
    System::{Registry::*, Threading::*},
  },
};

/// Asks the tray to reload the rules (0), or for the counts of rule n - 1.
pub const RULES: u32 = 0x8063;
const PATH: *const u16 = w!("Software\\TrayPulse Toolkit\\Rules");
const CLASSES: [PROCESS_CREATION_FLAGS; 5] = [
  IDLE_PRIORITY_CLASS,
  BELOW_NORMAL_PRIORITY_CLASS,
  NORMAL_PRIORITY_CLASS,
  ABOVE_NORMAL_PRIORITY_CLASS,
  HIGH_PRIORITY_CLASS,
];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
  /// File name only, such as backup.exe.
  pub name: String,
  /// 0 leaves it alone, then low to high.
  pub priority: u8,
  /// 0 leaves it alone, 1 turns it on and 2 off.
  pub efficiency: u8,
  pub off: bool,
}
impl Rule {
  pub fn new(name: &str) -> Self {
    Self {
      name: name.into(),
      priority: 0,
      efficiency: 0,
      off: false,
    }
  }
  fn unpack(name: &str, v: u32) -> Option<Self> {
    let rule = Self {
      name: name.into(),
      priority: (v & 7) as u8,
      efficiency: (v >> 3 & 3) as u8,
      off: v & 32 != 0,
    };
    (v < 64 && rule.valid()).then_some(rule)
  }
  fn pack(&self) -> u32 {
    self.priority as u32 | (self.efficiency as u32) << 3 | (self.off as u32) << 5
  }
  fn valid(&self) -> bool {
    self.priority as usize <= CLASSES.len()
      && self.efficiency < 3
      && !self.name.is_empty()
      && self.name.len() < 256
      && !self.name.contains(['\\', '/', ':', '\0'])
  }
  pub fn active(&self) -> bool {
    !self.off && (self.priority != 0 || self.efficiency != 0)
  }
  /// Whether an image path ends in this file name. Runs in the timer path: no allocation.
  pub fn matches(&self, path: &[u16]) -> bool {
    let from = path
      .iter()
      .rposition(|&c| c == b'\\' as u16)
      .map_or(0, |i| i + 1);
    char::decode_utf16(path[from..].iter().copied())
      .map(|c| c.unwrap_or('\0'))
      .flat_map(char::to_lowercase)
      .eq(self.name.chars().flat_map(char::to_lowercase))
  }
  pub unsafe fn apply(&self, process: HANDLE) -> bool {
    let mut ok = true;
    if self.priority != 0 {
      ok = SetPriorityClass(process, CLASSES[self.priority as usize - 1]) != 0
    }
    if self.efficiency != 0 {
      let state = PROCESS_POWER_THROTTLING_STATE {
        Version: 1,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if self.efficiency == 1 {
          PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
          0
        },
      };
      ok &= SetProcessInformation(
        process,
        ProcessPowerThrottling,
        (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
        size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
      ) != 0
    }
    ok
  }
  pub fn save(&self) -> bool {
    let value = self.pack();
    self.valid()
      && unsafe {
        RegSetKeyValueW(
          HKEY_CURRENT_USER,
          PATH,
          crate::wide(&self.name).as_ptr(),
          REG_DWORD,
          (&value as *const u32).cast(),
          4,
        ) == ERROR_SUCCESS
      }
  }
  pub fn delete(&self) -> bool {
    unsafe {
      RegDeleteKeyValueW(HKEY_CURRENT_USER, PATH, crate::wide(&self.name).as_ptr()) == ERROR_SUCCESS
    }
  }
}
/// Every saved rule, by name. Both programs count on the same order.
pub fn read() -> Vec<Rule> {
  let mut list = vec![];
  unsafe {
    let mut key = std::ptr::null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, PATH, 0, KEY_READ, &mut key) != ERROR_SUCCESS {
      return list;
    }
    for i in 0.. {
      let mut name = [0u16; 256];
      let (mut len, mut kind, mut value, mut size) = (256, 0, 0u32, 4);
      let code = RegEnumValueW(
        key,
        i,
        name.as_mut_ptr(),
        &mut len,
        std::ptr::null(),
        &mut kind,
        (&mut value as *mut u32).cast(),
        &mut size,
      );
      if code == windows_sys::Win32::Foundation::ERROR_MORE_DATA {
        continue; // not a value this app wrote
      }
      if code != ERROR_SUCCESS {
        break;
      }
      if kind == REG_DWORD {
        let name = String::from_utf16_lossy(&name[..len as usize]);
        list.extend(Rule::unpack(&name, value))
      }
    }
    RegCloseKey(key);
  }
  list.sort_by_cached_key(|r| r.name.to_lowercase());
  list
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn choices_survive_packing_and_bad_values_are_refused() {
    for priority in 0..=5 {
      for efficiency in 0..3 {
        for off in [false, true] {
          let rule = Rule {
            priority,
            efficiency,
            off,
            ..Rule::new("a.exe")
          };
          assert_eq!(Rule::unpack("a.exe", rule.pack()), Some(rule));
        }
      }
    }
    for v in [6, 7, 24, 64, u32::MAX] {
      assert_eq!(Rule::unpack("a.exe", v), None);
    }
    for name in ["", "c:\\a.exe", "x/a.exe"] {
      assert_eq!(Rule::unpack(name, 1), None);
    }
  }
  #[test]
  fn a_rule_matches_the_whole_file_name_in_any_case() {
    let rule = Rule::new("Größe.exe");
    let path = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    assert!(rule.matches(&path("C:\\Apps\\GRÖßE.EXE")));
    assert!(rule.matches(&path("größe.exe")));
    assert!(!rule.matches(&path("C:\\Apps\\xgröße.exe")));
    assert!(!rule.matches(&path("C:\\größe.exe\\other.exe")));
    assert!(!rule.matches(&[]));
  }
  #[test]
  fn a_rule_that_changes_nothing_is_not_active() {
    let mut rule = Rule::new("a.exe");
    assert!(!rule.active());
    rule.efficiency = 2;
    assert!(rule.active());
    rule.off = true;
    assert!(!rule.active());
  }
}
