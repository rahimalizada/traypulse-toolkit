// TrayPulse Toolkit: two tray icons, memory and CPU, each a bar filled to the current
// usage and coloured by its level. Hovering an icon shows the percentage.
// Right-click → choose which core types the CPU icon counts, keep the monitor on
// (a third icon and a badge show it), turn off the monitor (in a second, short-lived process),
// or Quit.
// Plain Win32 calls only, so the binary stays small and idle cost stays near zero.
#![windows_subsystem = "windows"]
// The preview build replaces main, which leaves the tray loop unused.
#![cfg_attr(feature = "preview", allow(dead_code, unused_imports))]

mod overlay;
mod power;
#[cfg(feature = "preview")]
mod preview;

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Wdk::System::SystemInformation::{
  NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::{
  CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, FILETIME, HWND, LPARAM,
  LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
  CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DeleteDC, DeleteObject, DrawTextW,
  GdiFlush, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY,
  BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, DT_CALCRECT, DT_SINGLELINE,
  DT_VCENTER, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
  RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
};
use windows_sys::Win32::System::Registry::{
  RegCloseKey, RegEnumKeyW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY_CURRENT_USER,
  KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD,
  RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::SystemInformation::{
  GetSystemCpuSetInformation, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_CPU_SET_INFORMATION,
};
use windows_sys::Win32::System::Threading::{
  CreateMutexW, CreateProcessW, GetSystemTimes, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
use windows_sys::Win32::UI::HiDpi::{
  GetDpiForWindow, SetThreadDpiAwarenessContext, SystemParametersInfoForDpi,
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
  RegisterHotKey, TrackMouseEvent, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
  TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
  ShellExecuteW, Shell_NotifyIconW, NIF_GUID, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD,
  NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Fixed icon identities, so Windows treats each icon as the same one across
// restarts and keeps the order the user set by dragging. Windows ties a GUID to
// the exe path it was first used from: a moved exe needs new GUIDs.
const MEM_GUID: GUID = GUID::from_u128(0xdf24b351_e721_4e74_8f33_41f1a549000c);
const CPU_GUID: GUID = GUID::from_u128(0x5ab7fc9d_67d1_4694_8694_cc4c06926d7c);
const KEEP_ON_GUID: GUID = GUID::from_u128(0xf5568441_f32f_4f58_80ac_07e53768384f);
// The window class; the installer and Turn off monitor find the tray app by it.
const TRAY_CLASS: &str = "TrayPulseToolkit";
const WM_TRAY: u32 = WM_APP + 1;
// Clicks on the Keep monitor on icon.
const WM_KEEP_ON_TRAY: u32 = WM_APP + 2;
// Turn off monitor asks to end Keep monitor on; the answer is 1 once nothing is
// left to restore.
const WM_END_KEEP_ON: u32 = WM_APP + 3;
const TIMER_ID: usize = 1;
const REFRESH_MS: u32 = 250;
const QUIT_CMD: usize = 1;
const CORES_CMD: usize = 2; // plus the index in CORE_LABELS
const TURN_OFF_CMD: usize = 100;
const KEEP_ON_CMD: usize = 101;
const TURN_OFF_FLAG: &str = "--turn-off-monitor";
// Puts back any saved power settings and exits: for the uninstaller.
const RESTORE_FLAG: &str = "--restore-settings";
// Ctrl+Alt+Shift+M starts Turn off monitor from anywhere.
const TURN_OFF_HOTKEY: i32 = 1;
const CORE_LABELS: [&str; 3] = [
  "Performance cores",
  "Efficiency cores",
  "Low-power efficiency cores",
];
// What can end Keep monitor on: the charger, the battery level, the power plan.
const POWER_EVENTS: [GUID; 3] = [
  GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548), // GUID_ACDC_POWER_SOURCE
  GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1), // GUID_BATTERY_PERCENTAGE_REMAINING
  GUID::from_u128(0x31f9f286_5084_42fe_b720_2b0264993763), // GUID_ACTIVE_POWERSCHEME
];
// The user's choice, in HKEY_CURRENT_USER: bit i set leaves core type i out.
const SETTINGS_KEY: &str = "Software\\TrayPulse Toolkit";
const HIDDEN_CORES_VALUE: &str = "HiddenCores";
const VERSION: &str = env!("CARGO_PKG_VERSION");
// Colours as BGRA, from calm to busy.
const TEAL: [u8; 4] = [154, 166, 38, 255];
const GREEN: [u8; 4] = [71, 160, 67, 255];
const LIME: [u8; 4] = [51, 202, 192, 255];
const YELLOW: [u8; 4] = [53, 216, 253, 255];
const AMBER: [u8; 4] = [0, 179, 255, 255];
const ORANGE: [u8; 4] = [30, 81, 244, 255];
const RED: [u8; 4] = [53, 57, 229, 255];
const DARK_RED: [u8; 4] = [0, 0, 139, 255];
// An icon takes the colour of the first level its percentage is below.
// Both icons share one table, so a colour means the same percentage on each.
const LEVELS: &[(u32, [u8; 4])] = &[
  (25, TEAL),
  (50, GREEN),
  (60, LIME),
  (70, YELLOW),
  (80, AMBER),
  (90, ORANGE),
  (97, RED),
  (u32::MAX, DARK_RED),
];
// Below this percentage both icons stretch their fill, so low values stay visible.
const STRETCH_BELOW: f32 = 25.0;
// Keep monitor on's icon: on or off, so not one of the level colours.
const BLUE: [u8; 4] = [246, 130, 59, 255];
// `IsPromoted` of a tray icon that stays on the taskbar.
static ALWAYS_SHOW: u32 = 1;
// Keep monitor on's badge: sizes in pixels at 96 DPI, scaled for the main display.
const BADGE_SIZE: i32 = 34;
const BADGE_MARGIN: i32 = 12;
const BADGE_CUP_SIZE: i32 = 18;
const BADGE_TEXT_SIZE: i32 = 12;
const BADGE_COLOR: [u8; 4] = [65, 68, 68, 255];
const BADGE_TEXT_COLOR: u32 = 0x00E8EFF1; // 0x00BBGGRR
                                          // How opaque the badge is, out of 255. Dim at rest: it can stay for hours, and a
                                          // fixed bright spot wears an OLED display.
const BADGE_ALPHA: u8 = 150;
// In windows-sys this one constant needs the whole Win32_UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const BORDER: [u8; 4] = [200, 200, 200, 255];
const EMPTY: [u8; 4] = [40, 40, 40, 255];

thread_local! {
  static PREV_IDLE: Cell<u64> = const { Cell::new(0) };
  static PREV_TOTAL: Cell<u64> = const { Cell::new(0) };
  static CORE_TYPES: Cell<[CoreType; 3]> = const { Cell::new([CoreType { mask: 0, cores: 0 }; 3]) };
  static HIDDEN_CORES: Cell<u32> = const { Cell::new(0) };
  static SHOWN_CPU: Cell<u32> = const { Cell::new(u32::MAX) };
  static SHOWN_MEM: Cell<u32> = const { Cell::new(u32::MAX) };
  static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
  // False when another app holds the shortcut: the menu then leaves it out.
  static HAS_HOTKEY: Cell<bool> = const { Cell::new(false) };
  static KEEP_ON: Cell<Option<KeepOn>> = const { Cell::new(None) };
  static BADGE: Cell<HWND> = const { Cell::new(null_mut()) };
  static BADGE_HOVERED: Cell<bool> = const { Cell::new(false) };
  static POWER_NOTIFICATIONS: Cell<[HPOWERNOTIFY; 3]> = const { Cell::new([0; 3]) };
}

/// Keep monitor on while it is on.
#[derive(Clone, Copy)]
struct KeepOn {
  plan: power::PlanId,
  plugged_in: bool,
}

fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain(Some(0)).collect()
}

fn ticks(time: FILETIME) -> u64 {
  (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// The cores of one type; `mask` has a bit per logical processor.
#[derive(Clone, Copy)]
struct CoreType {
  mask: u64,
  cores: u32,
}

/// Finds the cores of each type, in `CORE_LABELS` order. Windows gives both kinds
/// of efficiency core the same class; the low-power ones sit apart from the
/// performance cores' last-level cache.
fn core_types() -> [CoreType; 3] {
  let mut types = [CoreType { mask: 0, cores: 0 }; 3];
  let mut len = 0;
  unsafe { GetSystemCpuSetInformation(null_mut(), 0, &mut len, null_mut(), 0) };
  let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
  let start = buffer.as_mut_ptr().cast::<u8>();
  if unsafe { GetSystemCpuSetInformation(start.cast(), len, &mut len, null_mut(), 0) } == 0 {
    return types;
  }
  let mut cpus = Vec::new();
  let mut offset = 0;
  while offset < len as usize {
    let info = unsafe { &*start.add(offset).cast::<SYSTEM_CPU_SET_INFORMATION>() };
    cpus.push(unsafe { info.Anonymous.CpuSet });
    offset += info.Size as usize;
  }
  // Per-core times cover one processor group only; no mixed-core CPU has more.
  if cpus.iter().any(|cpu| cpu.Group != 0) {
    return types;
  }
  let top = cpus.iter().map(|cpu| cpu.EfficiencyClass).max();
  let is_top = |class: u8| Some(class) == top;
  for cpu in &cpus {
    let near_top = cpus.iter().any(|other| {
      is_top(other.EfficiencyClass) && other.LastLevelCacheIndex == cpu.LastLevelCacheIndex
    });
    let index = match (is_top(cpu.EfficiencyClass), near_top) {
      (true, _) => 0,
      (false, true) => 1,
      (false, false) => 2,
    };
    types[index].mask |= 1 << cpu.LogicalProcessorIndex;
    // A core's index is that of its first logical processor.
    types[index].cores += u32::from(cpu.CoreIndex == cpu.LogicalProcessorIndex);
  }
  // With one kind of efficiency core there is nothing to tell apart.
  if types[1].mask == 0 {
    types.swap(1, 2);
  }
  types
}

/// Logical processors of the core types whose bit is not set in `hidden`.
fn counted_mask(hidden: u32) -> u64 {
  let types = CORE_TYPES.get();
  (0..types.len())
    .filter(|i| hidden & (1 << i) == 0)
    .fold(0, |mask, i| mask | types[i].mask)
}

/// Reads the CPU's core types and the saved choice of which to count.
fn load_cores() {
  CORE_TYPES.set(core_types());
  let mut hidden = 0u32;
  let mut len = size_of::<u32>() as u32;
  let status = unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      wide(SETTINGS_KEY).as_ptr(),
      wide(HIDDEN_CORES_VALUE).as_ptr(),
      RRF_RT_REG_DWORD,
      null_mut(),
      (&raw mut hidden).cast(),
      &mut len,
    )
  };
  // A choice saved on another CPU can leave nothing to count: ignore it.
  if status == 0 && counted_mask(hidden) != 0 {
    HIDDEN_CORES.set(hidden);
  }
}

/// Counts or leaves out one core type, and saves the choice.
fn toggle_cores(index: usize) {
  let hidden = HIDDEN_CORES.get() ^ (1 << index);
  HIDDEN_CORES.set(hidden);
  unsafe {
    RegSetKeyValueW(
      HKEY_CURRENT_USER,
      wide(SETTINGS_KEY).as_ptr(),
      wide(HIDDEN_CORES_VALUE).as_ptr(),
      REG_DWORD,
      (&raw const hidden).cast(),
      size_of::<u32>() as u32,
    );
  }
  cpu_percent(); // new baseline: the old one summed other cores
}

/// Idle and total time of the counted cores since boot.
fn cpu_times() -> (u64, u64) {
  let mask = counted_mask(HIDDEN_CORES.get());
  if mask == counted_mask(0) {
    let (mut idle, mut kernel, mut user) = unsafe { (zeroed(), zeroed(), zeroed()) };
    unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    // kernel time includes idle time
    return (ticks(idle), ticks(kernel) + ticks(user));
  }
  let mut cores: [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION; 64] = unsafe { zeroed() };
  unsafe {
    NtQuerySystemInformation(
      SystemProcessorPerformanceInformation,
      cores.as_mut_ptr().cast(),
      size_of_val(&cores) as u32,
      null_mut(),
    );
  }
  let (mut idle, mut total) = (0, 0);
  for (i, core) in cores.iter().enumerate() {
    if mask & (1 << i) != 0 {
      idle += core.IdleTime as u64;
      total += (core.KernelTime + core.UserTime) as u64;
    }
  }
  (idle, total)
}

/// Busy share of the counted cores since the previous call, 0–100.
fn cpu_percent() -> u32 {
  let (idle, total) = cpu_times();
  let idle_delta = idle.saturating_sub(PREV_IDLE.replace(idle));
  let total_delta = total.saturating_sub(PREV_TOTAL.replace(total));
  if total_delta == 0 {
    return 0;
  }
  (total_delta.saturating_sub(idle_delta) * 100 / total_delta) as u32
}

fn mem_percent() -> u32 {
  let mut status: MEMORYSTATUSEX = unsafe { zeroed() };
  status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
  unsafe { GlobalMemoryStatusEx(&mut status) };
  status.dwMemoryLoad
}

fn level_color(percent: u32, levels: &[(u32, [u8; 4])]) -> [u8; 4] {
  levels
    .iter()
    .find(|(below, _)| percent < *below)
    .map_or(DARK_RED, |level| level.1)
}

type Levels = [(u32, [u8; 4])];

/// Square tray icon size in pixels for the current display scale.
fn tray_size() -> usize {
  match unsafe { GetSystemMetrics(SM_CXSMICON) } {
    s if s > 2 => s as usize,
    _ => 16,
  }
}

/// Builds an icon from a pixel function; `None` is a transparent pixel.
fn make_icon(size: usize, pixel: impl Fn(usize, usize) -> Option<[u8; 4]>) -> HICON {
  let stride = size.div_ceil(16) * 2; // AND-mask rows are padded to 16 bits
  let mut pixels = Vec::with_capacity(size * size * 4);
  let mut mask = vec![0u8; stride * size];
  for y in 0..size {
    for x in 0..size {
      match pixel(x, y) {
        Some(color) => pixels.extend_from_slice(&color),
        None => {
          pixels.extend_from_slice(&[0, 0, 0, 0]);
          mask[y * stride + x / 8] |= 0x80 >> (x % 8);
        }
      }
    }
  }
  unsafe {
    CreateIcon(
      GetModuleHandleW(null()),
      size as i32,
      size as i32,
      1,
      32,
      mask.as_ptr(),
      pixels.as_ptr(),
    )
  }
}

/// The share of an icon to fill, 0.0–1.0. True from `STRETCH_BELOW` up. Below
/// it, a log curve spreads 0–25% over the same quarter of the icon, so 1% and 5%
/// look different, and meets the true scale at 25%.
fn fill_share(percent: u32) -> f32 {
  let p = percent.min(100) as f32;
  let shown = if p >= STRETCH_BELOW {
    p
  } else {
    STRETCH_BELOW * (1.0 + p).ln() / (1.0 + STRETCH_BELOW).ln()
  };
  shown / 100.0
}

/// An outlined bar filled from the bottom to `fill_share`, coloured by its level;
/// the unfilled part is transparent. A partly covered top row gets partial
/// alpha, so steps smaller than a pixel still show.
fn bar_icon(percent: u32, levels: &Levels) -> HICON {
  let size = tray_size();
  let filled = (size - 2) as f32 * fill_share(percent);
  let color = level_color(percent, levels);
  make_icon(size, |x, y| {
    if x == 0 || y == 0 || x == size - 1 || y == size - 1 {
      return Some(BORDER);
    }
    let row_from_bottom = (size - 2 - y) as f32;
    let coverage = (filled - row_from_bottom).clamp(0.0, 1.0);
    let alpha = (coverage * 255.0).round() as u8;
    (alpha > 0).then_some([color[0], color[1], color[2], alpha])
  })
}

/// A pie: a circle filled clockwise from 12 o'clock to `fill_share`, coloured by its level.
/// No outline.
fn pie_icon(percent: u32, levels: &Levels) -> HICON {
  let size = tray_size();
  let center = (size as f32 - 1.0) / 2.0;
  let radius = size as f32 / 2.0;
  let filled_angle = fill_share(percent) * std::f32::consts::TAU;
  let color = level_color(percent, levels);
  let sample = |px: f32, py: f32| -> Option<[u8; 4]> {
    let (dx, dy) = (px - center, py - center);
    let distance = (dx * dx + dy * dy).sqrt();
    if distance > radius {
      None
    } else if dx.atan2(-dy).rem_euclid(std::f32::consts::TAU) < filled_angle {
      Some(color)
    } else {
      Some(EMPTY)
    }
  };
  smooth_icon(size, sample)
}

/// A coffee cup seen from the side, for Keep monitor on.
fn cup_icon() -> HICON {
  let size = tray_size();
  smooth_icon(size, |px, py| {
    // The cup is drawn on a 16×16 grid, whatever the icon size.
    let unit = 16.0 / size as f32;
    in_cup((px + 0.5) * unit, (py + 0.5) * unit).then_some(BLUE)
  })
}

/// Whether a point of the 16×16 grid is part of the cup.
fn in_cup(x: f32, y: f32) -> bool {
  // The sides are straight, then round into the bottom.
  let inset = ((y - 10.0).max(0.0) / 4.0).powi(2) * 3.0;
  let body = (3.0..14.0).contains(&y) && (1.0 + inset..11.5 - inset).contains(&x);
  let from_handle = ((x - 11.5).powi(2) + (y - 7.0).powi(2)).sqrt();
  let handle = x >= 11.5 && (2.0..3.8).contains(&from_handle);
  body || handle
}

/// Builds an icon with smooth edges from a colour at each point.
fn smooth_icon(size: usize, sample: impl Fn(f32, f32) -> Option<[u8; 4]>) -> HICON {
  make_icon(size, |x, y| smooth_pixel(x as f32, y as f32, &sample))
}

/// A pixel that averages a 4×4 grid of samples; its alpha is the share inside.
fn smooth_pixel(x: f32, y: f32, sample: impl Fn(f32, f32) -> Option<[u8; 4]>) -> Option<[u8; 4]> {
  const GRID: usize = 4;
  let (mut sum, mut inside) = ([0u32; 3], 0u32);
  for sy in 0..GRID {
    for sx in 0..GRID {
      let offset = |s: usize| (s as f32 + 0.5) / GRID as f32 - 0.5;
      if let Some(c) = sample(x + offset(sx), y + offset(sy)) {
        (0..3).for_each(|i| sum[i] += u32::from(c[i]));
        inside += 1;
      }
    }
  }
  if inside == 0 {
    return None;
  }
  let channel = |i: usize| (sum[i] / inside) as u8;
  let alpha = (255 * inside / (GRID * GRID) as u32) as u8;
  Some([channel(0), channel(1), channel(2), alpha])
}

fn notify_data(hwnd: HWND, guid: GUID) -> NOTIFYICONDATAW {
  let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
  data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
  data.hWnd = hwnd;
  data.uFlags = NIF_GUID;
  data.guidItem = guid;
  data
}

/// One tray icon: its identity, tooltip label, level table and shape.
struct Gauge {
  guid: GUID,
  label: &'static str,
  levels: &'static Levels,
  draw: fn(u32, &Levels) -> HICON,
}

const MEM: Gauge = Gauge {
  guid: MEM_GUID,
  label: "Memory",
  levels: LEVELS,
  draw: pie_icon,
};
const CPU: Gauge = Gauge {
  guid: CPU_GUID,
  label: "CPU",
  levels: LEVELS,
  draw: bar_icon,
};

fn show(hwnd: HWND, gauge: &Gauge, action: u32, percent: u32) {
  let mut data = notify_data(hwnd, gauge.guid);
  data.uFlags |= NIF_ICON | NIF_TIP | NIF_MESSAGE;
  data.uCallbackMessage = WM_TRAY;
  data.hIcon = (gauge.draw)(percent, gauge.levels);
  let label = gauge.label;
  copy_text(&mut data.szTip, &format!("{label} {percent}%"));
  unsafe {
    Shell_NotifyIconW(action, &data);
    DestroyIcon(data.hIcon); // the shell keeps its own copy
  }
}

/// Copies a text shorter than `field` into it; the rest stays zero.
fn copy_text(field: &mut [u16], text: &str) {
  for (to, from) in field.iter_mut().zip(text.encode_utf16()) {
    *to = from;
  }
}

fn show_keep_on(hwnd: HWND, action: u32, plugged_in: bool) {
  let mut data = notify_data(hwnd, KEEP_ON_GUID);
  data.uFlags |= NIF_ICON | NIF_TIP | NIF_MESSAGE;
  data.uCallbackMessage = WM_KEEP_ON_TRAY;
  data.hIcon = cup_icon();
  let tip = if plugged_in {
    "Monitor stays on: off after 1 h idle"
  } else {
    "Monitor stays on: off after 30 min idle"
  };
  copy_text(&mut data.szTip, tip);
  unsafe {
    Shell_NotifyIconW(action, &data);
    DestroyIcon(data.hIcon);
  }
}

/// Shows Keep monitor on's badge: a small cup above the taskbar, for when the tray
/// is hidden, such as behind a full-screen app.
fn show_badge(owner: HWND) {
  unsafe {
    let instance = GetModuleHandleW(null());
    let class = wide("TrayPulseBadge");
    let window_class = WNDCLASSW {
      lpfnWndProc: Some(badge_proc),
      hInstance: instance,
      hCursor: LoadCursorW(null_mut(), IDC_ARROW),
      lpszClassName: class.as_ptr(),
      ..zeroed()
    };
    RegisterClassW(&window_class); // fails after the first time: it is still there
                                   // This process is not DPI-aware, and Windows would stretch the badge into a
                                   // blur. A window keeps the awareness of the thread that creates it.
    let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let badge = CreateWindowExW(
      WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
      class.as_ptr(),
      wide("Keep monitor on").as_ptr(),
      WS_POPUP,
      0,
      0,
      0,
      0,
      owner,
      null_mut(),
      instance,
      null(),
    );
    SetThreadDpiAwarenessContext(before);
    BADGE.set(badge);
    BADGE_HOVERED.set(false);
    draw_badge();
    ShowWindow(badge, SW_SHOWNOACTIVATE);
  }
}

/// How much of a pixel is inside a pill of this size, 0.0–1.0.
fn pill_cover(x: i32, y: i32, width: i32, height: i32) -> f32 {
  let radius = height as f32 / 2.0;
  let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
  let dx = x - x.clamp(radius, width as f32 - radius);
  let distance = (dx * dx + (y - radius).powi(2)).sqrt();
  (radius - distance + 0.5).clamp(0.0, 1.0)
}

/// Draws and places the badge: the cup, and while the mouse is over it, the limit
/// to its left.
fn draw_badge() {
  let (badge, Some(keep_on)) = (BADGE.get(), KEEP_ON.get()) else {
    return;
  };
  let hovered = BADGE_HOVERED.get();
  unsafe {
    let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let dpi = GetDpiForWindow(badge);
    let s = |value: i32| value * dpi as i32 / 96;
    let dc = CreateCompatibleDC(null_mut());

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
    metrics.lfMessageFont.lfHeight = -s(BADGE_TEXT_SIZE);
    metrics.lfMessageFont.lfQuality = ANTIALIASED_QUALITY;
    let font = CreateFontIndirectW(&metrics.lfMessageFont);
    let old_font = SelectObject(dc, font);
    let text = wide(if keep_on.plugged_in {
      "Off after 1 h idle"
    } else {
      "Off after 30 min idle"
    });

    let height = s(BADGE_SIZE);
    let mut width = height;
    let mut text_area: RECT = zeroed();
    if hovered {
      DrawTextW(
        dc,
        text.as_ptr(),
        -1,
        &mut text_area,
        DT_CALCRECT | DT_SINGLELINE,
      );
      let left = height / 2;
      width += left + text_area.right;
      text_area = RECT {
        left,
        top: 0,
        right: left + text_area.right,
        bottom: height,
      };
    }

    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
      biSize: size_of::<BITMAPINFOHEADER>() as u32,
      biWidth: width,
      biHeight: -height, // top row first
      biPlanes: 1,
      biBitCount: 32,
      ..zeroed()
    };
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bitmap.is_null() {
      let old_bitmap = SelectObject(dc, bitmap);
      let pixels =
        std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (width * height) as usize);
      let at = |i: usize| (i as i32 % width, i as i32 / width);

      // The cup sits in the right-hand end, so it stays put when the text opens.
      let cup = s(BADGE_CUP_SIZE);
      let (cup_left, cup_top) = (width - (height + cup) / 2, (height - cup) / 2);
      let unit = 16.0 / cup as f32;
      for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = at(i);
        let blue = smooth_pixel((x - cup_left) as f32, (y - cup_top) as f32, |px, py| {
          in_cup((px + 0.5) * unit, (py + 0.5) * unit).then_some(BLUE)
        });
        let share = blue.map_or(0, |color| u32::from(color[3]));
        *pixel = std::array::from_fn(|c| {
          ((u32::from(BLUE[c]) * share + u32::from(BADGE_COLOR[c]) * (255 - share)) / 255) as u8
        });
      }
      if hovered {
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, BADGE_TEXT_COLOR);
        DrawTextW(
          dc,
          text.as_ptr(),
          -1,
          &mut text_area,
          DT_SINGLELINE | DT_VCENTER,
        );
        GdiFlush(); // the text has to be in the pixels before they are read
      }
      // Last, since GDI text clears the alpha. Layered windows take colours already
      // multiplied by it.
      for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = at(i);
        let cover = pill_cover(x, y, width, height);
        pixel[3] = 255;
        *pixel = pixel.map(|channel| (f32::from(channel) * cover).round() as u8);
      }

      let mut work: RECT = zeroed();
      SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0);
      let margin = s(BADGE_MARGIN);
      let position = POINT {
        x: work.right - margin - width,
        y: work.bottom - margin - height,
      };
      let size = SIZE {
        cx: width,
        cy: height,
      };
      let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: if hovered { 255 } else { BADGE_ALPHA },
        AlphaFormat: AC_SRC_ALPHA as u8,
      };
      UpdateLayeredWindow(
        badge,
        null_mut(),
        &position,
        &size,
        dc,
        &POINT { x: 0, y: 0 },
        0,
        &blend,
        ULW_ALPHA,
      );
      SelectObject(dc, old_bitmap);
      DeleteObject(bitmap);
    }
    SelectObject(dc, old_font);
    DeleteObject(font);
    DeleteDC(dc);
    SetThreadDpiAwarenessContext(before);
  }
}

unsafe extern "system" fn badge_proc(
  badge: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match msg {
    WM_MOUSEMOVE => {
      if !BADGE_HOVERED.replace(true) {
        let mut track = TRACKMOUSEEVENT {
          cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
          dwFlags: TME_LEAVE,
          hwndTrack: badge,
          dwHoverTime: 0,
        };
        TrackMouseEvent(&mut track);
        draw_badge();
      }
    }
    WM_MOUSELEAVE => {
      BADGE_HOVERED.set(false);
      draw_badge();
    }
    // The same menus as the tray icon's. Posted, so they open outside this window's
    // DPI awareness, and may close this window.
    WM_LBUTTONUP | WM_RBUTTONUP => {
      PostMessageW(
        GetWindow(badge, GW_OWNER),
        WM_KEEP_ON_TRAY,
        0,
        msg as LPARAM,
      );
    }
    // The main display, its scale or the taskbar changed.
    WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => draw_badge(),
    _ => return DefWindowProcW(badge, msg, wparam, lparam),
  }
  0
}

/// Takes the Keep monitor on icon out of the hidden area behind the `^` arrow,
/// unless the user has already chosen where it goes. Windows has no call for this:
/// Explorer keeps one key per icon and reads `IsPromoted` from it, undocumented.
fn promote_keep_on_icon() {
  let GUID {
    data1,
    data2,
    data3,
    data4: d,
  } = KEEP_ON_GUID;
  let guid = wide(&format!(
    "{{{data1:08X}-{data2:04X}-{data3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
    d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
  ));
  let (guid_name, promoted_name) = (wide("IconGuid"), wide("IsPromoted"));
  unsafe {
    let mut icons = null_mut();
    let path = wide("Control Panel\\NotifyIconSettings");
    let access = KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | KEY_SET_VALUE;
    if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut icons) != 0 {
      return; // Windows 10 has no such key
    }
    let mut icon = [0u16; 64];
    let mut index = 0;
    while RegEnumKeyW(icons, index, icon.as_mut_ptr(), icon.len() as u32) == 0 {
      index += 1;
      let mut found = [0u16; 39];
      let mut len = size_of_val(&found) as u32;
      let read = RegGetValueW(
        icons,
        icon.as_ptr(),
        guid_name.as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        found.as_mut_ptr().cast(),
        &mut len,
      );
      if read != 0 || found[..] != guid[..] {
        continue;
      }
      let chosen = RegGetValueW(
        icons,
        icon.as_ptr(),
        promoted_name.as_ptr(),
        RRF_RT_REG_DWORD,
        null_mut(),
        null_mut(),
        null_mut(),
      );
      if chosen == ERROR_FILE_NOT_FOUND {
        RegSetKeyValueW(
          icons,
          icon.as_ptr(),
          promoted_name.as_ptr(),
          REG_DWORD,
          (&raw const ALWAYS_SHOW).cast(),
          size_of::<u32>() as u32,
        );
      }
    }
    RegCloseKey(icons);
  }
}

/// Shows a Windows notification. It belongs to the memory icon, which is always
/// there: one from the Keep monitor on icon would vanish with it.
fn notify(hwnd: HWND, title: &str, text: &str) {
  let mut data = notify_data(hwnd, MEM_GUID);
  data.uFlags |= NIF_INFO;
  copy_text(&mut data.szInfoTitle, title);
  copy_text(&mut data.szInfo, text);
  unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn start_keep_on(hwnd: HWND) {
  let supply = power::Supply::read();
  if KEEP_ON.get().is_some() || supply.is_low() {
    return;
  }
  let Some(plan) = power::keep_monitor_on() else {
    notify(
      hwnd,
      "Keep monitor on could not start",
      "Windows did not accept the new screen and sleep times.",
    );
    return;
  };
  let plugged_in = supply.plugged_in == Some(true);
  KEEP_ON.set(Some(KeepOn { plan, plugged_in }));
  POWER_NOTIFICATIONS.set(POWER_EVENTS.map(|event| unsafe {
    RegisterPowerSettingNotification(hwnd, &event, DEVICE_NOTIFY_WINDOW_HANDLE)
  }));
  show_keep_on(hwnd, NIM_ADD, plugged_in);
  promote_keep_on_icon();
  show_badge(hwnd);
  let text = if !supply.has_battery {
    "The screen stays on until 1 hour without input."
  } else if plugged_in {
    "The screen stays on until 1 hour without input, or 30 minutes once you unplug."
  } else {
    "The screen stays on until 30 minutes without input."
  };
  notify(hwnd, "Keep monitor on is on", text);
}

/// Ends Keep monitor on, if it is on, and puts the user's settings back. False
/// when Windows refused that; the saved copy then stays for the next start.
fn end_keep_on(hwnd: HWND) -> bool {
  if KEEP_ON.take().is_none() {
    return true;
  }
  // Before the icon: the shell can be slow to answer while Windows shuts down.
  let restored = power::restore_saved();
  for notification in POWER_NOTIFICATIONS.replace([0; 3]) {
    unsafe { UnregisterPowerSettingNotification(notification) };
  }
  unsafe {
    DestroyWindow(BADGE.replace(null_mut()));
    Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, KEEP_ON_GUID));
  }
  if !restored {
    notify(
      hwnd,
      "Screen and sleep times not restored",
      "Windows did not accept your normal times. TrayPulse Toolkit tries again at its next start.",
    );
  }
  restored
}

/// Ends Keep monitor on and says so, after `reason`: a sentence, or nothing when the
/// user just chose it. Quitting, shutdown and Turn off monitor end it silently.
fn end_keep_on_and_tell(hwnd: HWND, reason: &str) {
  if KEEP_ON.get().is_some() && end_keep_on(hwnd) {
    let text = format!("{reason}Your normal screen and sleep times are back.");
    notify(hwnd, "Keep monitor on is off", &text);
  }
}

/// Ends Keep monitor on when the power source, battery or plan asks for it.
fn check_power(hwnd: HWND) {
  let Some(keep_on) = KEEP_ON.get() else {
    return;
  };
  if power::active_plan().is_some_and(|plan| plan != keep_on.plan) {
    end_keep_on_and_tell(hwnd, "You switched to another power plan. ");
    return;
  }
  let supply = power::Supply::read();
  match power::end_reason(keep_on.plugged_in, &supply) {
    Some(power::End::Charger) => end_keep_on_and_tell(hwnd, "You plugged in. "),
    Some(power::End::LowBattery) => {
      // Without this the screen could go off at once: the idle time may already
      // be past the user's own timeout.
      power::restart_idle_time();
      end_keep_on_and_tell(hwnd, "Battery is at 20% or less. ");
    }
    None => {
      let plugged_in = supply.plugged_in.unwrap_or(keep_on.plugged_in);
      if plugged_in != keep_on.plugged_in {
        KEEP_ON.set(Some(KeepOn {
          plugged_in,
          ..keep_on
        }));
        show_keep_on(hwnd, NIM_MODIFY, plugged_in);
        draw_badge();
      }
    }
  }
}

fn refresh(hwnd: HWND) {
  let mem = mem_percent();
  if SHOWN_MEM.replace(mem) != mem {
    show(hwnd, &MEM, NIM_MODIFY, mem);
  }
  let cpu = cpu_percent();
  if SHOWN_CPU.replace(cpu) != cpu {
    show(hwnd, &CPU, NIM_MODIFY, cpu);
  }
}

fn add_icons(hwnd: HWND) {
  // A crashed run can leave its icons behind, and adding a GUID that is
  // already in the tray fails: remove any first.
  for guid in [MEM_GUID, CPU_GUID, KEEP_ON_GUID] {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, guid)) };
  }
  show(hwnd, &MEM, NIM_ADD, 0);
  show(hwnd, &CPU, NIM_ADD, 0);
  if let Some(keep_on) = KEEP_ON.get() {
    show_keep_on(hwnd, NIM_ADD, keep_on.plugged_in);
  }
  SHOWN_MEM.set(u32::MAX);
  SHOWN_CPU.set(u32::MAX);
  refresh(hwnd);
}

fn show_menu(hwnd: HWND) {
  unsafe {
    let menu = CreatePopupMenu();
    // The running version, greyed out: information, not a command.
    let version = wide(&format!("TrayPulse Toolkit {VERSION}"));
    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, version.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let types = CORE_TYPES.get();
    if types.iter().filter(|t| t.mask != 0).count() > 1 {
      let hidden = HIDDEN_CORES.get();
      let heading = wide("Count in CPU icon:");
      AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, heading.as_ptr());
      for (i, core_type) in types.iter().enumerate().filter(|(_, t)| t.mask != 0) {
        let label = wide(&format!("{} ({})", CORE_LABELS[i], core_type.cores));
        let mut flags = MF_STRING;
        if hidden & (1 << i) == 0 {
          flags |= MF_CHECKED;
          // The last counted type stays on.
          if counted_mask(hidden | (1 << i)) == 0 {
            flags |= MF_GRAYED;
          }
        }
        AppendMenuW(menu, flags, CORES_CMD + i, label.as_ptr());
      }
      AppendMenuW(menu, MF_SEPARATOR, 0, null());
    }
    let supply = power::Supply::read();
    let keeps_on = KEEP_ON.get().is_some();
    let limits = if supply.has_battery {
      "Keep monitor on (1 h idle, 30 min on battery)"
    } else {
      "Keep monitor on (1 h idle)"
    };
    let (flags, label) = if keeps_on {
      (MF_CHECKED, limits)
    } else if supply.is_low() {
      (MF_GRAYED, "Keep monitor on (battery at 20% or less)")
    } else {
      (MF_STRING, limits)
    };
    AppendMenuW(menu, flags, KEEP_ON_CMD, wide(label).as_ptr());
    let turn_off = wide(if HAS_HOTKEY.get() {
      "Turn off monitor\tCtrl+Alt+Shift+M"
    } else {
      "Turn off monitor"
    });
    AppendMenuW(menu, MF_STRING, TURN_OFF_CMD, turn_off.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let label = wide("Quit TrayPulse Toolkit");
    AppendMenuW(menu, MF_STRING, QUIT_CMD, label.as_ptr());
    match pick(hwnd, menu) {
      QUIT_CMD => {
        DestroyWindow(hwnd);
      }
      TURN_OFF_CMD => start_turn_off_monitor(""),
      // What the menu showed, even if the state changed while it was open.
      KEEP_ON_CMD if keeps_on => end_keep_on_and_tell(hwnd, ""),
      KEEP_ON_CMD => start_keep_on(hwnd),
      command if (CORES_CMD..CORES_CMD + CORE_LABELS.len()).contains(&command) => {
        toggle_cores(command - CORES_CMD);
      }
      _ => {}
    }
  }
}

/// The small menu of the Keep monitor on icon.
fn show_keep_on_menu(hwnd: HWND) {
  unsafe {
    let menu = CreatePopupMenu();
    let label = wide("Stop keeping monitor on");
    AppendMenuW(menu, MF_STRING, KEEP_ON_CMD, label.as_ptr());
    if pick(hwnd, menu) == KEEP_ON_CMD {
      end_keep_on_and_tell(hwnd, "");
    }
  }
}

/// Shows `menu` at the cursor, destroys it, and returns the chosen command, or 0.
unsafe fn pick(hwnd: HWND, menu: HMENU) -> usize {
  let mut point: POINT = zeroed();
  GetCursorPos(&mut point);
  SetForegroundWindow(hwnd);
  let command = TrackPopupMenu(
    menu,
    TPM_RETURNCMD | TPM_RIGHTBUTTON,
    point.x,
    point.y,
    0,
    hwnd,
    null(),
  );
  DestroyMenu(menu);
  command as usize
}

/// Starts this exe again with TURN_OFF_FLAG: the overlay lives in its own
/// process, so the tray app stays small. CreateProcessW, not ShellExecuteW:
/// the shell would load its COM components into the tray app for good.
fn start_turn_off_monitor(seconds: &str) {
  let Ok(exe) = std::env::current_exe() else {
    return;
  };
  let mut command = wide(&format!("\"{}\" {TURN_OFF_FLAG} {seconds}", exe.display()));
  unsafe {
    let startup = STARTUPINFOW {
      cb: size_of::<STARTUPINFOW>() as u32,
      ..zeroed()
    };
    let mut process: PROCESS_INFORMATION = zeroed();
    let started = CreateProcessW(
      null(),
      command.as_mut_ptr(),
      null(),
      null(),
      0,
      0,
      null(),
      null(),
      &startup,
      &mut process,
    );
    if started != 0 {
      CloseHandle(process.hThread);
      CloseHandle(process.hProcess);
    }
  }
}

/// Brings an open Task Manager to the front, showing it if it is hidden or
/// minimized, or starts it when none is open.
fn open_task_manager(hwnd: HWND) {
  unsafe {
    let window = FindWindowW(wide("TaskManagerWindow").as_ptr(), null());
    if window.is_null() {
      let task_manager = wide("taskmgr.exe");
      ShellExecuteW(
        hwnd,
        null(),
        task_manager.as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
      );
    } else {
      if IsWindowVisible(window) == 0 {
        ShowWindow(window, SW_SHOW); // hidden, e.g. by "Hide when minimized"
      }
      if IsIconic(window) != 0 {
        ShowWindow(window, SW_RESTORE);
      }
      SetForegroundWindow(window);
    }
  }
}

unsafe extern "system" fn window_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match msg {
    WM_TIMER => refresh(hwnd),
    WM_TRAY if (lparam as u32 & 0xFFFF) == WM_RBUTTONUP => show_menu(hwnd),
    WM_TRAY if (lparam as u32 & 0xFFFF) == WM_LBUTTONUP => open_task_manager(hwnd),
    WM_KEEP_ON_TRAY if (lparam as u32 & 0xFFFF) == WM_RBUTTONUP => show_menu(hwnd),
    WM_KEEP_ON_TRAY if (lparam as u32 & 0xFFFF) == WM_LBUTTONUP => show_keep_on_menu(hwnd),
    WM_POWERBROADCAST => {
      check_power(hwnd);
      return 1;
    }
    WM_END_KEEP_ON => {
      end_keep_on(hwnd);
      return LRESULT::from(power::restore_saved());
    }
    // Windows is shutting down: there is no WM_DESTROY. 0 means it was cancelled.
    WM_ENDSESSION if wparam != 0 => {
      end_keep_on(hwnd);
    }
    WM_HOTKEY if wparam == TURN_OFF_HOTKEY as WPARAM => start_turn_off_monitor(""),
    WM_DESTROY => {
      end_keep_on(hwnd);
      UnregisterHotKey(hwnd, TURN_OFF_HOTKEY);
      Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, MEM_GUID));
      Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, CPU_GUID));
      PostQuitMessage(0);
    }
    // Explorer restarted: the tray is new and empty.
    m if m == TASKBAR_CREATED.get() => add_icons(hwnd),
    _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
  }
  0
}

#[cfg(feature = "preview")]
fn main() {
  preview::run();
}

#[cfg(not(feature = "preview"))]
fn main() {
  // traypulse-toolkit.exe --turn-off-monitor [seconds]: the countdown overlay
  // only, without the one-copy check.
  let mut args = std::env::args().skip(1);
  let flag = args.next();
  if flag.as_deref() == Some(RESTORE_FLAG) {
    std::process::exit(i32::from(!power::restore_saved()));
  }
  if flag.as_deref() == Some(TURN_OFF_FLAG) {
    let seconds = args
      .next()
      .and_then(|arg| arg.parse().ok())
      .filter(|&seconds| seconds > 0)
      .unwrap_or(overlay::DEFAULT_SECONDS);
    overlay::run(seconds);
    return;
  }
  unsafe {
    // One instance per user session: a second start finds the mutex and exits.
    // The handle is never closed; Windows releases it when the process ends.
    CreateMutexW(null(), 0, wide("Local\\TrayPulseToolkit").as_ptr());
    if GetLastError() == ERROR_ALREADY_EXISTS {
      return;
    }
    // After the one-copy check: a second start must not undo a running copy's.
    power::restore_saved();
    let instance = GetModuleHandleW(null());
    let class_name = wide(TRAY_CLASS);
    let mut class: WNDCLASSW = zeroed();
    class.lpfnWndProc = Some(window_proc);
    class.hInstance = instance;
    class.lpszClassName = class_name.as_ptr();
    RegisterClassW(&class);
    // A hidden top-level window: it gets tray callbacks and the TaskbarCreated broadcast.
    let hwnd = CreateWindowExW(
      0,
      class_name.as_ptr(),
      class_name.as_ptr(),
      0,
      0,
      0,
      0,
      0,
      null_mut(),
      null_mut(),
      instance,
      null(),
    );
    TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
    HAS_HOTKEY.set(RegisterHotKey(hwnd, TURN_OFF_HOTKEY, modifiers, u32::from(b'M')) != 0);
    load_cores();
    cpu_percent(); // first sample sets the baseline
    add_icons(hwnd);
    SetTimer(hwnd, TIMER_ID, REFRESH_MS, None);

    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
      DispatchMessageW(&msg);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn pill_cover_is_full_inside_and_none_in_the_corners() {
    let (width, height) = (100, 34);
    assert_eq!(pill_cover(50, 0, width, height), 1.0);
    assert_eq!(pill_cover(17, 17, width, height), 1.0);
    for (x, y) in [(0, 0), (99, 0), (0, 33), (99, 33)] {
      assert_eq!(pill_cover(x, y, width, height), 0.0);
    }
  }

  #[test]
  fn ticks_joins_the_two_halves_of_a_filetime() {
    let time = FILETIME {
      dwLowDateTime: 2,
      dwHighDateTime: 1,
    };
    assert_eq!(ticks(time), 4_294_967_298);
  }

  #[test]
  fn level_color_takes_the_first_level_the_percentage_is_below() {
    assert_eq!(level_color(0, LEVELS), TEAL);
    assert_eq!(level_color(24, LEVELS), TEAL);
    assert_eq!(level_color(25, LEVELS), GREEN);
    assert_eq!(level_color(96, LEVELS), RED);
    assert_eq!(level_color(97, LEVELS), DARK_RED);
    assert_eq!(level_color(100, LEVELS), DARK_RED);
  }

  #[test]
  fn fill_share_is_true_from_25_percent_up() {
    assert_eq!(fill_share(25), 0.25);
    assert_eq!(fill_share(60), 0.6);
    assert_eq!(fill_share(100), 1.0);
  }

  #[test]
  fn fill_share_caps_at_full() {
    assert_eq!(fill_share(150), 1.0);
  }

  #[test]
  fn fill_share_stretches_low_values_so_they_stay_visible() {
    assert_eq!(fill_share(0), 0.0);
    // 1% fills more than 1% of the icon, and each step up still shows.
    let shares = [1, 5, 10, 24].map(fill_share);
    assert!(shares[0] > 0.05, "1% fills {}", shares[0]);
    assert!(
      shares.windows(2).all(|pair| pair[0] < pair[1]),
      "{shares:?}"
    );
    assert!(shares[3] < 0.25, "24% fills {}", shares[3]);
  }

  #[test]
  fn counted_mask_leaves_out_hidden_core_types() {
    CORE_TYPES.set([
      CoreType {
        mask: 0b0011,
        cores: 2,
      },
      CoreType {
        mask: 0b1100,
        cores: 2,
      },
      CoreType {
        mask: 0b1_0000,
        cores: 1,
      },
    ]);
    assert_eq!(counted_mask(0b000), 0b1_1111);
    assert_eq!(counted_mask(0b010), 0b1_0011);
    assert_eq!(counted_mask(0b101), 0b0_1100);
    assert_eq!(counted_mask(0b111), 0);
  }
}
