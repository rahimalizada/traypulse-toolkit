// TrayPulse Toolkit: two tray icons, memory and CPU, each a bar filled to the current
// usage and coloured by its level. Hovering an icon shows the percentage.
// Right-click → choose which core types the CPU icon counts, turn off the
// monitor (in a second, short-lived process), or Quit.
// Plain Win32 calls only, so the binary stays small and idle cost stays near zero.
#![windows_subsystem = "windows"]
// The preview build replaces main, which leaves the tray loop unused.
#![cfg_attr(feature = "preview", allow(dead_code, unused_imports))]

mod overlay;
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
  CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
  RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD,
};
use windows_sys::Win32::System::SystemInformation::{
  GetSystemCpuSetInformation, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_CPU_SET_INFORMATION,
};
use windows_sys::Win32::System::Threading::{
  CreateMutexW, CreateProcessW, GetSystemTimes, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
  RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
  ShellExecuteW, Shell_NotifyIconW, NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
  NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Fixed icon identities, so Windows treats each icon as the same one across
// restarts and keeps the order the user set by dragging. Windows ties a GUID to
// the exe path it was first used from: a moved exe needs new GUIDs.
const MEM_GUID: GUID = GUID::from_u128(0xdf24b351_e721_4e74_8f33_41f1a549000c);
const CPU_GUID: GUID = GUID::from_u128(0x5ab7fc9d_67d1_4694_8694_cc4c06926d7c);
const WM_TRAY: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;
const REFRESH_MS: u32 = 250;
const QUIT_CMD: usize = 1;
const CORES_CMD: usize = 2; // plus the index in CORE_LABELS
const TURN_OFF_CMD: usize = 100;
const TURN_OFF_FLAG: &str = "--turn-off-monitor";
// Ctrl+Alt+Shift+M starts Turn off monitor from anywhere.
const TURN_OFF_HOTKEY: i32 = 1;
const CORE_LABELS: [&str; 3] = [
  "Performance cores",
  "Efficiency cores",
  "Low-power efficiency cores",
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
/// No outline. Each pixel averages a 4×4 grid of samples, so the edge and the wedge are smooth.
fn pie_icon(percent: u32, levels: &Levels) -> HICON {
  const GRID: usize = 4;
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
  make_icon(size, |x, y| {
    let (mut sum, mut inside) = ([0u32; 3], 0u32);
    for sy in 0..GRID {
      for sx in 0..GRID {
        let offset = |s: usize| (s as f32 + 0.5) / GRID as f32 - 0.5;
        if let Some(c) = sample(x as f32 + offset(sx), y as f32 + offset(sy)) {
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
  })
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
  let tip: Vec<u16> = format!("{label} {percent}%").encode_utf16().collect();
  data.szTip[..tip.len()].copy_from_slice(&tip);
  unsafe {
    Shell_NotifyIconW(action, &data);
    DestroyIcon(data.hIcon); // the shell keeps its own copy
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
  for gauge in [&MEM, &CPU] {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd, gauge.guid)) };
  }
  show(hwnd, &MEM, NIM_ADD, 0);
  show(hwnd, &CPU, NIM_ADD, 0);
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
    let turn_off = wide(if HAS_HOTKEY.get() {
      "Turn off monitor\tCtrl+Alt+Shift+M"
    } else {
      "Turn off monitor"
    });
    AppendMenuW(menu, MF_STRING, TURN_OFF_CMD, turn_off.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let label = wide("Quit TrayPulse Toolkit");
    AppendMenuW(menu, MF_STRING, QUIT_CMD, label.as_ptr());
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
    match command as usize {
      QUIT_CMD => {
        DestroyWindow(hwnd);
      }
      TURN_OFF_CMD => start_turn_off_monitor(""),
      command if command >= CORES_CMD => toggle_cores(command - CORES_CMD),
      _ => {}
    }
  }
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
    WM_HOTKEY if wparam == TURN_OFF_HOTKEY as WPARAM => start_turn_off_monitor(""),
    WM_DESTROY => {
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
  if args.next().as_deref() == Some(TURN_OFF_FLAG) {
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
    overlay::restore_screen_timeouts();
    let instance = GetModuleHandleW(null());
    let class_name = wide("TrayPulseToolkit");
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
