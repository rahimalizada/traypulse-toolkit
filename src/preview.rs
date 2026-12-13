// Icon preview, drawn by the same code as the tray app. On top, every colour
// level of both icons on a light and a dark strip, then both icons at fixed
// percentages, dense at the low end. Below, one percentage slider
// drives both icons, with their colour and level range; two preview tray icons
// follow the slider too. Icons are always drawn at their real tray size.
// Built only with --features preview.

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
  BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject, GetSysColorBrush,
  InvalidateRect, SelectObject, SetBkMode, SetTextColor, TextOutW, COLOR_WINDOW, DEFAULT_GUI_FONT,
  HBRUSH, HDC, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
  InitCommonControlsEx, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, TBM_SETPAGESIZE, TBM_SETPOS,
  TBM_SETRANGE, TBM_SETTICFREQ, TBS_AUTOTICKS, TRACKBAR_CLASSW,
};
use windows_sys::Win32::UI::Shell::{
  Shell_NotifyIconW, NIF_ICON, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{
  cup_icon, level_color, tray_size, wide, Gauge, Levels, AMBER, CPU, DARK_RED, GREEN, LIME, MEM,
  ORANGE, RED, TEAL, YELLOW,
};

const MARGIN: i32 = 16;
const CELL_WIDTH: i32 = 68;
const SCALE_CELL_WIDTH: i32 = 44;
// Fixed percentages for the scale strip, dense at the low end.
const SCALE_SAMPLES: [u32; 13] = [0, 1, 2, 3, 4, 5, 7, 10, 15, 25, 50, 75, 100];
const LINE: i32 = 15;
const WINDOW_WIDTH: i32 = 620;
const LIGHT: u32 = 0x00ee_e4f1; // COLORREF, 0x00BBGGRR
const LIGHT_TEXT: u32 = 0x005a_5e5f;
const DARK_TEXT: u32 = 0x00a9_b2b4;
// Ids for the preview tray icons; they use ids, not GUIDs, so they never clash
// with the tray app's icons.
const MEM_TRAY_ID: u32 = 101;
const CPU_TRAY_ID: u32 = 102;
const DARK: u32 = 0x001f_1f1f; // COLORREF, 0x00BBGGRR
const TBM_GETPOS: u32 = WM_USER; // not exported by windows-sys

thread_local! {
  static SLIDER: Cell<HWND> = const { Cell::new(null_mut()) };
  static PERCENT: Cell<u32> = const { Cell::new(50) };
}

fn color_name(color: [u8; 4]) -> &'static str {
  match color {
    TEAL => "Teal",
    GREEN => "Green",
    LIME => "Lime",
    YELLOW => "Yellow",
    AMBER => "Amber",
    ORANGE => "Orange",
    RED => "Red",
    DARK_RED => "Dark red",
    _ => "?",
  }
}

/// The level range `percent` falls in, such as "50–75%", "under 2%" or "90%+".
fn level_range(percent: u32, levels: &Levels) -> String {
  let index = levels
    .iter()
    .position(|(below, _)| percent < *below)
    .unwrap_or(levels.len() - 1);
  let high = levels[index].0;
  match index.checked_sub(1).map(|i| levels[i].0) {
    None => format!("under {high}%"),
    Some(low) if high == u32::MAX => format!("{low}%+"),
    Some(low) => format!("{low}–{high}%"),
  }
}

/// A percentage in the middle of each level, to show that level's colour.
fn level_samples(levels: &Levels) -> Vec<u32> {
  let mut low = 0;
  levels
    .iter()
    .map(|(below, _)| {
      let high = (*below).min(100);
      let sample = (low + high) / 2;
      low = high;
      sample
    })
    .collect()
}

/// Height of one gallery strip: the icon at its real size and two text lines.
fn strip_height(size: i32) -> i32 {
  8 + size + 6 + 2 * LINE + 8
}

/// Height of one slider row: a text line and the icon on a light and a dark panel.
fn row_height(size: i32) -> i32 {
  LINE + 8 + 2 * size + 16
}

/// Height of one scale strip: the icon at its real size and one text line.
fn scale_strip_height(size: i32) -> i32 {
  8 + size + 6 + LINE + 8
}

/// Width of one scale cell: the CPU bar and the memory pie side by side.
fn scale_cell_width(size: i32) -> i32 {
  (2 * size + 14).max(SCALE_CELL_WIDTH)
}

fn window_width(size: i32) -> i32 {
  WINDOW_WIDTH.max(2 * MARGIN + 16 + SCALE_SAMPLES.len() as i32 * scale_cell_width(size) + 20)
}

/// Top of the scale block, below the gallery (two icons, each a title and two strips).
fn scale_top(size: i32) -> i32 {
  12 + 2 * (LINE + 6 + 2 * strip_height(size) + 6 + 12)
}

/// Top of the slider, below the scale block.
fn slider_top(size: i32) -> i32 {
  scale_top(size) + LINE + 6 + 2 * scale_strip_height(size) + 6 + 12 + 20
}

fn rows_top(size: i32) -> i32 {
  slider_top(size) + 52
}

unsafe fn gallery_strip(hdc: HDC, top: i32, gauge: &Gauge, brush: HBRUSH, text_color: u32) {
  let size = tray_size() as i32;
  let samples = level_samples(gauge.levels);
  let strip = RECT {
    left: MARGIN,
    top,
    right: MARGIN + 16 + samples.len() as i32 * CELL_WIDTH,
    bottom: top + strip_height(size),
  };
  FillRect(hdc, &strip, brush);
  SetTextColor(hdc, text_color);
  for (i, percent) in samples.into_iter().enumerate() {
    let x = strip.left + 8 + i as i32 * CELL_WIDTH;
    let icon = (gauge.draw)(percent, gauge.levels);
    draw_icon(hdc, x, top + 8, icon, size);
    DestroyIcon(icon);
    let label_top = top + 8 + size + 6;
    text(
      hdc,
      x,
      label_top,
      color_name(level_color(percent, gauge.levels)),
    );
    text(
      hdc,
      x,
      label_top + LINE,
      &level_range(percent, gauge.levels),
    );
  }
}

unsafe fn gallery(hdc: HDC, light: HBRUSH, dark: HBRUSH) {
  let size = tray_size() as i32;
  let mut top = 12;
  for (gauge, title) in [
    (&CPU, "CPU · outlined bar, transparent empty part"),
    (&MEM, "Memory · smooth pie, no outline"),
  ] {
    SetTextColor(hdc, 0);
    text(hdc, MARGIN, top, title);
    top += LINE + 6;
    gallery_strip(hdc, top, gauge, light, LIGHT_TEXT);
    top += strip_height(size) + 6;
    gallery_strip(hdc, top, gauge, dark, DARK_TEXT);
    top += strip_height(size) + 12;
  }
  SetTextColor(hdc, 0);
}

/// The Keep monitor on icon on both backgrounds, beside the scale block's title.
unsafe fn keep_on(hdc: HDC, light: HBRUSH, dark: HBRUSH) {
  let size = tray_size() as i32;
  let top = scale_top(size) - 6;
  let left = MARGIN + 340;
  SetTextColor(hdc, 0);
  text(hdc, left, top + 6, "Keep monitor on");
  for (i, brush) in [light, dark].into_iter().enumerate() {
    let x = left + 110 + i as i32 * (size + 12);
    let panel = RECT {
      left: x,
      top,
      right: x + size + 8,
      bottom: top + size + 4,
    };
    FillRect(hdc, &panel, brush);
    let icon = cup_icon();
    draw_icon(hdc, x + 4, top + 2, icon, size);
    DestroyIcon(icon);
  }
}

/// Both icons at fixed percentages, to see how the low end fills.
unsafe fn scale(hdc: HDC, light: HBRUSH, dark: HBRUSH) {
  let size = tray_size() as i32;
  let cell = scale_cell_width(size);
  let mut top = scale_top(size);
  SetTextColor(hdc, 0);
  text(
    hdc,
    MARGIN,
    top,
    "Fill at fixed percentages · CPU bar, memory pie",
  );
  top += LINE + 6;
  for (brush, text_color) in [(light, LIGHT_TEXT), (dark, DARK_TEXT)] {
    let strip = RECT {
      left: MARGIN,
      top,
      right: MARGIN + 16 + SCALE_SAMPLES.len() as i32 * cell,
      bottom: top + scale_strip_height(size),
    };
    FillRect(hdc, &strip, brush);
    SetTextColor(hdc, text_color);
    for (i, percent) in SCALE_SAMPLES.into_iter().enumerate() {
      let x = strip.left + 8 + i as i32 * cell;
      for (j, gauge) in [&CPU, &MEM].into_iter().enumerate() {
        let icon = (gauge.draw)(percent, gauge.levels);
        draw_icon(hdc, x + j as i32 * (size + 4), top + 8, icon, size);
        DestroyIcon(icon);
      }
      text(hdc, x, top + 8 + size + 6, &format!("{percent}%"));
    }
    top += scale_strip_height(size) + 6;
  }
  SetTextColor(hdc, 0);
}

fn set_tray(hwnd: HWND, id: u32, action: u32, gauge: &Gauge, percent: u32) {
  let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
  data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
  data.hWnd = hwnd;
  data.uID = id;
  data.uFlags = NIF_ICON | NIF_TIP;
  data.hIcon = (gauge.draw)(percent, gauge.levels);
  let tip: Vec<u16> = format!("Preview {} {percent}%", gauge.label)
    .encode_utf16()
    .collect();
  data.szTip[..tip.len()].copy_from_slice(&tip);
  unsafe {
    Shell_NotifyIconW(action, &data);
    DestroyIcon(data.hIcon);
  }
}

fn remove_tray(hwnd: HWND, id: u32) {
  let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
  data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
  data.hWnd = hwnd;
  data.uID = id;
  unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

fn update_tray(hwnd: HWND, action: u32) {
  let percent = PERCENT.get();
  set_tray(hwnd, MEM_TRAY_ID, action, &MEM, percent);
  set_tray(hwnd, CPU_TRAY_ID, action, &CPU, percent);
}

unsafe fn text(hdc: HDC, x: i32, y: i32, value: &str) {
  let value: Vec<u16> = value.encode_utf16().collect();
  TextOutW(hdc, x, y, value.as_ptr(), value.len() as i32);
}

unsafe fn draw_icon(hdc: HDC, x: i32, y: i32, icon: HICON, size: i32) {
  DrawIconEx(hdc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
}

unsafe fn paint(hwnd: HWND) {
  let mut ps: PAINTSTRUCT = zeroed();
  let hdc = BeginPaint(hwnd, &mut ps);
  SelectObject(hdc, GetStockObject(DEFAULT_GUI_FONT));
  SetBkMode(hdc, TRANSPARENT as _);
  let dark = CreateSolidBrush(DARK);
  let light = CreateSolidBrush(LIGHT);
  gallery(hdc, light, dark);
  keep_on(hdc, light, dark);
  scale(hdc, light, dark);
  let percent = PERCENT.get();
  let size = tray_size() as i32;
  text(
    hdc,
    MARGIN,
    slider_top(size) - 20,
    &format!("Percentage: {percent}%   (arrow keys step by 1, Page Up/Down by 5)"),
  );

  for (row, gauge) in [&MEM, &CPU].into_iter().enumerate() {
    let top = rows_top(size) + row as i32 * row_height(size);
    let color = level_color(percent, gauge.levels);
    text(
      hdc,
      MARGIN,
      top,
      &format!(
        "{} {percent}%  ·  {}  ({})",
        gauge.label,
        color_name(color),
        level_range(percent, gauge.levels)
      ),
    );
    let icon = (gauge.draw)(percent, gauge.levels);
    // The icon at its real size, on a light and a dark panel.
    let panel_top = top + LINE + 8;
    for (i, brush) in [light, dark].into_iter().enumerate() {
      let left = MARGIN + i as i32 * (2 * size + 8);
      let panel = RECT {
        left,
        top: panel_top,
        right: left + 2 * size,
        bottom: panel_top + 2 * size,
      };
      FillRect(hdc, &panel, brush);
      draw_icon(hdc, left + size / 2, panel_top + size / 2, icon, size);
    }
    DestroyIcon(icon);
  }
  DeleteObject(dark);
  DeleteObject(light);
  EndPaint(hwnd, &ps);
}

unsafe extern "system" fn window_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match msg {
    WM_HSCROLL => {
      let percent = SendMessageW(SLIDER.get(), TBM_GETPOS, 0, 0) as u32;
      if PERCENT.replace(percent) != percent {
        // Repaint only the slider section: the gallery above never changes.
        let size = tray_size() as i32;
        let changed = RECT {
          left: 0,
          top: slider_top(size) - 20,
          right: window_width(size),
          bottom: slider_top(size),
        };
        InvalidateRect(hwnd, &changed, 1);
        let rows = RECT {
          left: 0,
          top: rows_top(size),
          right: window_width(size),
          bottom: rows_top(size) + 2 * row_height(size),
        };
        InvalidateRect(hwnd, &rows, 1);
        update_tray(hwnd, NIM_MODIFY);
      }
    }
    WM_PAINT => paint(hwnd),
    WM_DESTROY => {
      remove_tray(hwnd, MEM_TRAY_ID);
      remove_tray(hwnd, CPU_TRAY_ID);
      PostQuitMessage(0);
    }
    _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
  }
  0
}

pub fn run() {
  unsafe {
    let controls = INITCOMMONCONTROLSEX {
      dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
      dwICC: ICC_BAR_CLASSES,
    };
    InitCommonControlsEx(&controls);
    let instance = GetModuleHandleW(null());
    let class_name = wide("TrayPulsePreview");
    let mut class: WNDCLASSW = zeroed();
    class.lpfnWndProc = Some(window_proc);
    class.hInstance = instance;
    class.lpszClassName = class_name.as_ptr();
    class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    class.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
    RegisterClassW(&class);
    let size = tray_size() as i32;
    let hwnd = CreateWindowExW(
      0,
      class_name.as_ptr(),
      wide("TrayPulse Toolkit icon preview").as_ptr(),
      WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
      CW_USEDEFAULT,
      CW_USEDEFAULT,
      window_width(size),
      rows_top(size) + 2 * row_height(size) + 48,
      null_mut(),
      null_mut(),
      instance,
      null(),
    );
    let slider = CreateWindowExW(
      0,
      TRACKBAR_CLASSW,
      null(),
      WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_AUTOTICKS,
      MARGIN - 6,
      slider_top(size),
      window_width(size) - 2 * MARGIN,
      36,
      hwnd,
      null_mut(),
      instance,
      null(),
    );
    SendMessageW(slider, TBM_SETRANGE, 1, 100 << 16); // low word 0, high word 100
    SendMessageW(slider, TBM_SETTICFREQ, 10, 0);
    SendMessageW(slider, TBM_SETPAGESIZE, 0, 5);
    SendMessageW(slider, TBM_SETPOS, 1, PERCENT.get() as LPARAM);
    SLIDER.set(slider);
    update_tray(hwnd, NIM_ADD);

    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
  }
}
