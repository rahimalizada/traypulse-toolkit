// The power plan's screen and sleep timeouts, and the saved copies that put the
// user's own values back. Two features change them: Turn off monitor (the screen,
// for a few seconds) and Keep monitor on (screen and sleep, on battery only).
// Each saves the originals in the registry before its first change and deletes
// them only once they are back, so a saved value always means "still to restore".

use std::mem::{size_of_val, transmute, zeroed};
use std::ptr::null_mut;

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
  LocalFree, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE,
};
use windows_sys::Win32::System::Power::{
  GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex,
  PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex, SetThreadExecutionState,
  ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::{
  RegDeleteKeyValueW, RegFlushKey, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY,
  RRF_RT_REG_BINARY,
};

use crate::{wide, SETTINGS_KEY};

/// How long Keep monitor on leaves the screen on and the PC awake without input.
const KEEP_ON_SECONDS: u32 = 30 * 60;
/// At this battery percentage or below, Keep monitor on ends.
const LOW_BATTERY: u8 = 20;

// "Turn off the screen after" and "Put the PC to sleep after" in the power plan.
const VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const VIDEO_TIMEOUT: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const SLEEP_SUBGROUP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
const SLEEP_TIMEOUT: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);
// The settings Keep monitor on changes, in the order of SavedBattery::timeouts.
const BATTERY_SETTINGS: [(GUID, GUID); 2] = [
  (VIDEO_SUBGROUP, VIDEO_TIMEOUT),
  (SLEEP_SUBGROUP, SLEEP_TIMEOUT),
];

// Turn off monitor's copy: the screen timeouts, plugged in and on battery.
const SAVED_SCREEN_VALUE: &str = "SavedScreenTimeouts";
// Keep monitor on's copy: a SavedBattery.
const SAVED_BATTERY_VALUE: &str = "SavedBatteryTimeouts";
const SAVED_BATTERY_SIZE: usize = 24;

/// A power plan's GUID as bytes, so plans can be compared and saved.
pub type PlanId = [u8; 16];

fn plan_guid(plan: PlanId) -> GUID {
  unsafe { transmute::<PlanId, GUID>(plan) }
}

/// The battery timeouts of one plan, in seconds, as the user had them.
#[derive(Debug, PartialEq)]
struct SavedBattery {
  plan: PlanId,
  timeouts: [u32; 2],
}

impl SavedBattery {
  fn to_bytes(&self) -> [u8; SAVED_BATTERY_SIZE] {
    let mut bytes = [0; SAVED_BATTERY_SIZE];
    bytes[..16].copy_from_slice(&self.plan);
    bytes[16..20].copy_from_slice(&self.timeouts[0].to_le_bytes());
    bytes[20..].copy_from_slice(&self.timeouts[1].to_le_bytes());
    bytes
  }

  fn from_bytes(bytes: &[u8]) -> Option<Self> {
    let bytes: &[u8; SAVED_BATTERY_SIZE] = bytes.try_into().ok()?;
    let seconds = |at: usize| u32::from_le_bytes(std::array::from_fn(|i| bytes[at + i]));
    Some(Self {
      plan: std::array::from_fn(|i| bytes[i]),
      timeouts: [seconds(16), seconds(20)],
    })
  }
}

/// The timeout to use while Keep monitor on is on. A longer one stays, and so
/// does 0, which is "never".
fn kept_on(original: u32) -> u32 {
  if original == 0 {
    0
  } else {
    original.max(KEEP_ON_SECONDS)
  }
}

/// The value to write when Keep monitor on ends. `None` when there is nothing to
/// undo, or when the user changed the setting meanwhile: theirs stays.
fn put_back(original: u32, current: u32) -> Option<u32> {
  let ours = kept_on(original);
  (current == ours && original != ours).then_some(original)
}

/// Where the PC gets its power; `None` is unknown.
#[derive(Clone, Copy)]
pub struct Supply {
  pub has_battery: bool,
  pub plugged_in: Option<bool>,
  pub percent: Option<u8>,
}

impl Supply {
  pub fn read() -> Self {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    Self {
      has_battery: !known || status.BatteryFlag == UNKNOWN || status.BatteryFlag & NO_BATTERY == 0,
      plugged_in: match status.ACLineStatus {
        0 if known => Some(false),
        1 if known => Some(true),
        _ => None,
      },
      percent: (known && status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
    }
  }

  /// Running on a battery too low for Keep monitor on.
  pub fn is_low(&self) -> bool {
    self.plugged_in == Some(false) && self.percent.is_some_and(|percent| percent <= LOW_BATTERY)
  }
}

#[derive(Debug, PartialEq)]
pub enum End {
  Charger,
  LowBattery,
}

/// Why Keep monitor on must end now, if it must. Only plugging in ends it, not
/// being plugged in: it can be turned on at the charger, before unplugging.
pub fn end_reason(was_plugged_in: bool, now: &Supply) -> Option<End> {
  if now.is_low() {
    Some(End::LowBattery)
  } else if now.plugged_in == Some(true) && !was_plugged_in {
    Some(End::Charger)
  } else {
    None
  }
}

/// Restarts Windows' count of time without input, once.
pub fn restart_idle_time() {
  unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
}

/// Raises the active plan's battery timeouts and returns that plan. `None` when
/// Windows refused a step; the user's values are then back in place.
pub fn keep_monitor_on() -> Option<PlanId> {
  // A leftover copy goes back first, so our own value is never saved as the user's.
  if !restore_saved() {
    return None;
  }
  let plan = active_plan()?;
  let saved = SavedBattery {
    plan,
    timeouts: [
      read_battery_timeout(plan, 0).ok()?,
      read_battery_timeout(plan, 1).ok()?,
    ],
  };
  if !save(SAVED_BATTERY_VALUE, &saved.to_bytes()) {
    return None;
  }
  let raised = (0..saved.timeouts.len())
    .all(|setting| write_battery_timeout(plan, setting, kept_on(saved.timeouts[setting])));
  if raised && apply_active_plan() {
    return Some(plan);
  }
  restore_battery_timeouts();
  None
}

/// Puts back everything still saved, and says whether nothing is left to restore.
/// The order matters after a crash that left both copies: Turn off monitor's holds
/// the value Keep monitor on had set, which restore_battery_timeouts must find.
pub fn restore_saved() -> bool {
  restore_screen_timeouts() && restore_battery_timeouts()
}

fn restore_battery_timeouts() -> bool {
  let mut bytes = [0u8; SAVED_BATTERY_SIZE];
  let saved = match read_saved(SAVED_BATTERY_VALUE, &mut bytes) {
    Ok(len) => SavedBattery::from_bytes(&bytes[..len]),
    Err(ERROR_FILE_NOT_FOUND) => return true,
    Err(ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE) => None,
    Err(_) => return false,
  };
  // A damaged copy cannot be restored: drop it.
  let restored = saved.is_none_or(|saved| {
    let written = (0..saved.timeouts.len()).all(|setting| {
      match read_battery_timeout(saved.plan, setting) {
        Ok(current) => put_back(saved.timeouts[setting], current)
          .is_none_or(|original| write_battery_timeout(saved.plan, setting, original)),
        // The plan was deleted, and its settings with it.
        Err(ERROR_FILE_NOT_FOUND) => true,
        Err(_) => false,
      }
    });
    written && apply_active_plan()
  });
  restored && delete_saved(SAVED_BATTERY_VALUE)
}

fn read_battery_timeout(plan: PlanId, setting: usize) -> Result<u32, u32> {
  let (subgroup, timeout) = &BATTERY_SETTINGS[setting];
  let mut seconds = 0;
  match unsafe {
    PowerReadDCValueIndex(
      null_mut(),
      &plan_guid(plan),
      subgroup,
      timeout,
      &mut seconds,
    )
  } {
    ERROR_SUCCESS => Ok(seconds),
    error => Err(error),
  }
}

fn write_battery_timeout(plan: PlanId, setting: usize, seconds: u32) -> bool {
  let (subgroup, timeout) = &BATTERY_SETTINGS[setting];
  unsafe { PowerWriteDCValueIndex(null_mut(), &plan_guid(plan), subgroup, timeout, seconds) == 0 }
}

/// The plan Windows uses now.
pub fn active_plan() -> Option<PlanId> {
  unsafe {
    let mut scheme = null_mut();
    if PowerGetActiveScheme(null_mut(), &mut scheme) != ERROR_SUCCESS {
      return None;
    }
    let plan = scheme.as_ref().map(|guid| transmute::<GUID, PlanId>(*guid));
    LocalFree(scheme.cast());
    plan
  }
}

/// Makes Windows use values just written. It activates the plan that is active
/// already, never the saved one, so it cannot switch the user's plan.
fn apply_active_plan() -> bool {
  active_plan()
    .is_some_and(|plan| unsafe { PowerSetActiveScheme(null_mut(), &plan_guid(plan)) } == 0)
}

/// Sets the active plan's screen timeouts to 1 second, until
/// `restore_screen_timeouts`. False when Windows refused a step.
pub fn shorten_screen_timeouts() -> bool {
  let Some(saved) = read_screen_timeouts() else {
    return false;
  };
  let bytes = saved.map(u32::to_le_bytes).concat();
  save(SAVED_SCREEN_VALUE, &bytes) && write_screen_timeouts([1, 1])
}

/// Puts back the screen timeouts `shorten_screen_timeouts` saved, if any.
pub fn restore_screen_timeouts() -> bool {
  let mut bytes = [0u8; 8];
  match read_saved(SAVED_SCREEN_VALUE, &mut bytes) {
    Ok(8) => {
      let seconds = |at: usize| u32::from_le_bytes(std::array::from_fn(|i| bytes[at + i]));
      write_screen_timeouts([seconds(0), seconds(4)]) && delete_saved(SAVED_SCREEN_VALUE)
    }
    Ok(_) | Err(ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE) => delete_saved(SAVED_SCREEN_VALUE),
    Err(error) => error == ERROR_FILE_NOT_FOUND,
  }
}

/// The active plan's screen timeouts in seconds: plugged in, on battery.
fn read_screen_timeouts() -> Option<[u32; 2]> {
  let plan = plan_guid(active_plan()?);
  let (mut ac, mut dc) = (0, 0);
  let ok = unsafe {
    PowerReadACValueIndex(null_mut(), &plan, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, &mut ac) == 0
      && PowerReadDCValueIndex(null_mut(), &plan, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, &mut dc) == 0
  };
  ok.then_some([ac, dc])
}

fn write_screen_timeouts([ac, dc]: [u32; 2]) -> bool {
  let Some(plan) = active_plan().map(plan_guid) else {
    return false;
  };
  let written = unsafe {
    PowerWriteACValueIndex(null_mut(), &plan, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, ac) == 0
      && PowerWriteDCValueIndex(null_mut(), &plan, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, dc) == 0
  };
  written && apply_active_plan()
}

fn save(value: &str, bytes: &[u8]) -> bool {
  unsafe {
    let saved = RegSetKeyValueW(
      HKEY_CURRENT_USER,
      wide(SETTINGS_KEY).as_ptr(),
      wide(value).as_ptr(),
      REG_BINARY,
      bytes.as_ptr().cast(),
      size_of_val(bytes) as u32,
    ) == ERROR_SUCCESS;
    // Windows writes the registry to disk later: without this, a power cut could
    // keep the changed plan and lose the copy.
    RegFlushKey(HKEY_CURRENT_USER);
    saved
  }
}

/// Reads a saved copy into `bytes`; returns its length, or the Windows error.
fn read_saved(value: &str, bytes: &mut [u8]) -> Result<usize, u32> {
  let mut len = size_of_val(bytes) as u32;
  let status = unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      wide(SETTINGS_KEY).as_ptr(),
      wide(value).as_ptr(),
      RRF_RT_REG_BINARY,
      null_mut(),
      bytes.as_mut_ptr().cast(),
      &mut len,
    )
  };
  match status {
    ERROR_SUCCESS => Ok(len as usize),
    error => Err(error),
  }
}

fn delete_saved(value: &str) -> bool {
  unsafe {
    RegDeleteKeyValueW(
      HKEY_CURRENT_USER,
      wide(SETTINGS_KEY).as_ptr(),
      wide(value).as_ptr(),
    ) == ERROR_SUCCESS
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const MINUTE: u32 = 60;
  const NEVER: u32 = 0;

  fn on_battery(percent: u8) -> Supply {
    Supply {
      has_battery: true,
      plugged_in: Some(false),
      percent: Some(percent),
    }
  }

  fn on_charger(percent: u8) -> Supply {
    Supply {
      plugged_in: Some(true),
      ..on_battery(percent)
    }
  }

  #[test]
  fn a_battery_timeout_of_3_minutes_becomes_30_minutes() {
    assert_eq!(kept_on(3 * MINUTE), 30 * MINUTE);
  }

  #[test]
  fn a_battery_timeout_of_60_minutes_stays_60_minutes() {
    assert_eq!(kept_on(60 * MINUTE), 60 * MINUTE);
  }

  #[test]
  fn a_battery_timeout_of_never_stays_never() {
    assert_eq!(kept_on(NEVER), NEVER);
  }

  #[test]
  fn a_timeout_still_at_our_30_minutes_goes_back_to_the_original() {
    assert_eq!(put_back(3 * MINUTE, 30 * MINUTE), Some(3 * MINUTE));
  }

  #[test]
  fn a_timeout_the_user_changed_meanwhile_stays() {
    assert_eq!(put_back(3 * MINUTE, 10 * MINUTE), None);
  }

  #[test]
  fn a_timeout_we_never_changed_is_not_written() {
    assert_eq!(put_back(60 * MINUTE, 60 * MINUTE), None);
    assert_eq!(put_back(NEVER, NEVER), None);
  }

  #[test]
  fn saved_plan_and_timeouts_read_back_the_same() {
    let saved = SavedBattery {
      plan: std::array::from_fn(|i| i as u8),
      timeouts: [180, 900],
    };
    assert_eq!(SavedBattery::from_bytes(&saved.to_bytes()), Some(saved));
  }

  #[test]
  fn saved_bytes_keep_their_layout_so_a_later_version_can_restore_them() {
    let saved = SavedBattery {
      plan: [7; 16],
      timeouts: [180, 900],
    };
    let mut bytes = [7; SAVED_BATTERY_SIZE];
    bytes[16..].copy_from_slice(&[180, 0, 0, 0, 132, 3, 0, 0]); // screen, then sleep
    assert_eq!(saved.to_bytes(), bytes);
  }

  #[test]
  fn a_saved_value_of_the_wrong_size_is_refused() {
    assert_eq!(SavedBattery::from_bytes(&[0; 23]), None);
    assert_eq!(SavedBattery::from_bytes(&[0; 25]), None);
  }

  #[test]
  fn plugging_in_ends_it() {
    assert_eq!(end_reason(false, &on_charger(50)), Some(End::Charger));
  }

  #[test]
  fn being_plugged_in_since_it_was_turned_on_does_not_end_it() {
    assert_eq!(end_reason(true, &on_charger(50)), None);
  }

  #[test]
  fn on_battery_21_percent_keeps_it_on_and_20_percent_ends_it() {
    assert_eq!(end_reason(false, &on_battery(21)), None);
    assert_eq!(end_reason(false, &on_battery(20)), Some(End::LowBattery));
    // Unplugged at a low level after it was turned on at the charger.
    assert_eq!(end_reason(true, &on_battery(20)), Some(End::LowBattery));
  }

  #[test]
  fn at_10_percent_while_plugged_in_it_stays_on() {
    assert_eq!(end_reason(true, &on_charger(10)), None);
  }

  #[test]
  fn an_unknown_battery_level_or_power_source_does_not_end_it() {
    let unknown_level = Supply {
      percent: None,
      ..on_battery(0)
    };
    let unknown_source = Supply {
      plugged_in: None,
      ..on_battery(10)
    };
    assert_eq!(end_reason(false, &unknown_level), None);
    assert_eq!(end_reason(false, &unknown_source), None);
  }
}
