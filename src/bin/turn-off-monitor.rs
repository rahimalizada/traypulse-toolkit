// Turn off monitor: a dim overlay over every display counts down, then turns
// them all off. Enter skips the wait, Esc cancels. Moving the mouse or pressing
// a key turns the displays back on.
// Usage: turn-off-monitor.exe [seconds], 10 by default.
// A separate exe, so the tray app keeps none of this window code in memory.
#![windows_subsystem = "windows"]

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
  BeginPaint, CreateFontIndirectW, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW,
  GetStockObject, InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor,
  BLACK_BRUSH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, HFONT, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
  PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
  GetDpiForMonitor, SetProcessDpiAwarenessContext, SystemParametersInfoForDpi,
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const DEFAULT_SECONDS: u32 = 10;
const TICK_TIMER: usize = 1;
const OFF_TIMER: usize = 2;
// Lets the key that chose "turn off now" finish first: input that arrives
// after the displays go off turns them straight back on.
const OFF_DELAY_MS: u32 = 500;
const SC_MONITORPOWER: usize = 0xF170;
const MONITOR_OFF: LPARAM = 2;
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

fn main() {
  let seconds = std::env::args()
    .nth(1)
    .and_then(|arg| arg.parse().ok())
    .filter(|&seconds| seconds > 0)
    .unwrap_or(DEFAULT_SECONDS);
  SECONDS_LEFT.set(seconds);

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
      // PostMessage, not SendMessage: a hung window must not stall the exit.
      PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER, MONITOR_OFF);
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
      for font in FONTS.replace([null_mut(); 3]) {
        DeleteObject(font);
      }
      PostQuitMessage(0);
      0
    }
    _ => DefWindowProcW(hwnd, message, wparam, lparam),
  }
}
