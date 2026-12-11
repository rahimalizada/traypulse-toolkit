// Turn off monitor: a dim overlay over every display counts down, then turns
// them all off. Enter skips the wait, Esc cancels. Moving the mouse or pressing
// a key turns the displays back on.
// It runs in its own process (traypulse-toolkit.exe --turn-off-monitor): the
// system components its window loads stay until the process ends, so the tray
// app's process never loads them.

use std::cell::Cell;
use std::mem::{size_of, size_of_val, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{LocalFree, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
  BeginPaint, CreateFontIndirectW, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW,
  GetStockObject, InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor,
  BLACK_BRUSH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, HFONT, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
  PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
  PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme,
  PowerWriteACValueIndex, PowerWriteDCValueIndex, RegisterPowerSettingNotification,
  POWERBROADCAST_SETTING,
};
use windows_sys::Win32::System::Registry::{
  RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY,
  RRF_RT_REG_BINARY,
};
use windows_sys::Win32::UI::HiDpi::{
  GetDpiForMonitor, SetProcessDpiAwarenessContext, SystemParametersInfoForDpi,
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const DEFAULT_SECONDS: u32 = 10;
const TICK_TIMER: usize = 1;
const OFF_TIMER: usize = 2;
// Lets the key that chose "turn off now" finish first: input that arrives
// after the displays go off turns them straight back on.
const OFF_DELAY_MS: u32 = 500;
// Gives up when the displays stay on, for example while a video plays.
const GIVE_UP_TIMER: usize = 3;
const GIVE_UP_MS: u32 = 5000;
// "Turn off the screen after" in the power plan, and the displays' on/off state.
const VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const VIDEO_TIMEOUT: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
// The user's screen timeouts while ours is set, so a crash cannot lose them.
const SAVED_TIMEOUTS_VALUE: &str = "SavedScreenTimeouts";
// How opaque the black overlay is, out of 255.
const OVERLAY_ALPHA: u8 = 217;
// Text sizes and bands in pixels at 96 DPI, scaled for the cursor's monitor.
const NUMBER_SIZE: i32 = 120;
const LABEL_SIZE: i32 = 24;
const HINT_SIZE: i32 = 16;
// Text colours as 0x00BBGGRR.
const NUMBER_COLOR: u32 = 0x00E8EFF1;
const LABEL_COLOR: u32 = 0x00C7D1D3;
const HINT_COLOR: u32 = 0x00A9B2B4;

thread_local! {
  static SECONDS_LEFT: Cell<u32> = const { Cell::new(DEFAULT_SECONDS) };
  // Where the text goes, in client coordinates: the cursor's monitor.
  static TEXT_AREA: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
  static DPI: Cell<u32> = const { Cell::new(96) };
  static FONTS: Cell<[HFONT; 3]> = const { Cell::new([null_mut(); 3]) };
}

fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain(Some(0)).collect()
}

fn scale(value: i32, dpi: u32) -> i32 {
  value * dpi as i32 / 96
}

/// Shows the overlay and runs it until it closes.
pub fn run(seconds: u32) {
  SECONDS_LEFT.set(seconds);
  restore_screen_timeouts();

  unsafe {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = GetModuleHandleW(null());
    let class = wide("TrayPulseTurnOffMonitor");
    let window_class = WNDCLASSW {
      lpfnWndProc: Some(window_proc),
      hInstance: instance,
      hIcon: LoadIconW(instance, 1 as _),
      hCursor: LoadCursorW(null_mut(), IDC_ARROW),
      hbrBackground: GetStockObject(BLACK_BRUSH),
      lpszClassName: class.as_ptr(),
      ..zeroed()
    };
    RegisterClassW(&window_class);

    // One window over all displays, since all of them turn off.
    let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    place_text(left, top);
    create_fonts();

    let title = wide("Turn off monitor");
    let hwnd = CreateWindowExW(
      WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
      class.as_ptr(),
      title.as_ptr(),
      WS_POPUP,
      left,
      top,
      width,
      height,
      null_mut(),
      null_mut(),
      instance,
      null(),
    );
    SetLayeredWindowAttributes(hwnd, 0, OVERLAY_ALPHA, LWA_ALPHA);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetTimer(hwnd, TICK_TIMER, 1000, None);

    let mut message: MSG = zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
      TranslateMessage(&message);
      DispatchMessageW(&message);
    }
  }
}

/// Puts the text on the monitor under the cursor and keeps that monitor's DPI.
/// `left` and `top` are the overlay's screen position.
unsafe fn place_text(left: i32, top: i32) {
  let mut cursor = POINT { x: 0, y: 0 };
  GetCursorPos(&mut cursor);
  let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
  let mut info = MONITORINFO {
    cbSize: size_of::<MONITORINFO>() as u32,
    ..zeroed()
  };
  GetMonitorInfoW(monitor, &mut info);
  let area = info.rcMonitor;
  TEXT_AREA.set(RECT {
    left: area.left - left,
    top: area.top - top,
    right: area.right - left,
    bottom: area.bottom - top,
  });
  let (mut dpi, mut unused) = (96, 0);
  GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
  DPI.set(dpi);
}

/// The system message font at the text's DPI, in the three sizes.
unsafe fn create_fonts() {
  let dpi = DPI.get();
  let mut metrics = NONCLIENTMETRICSW {
    cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
    ..zeroed()
  };
  SystemParametersInfoForDpi(
    SPI_GETNONCLIENTMETRICS,
    metrics.cbSize,
    (&raw mut metrics).cast(),
    0,
    dpi,
  );
  let mut font = metrics.lfMessageFont;
  FONTS.set([NUMBER_SIZE, LABEL_SIZE, HINT_SIZE].map(|size| {
    font.lfHeight = -scale(size, dpi);
    CreateFontIndirectW(&font)
  }));
}

unsafe fn paint(hwnd: HWND) {
  let mut paint: PAINTSTRUCT = zeroed();
  let dc = BeginPaint(hwnd, &mut paint);
  FillRect(dc, &paint.rcPaint, GetStockObject(BLACK_BRUSH));
  SetBkMode(dc, TRANSPARENT as _);

  let area = TEXT_AREA.get();
  let s = |value| scale(value, DPI.get());
  let middle = (area.top + area.bottom) / 2;
  let [number_font, label_font, hint_font] = FONTS.get();
  let seconds = SECONDS_LEFT.get().to_string();
  // Each line: text, font, colour, band top and bottom from the middle.
  let lines = [
    (seconds.as_str(), number_font, NUMBER_COLOR, -80, 50),
    ("Turning off the monitor", label_font, LABEL_COLOR, 56, 88),
    (
      "Esc cancels · Enter turns off now",
      hint_font,
      HINT_COLOR,
      104,
      128,
    ),
  ];
  for (text, font, color, top, bottom) in lines {
    let mut band = RECT {
      left: area.left,
      top: middle + s(top),
      right: area.right,
      bottom: middle + s(bottom),
    };
    let text: Vec<u16> = text.encode_utf16().collect();
    SelectObject(dc, font);
    SetTextColor(dc, color);
    DrawTextW(
      dc,
      text.as_ptr(),
      text.len() as i32,
      &mut band,
      DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
  }
  EndPaint(hwnd, &paint);
}

/// Hides the overlay, then turns the displays off once the input has settled.
unsafe fn turn_off(hwnd: HWND) {
  KillTimer(hwnd, TICK_TIMER);
  ShowWindow(hwnd, SW_HIDE);
  SetTimer(hwnd, OFF_TIMER, OFF_DELAY_MS, None);
}

/// Lets Windows turn the displays off through the power plan's screen timeout,
/// set to 1 second until they are off. SC_MONITORPOWER is quicker, but Modern
/// Standby laptops treat it like the power button and go to sleep; displays
/// turned off by the timeout leave the system running.
unsafe fn start_screen_off(hwnd: HWND) {
  let Some(saved) = read_screen_timeouts() else {
    DestroyWindow(hwnd);
    return;
  };
  RegSetKeyValueW(
    HKEY_CURRENT_USER,
    wide(crate::SETTINGS_KEY).as_ptr(),
    wide(SAVED_TIMEOUTS_VALUE).as_ptr(),
    REG_BINARY,
    saved.as_ptr().cast(),
    size_of_val(&saved) as u32,
  );
  // Windows drops the registration when the process ends.
  RegisterPowerSettingNotification(hwnd, &DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
  write_screen_timeouts([1, 1]);
  SetTimer(hwnd, GIVE_UP_TIMER, GIVE_UP_MS, None);
}

/// Puts back the screen timeouts start_screen_off saved, if any. Also runs at
/// start, in case a run ended before it could.
pub fn restore_screen_timeouts() {
  let key = wide(crate::SETTINGS_KEY);
  let value = wide(SAVED_TIMEOUTS_VALUE);
  let mut saved = [0u32; 2];
  let mut len = size_of_val(&saved) as u32;
  unsafe {
    let status = RegGetValueW(
      HKEY_CURRENT_USER,
      key.as_ptr(),
      value.as_ptr(),
      RRF_RT_REG_BINARY,
      null_mut(),
      saved.as_mut_ptr().cast(),
      &mut len,
    );
    if status == 0 && len == size_of_val(&saved) as u32 {
      write_screen_timeouts(saved);
      RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
    }
  }
}

/// Runs `action` with the active power plan's GUID.
unsafe fn with_active_scheme<T>(action: impl FnOnce(*const GUID) -> T) -> Option<T> {
  let mut scheme = null_mut();
  if PowerGetActiveScheme(null_mut(), &mut scheme) != 0 {
    return None;
  }
  let result = action(scheme);
  LocalFree(scheme.cast());
  Some(result)
}

/// The active plan's screen timeouts in seconds: plugged in, on battery.
unsafe fn read_screen_timeouts() -> Option<[u32; 2]> {
  with_active_scheme(|scheme| {
    let (mut ac, mut dc) = (0, 0);
    let ok = PowerReadACValueIndex(null_mut(), scheme, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, &mut ac)
      == 0
      && PowerReadDCValueIndex(null_mut(), scheme, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, &mut dc) == 0;
    ok.then_some([ac, dc])
  })
  .flatten()
}

unsafe fn write_screen_timeouts([ac, dc]: [u32; 2]) {
  with_active_scheme(|scheme| {
    PowerWriteACValueIndex(null_mut(), scheme, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, ac);
    PowerWriteDCValueIndex(null_mut(), scheme, &VIDEO_SUBGROUP, &VIDEO_TIMEOUT, dc);
    // Applies the new values.
    PowerSetActiveScheme(null_mut(), scheme);
  });
}

unsafe extern "system" fn window_proc(
  hwnd: HWND,
  message: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match message {
    WM_KEYDOWN if wparam == VK_ESCAPE as WPARAM => {
      DestroyWindow(hwnd);
      0
    }
    WM_KEYDOWN if wparam == VK_RETURN as WPARAM => {
      turn_off(hwnd);
      0
    }
    WM_TIMER if wparam == TICK_TIMER => {
      let left = SECONDS_LEFT.get().saturating_sub(1);
      SECONDS_LEFT.set(left);
      if left == 0 {
        turn_off(hwnd);
      } else {
        InvalidateRect(hwnd, null(), 0);
      }
      0
    }
    WM_TIMER if wparam == OFF_TIMER => {
      KillTimer(hwnd, OFF_TIMER);
      start_screen_off(hwnd);
      0
    }
    // Registering sends the current state first: wait for 0, off.
    WM_POWERBROADCAST if wparam == PBT_POWERSETTINGCHANGE as WPARAM => {
      let setting = &*(lparam as *const POWERBROADCAST_SETTING);
      if setting.Data[0] == 0 {
        DestroyWindow(hwnd);
      }
      1
    }
    WM_TIMER if wparam == GIVE_UP_TIMER => {
      DestroyWindow(hwnd);
      0
    }
    WM_PAINT => {
      paint(hwnd);
      0
    }
    // WM_PAINT fills the background itself, so the number does not flicker.
    WM_ERASEBKGND => 1,
    WM_DESTROY => {
      restore_screen_timeouts();
      for font in FONTS.replace([null_mut(); 3]) {
        DeleteObject(font);
      }
      PostQuitMessage(0);
      0
    }
    _ => DefWindowProcW(hwnd, message, wparam, lparam),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn scale_sizes_pixels_for_the_monitor_dpi() {
    assert_eq!(scale(120, 96), 120);
    assert_eq!(scale(120, 144), 180);
    assert_eq!(scale(16, 120), 20);
  }
}
