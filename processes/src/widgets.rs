use super::*;
use components::{readings, tray, value, NAMES, TINT};
use config::{BAR, PANEL, *};
use std::collections::HashMap;
use windows_sys::Win32::System::{
  SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
  Threading::GetSystemTimes,
  WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
};

#[derive(Default)]
struct Busy {
  buffer: Vec<u64>,
  last: HashMap<(u32, i64), i64>,
  rows: Vec<(String, f64)>,
}
impl Busy {
  unsafe fn sample(&mut self, total: f64) {
    self.rows.clear();
    if sample::query_processes(&mut self.buffer).is_none() {
      self.last.clear();
      return;
    }
    let mut next = HashMap::with_capacity(self.last.len());
    let mut totals = HashMap::<String, i64>::new();
    let mut offset = 0;
    loop {
      let p = &*self
        .buffer
        .as_ptr()
        .byte_add(offset)
        .cast::<SYSTEM_PROCESS_INFORMATION>();
      let pid = p.UniqueProcessId as u32;
      if pid != 0 && !p.ImageName.Buffer.is_null() {
        let time = |i| i64::from_ne_bytes(p.Reserved1[i..i + 8].try_into().unwrap());
        let key = (pid, time(24));
        let t = time(32) + time(40);
        next.insert(key, t);
        if let Some(&old) = self.last.get(&key) {
          if t > old && total > 0. {
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(
              p.ImageName.Buffer,
              p.ImageName.Length as usize / 2,
            ));
            *totals.entry(name).or_default() += t - old
          }
        }
      }
      if p.NextEntryOffset == 0 {
        break;
      }
      offset += p.NextEntryOffset as usize
    }
    self.last = next;
    self.rows.extend(
      totals
        .into_iter()
        .map(|(s, t)| (s, 100. * t as f64 / total)),
    );
    self
      .rows
      .sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    self.rows.truncate(3);
  }
}
#[derive(Default)]
struct State {
  c: Config,
  mode: u32,
  since: u64,
  anchor: Option<POINT>,
  moved: Option<POINT>,
  sampler: Option<performance::Sampler>,
  last: Option<(u64, u64)>,
  busy: Busy,
  values: [Option<f64>; METRICS],
  levels: [Warning; METRICS],
  colors: [u32; METRICS],
  series: [[u8; 32]; METRICS],
  buttons: usize,
  paused: bool,
  mask: u16,
}
impl State {
  unsafe fn sample(&mut self) {
    // The main window can change the units at any time.
    settings::initialize();
    let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
    let mut total = 0.;
    let mut mem: MEMORYSTATUSEX = zeroed();
    mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let mut data = [None; METRICS];
    if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
      let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
      let sum = ticks(kernel) + ticks(user);
      let idle = ticks(idle);
      if let Some((s, i)) = self.last.replace((sum, idle)) {
        total = sum.saturating_sub(s) as f64;
        if total > 0. {
          data[0] = Some((100. - 100. * idle.saturating_sub(i) as f64 / total).clamp(0., 100.))
        }
      }
    }
    if GlobalMemoryStatusEx(&mut mem) != 0 {
      data[1] = Some(mem.dwMemoryLoad as f64)
    }
    let mut mask = if self.mode == PANEL {
      (1 << 2) | (1 << 8) | (1 << 9)
    } else {
      0
    };
    for b in [DESK, BAR] {
      if self.c.0[b] != 0 {
        for i in 2..METRICS {
          mask |= (self.c.0[b + 15 + i] as u16) << i
        }
      }
    }
    if mask != self.mask {
      self.sampler = None;
      self.mask = mask
    }
    if mask != 0 {
      let frame = self
        .sampler
        .get_or_insert_with(|| performance::Sampler::with_metrics(mask))
        .compact(mask);
      data[2..].copy_from_slice(&readings(&frame)[2..]);
    } else {
      self.sampler = None
    }
    if self.mode == PANEL {
      self.busy.sample(total)
    }
    self.values = data;
    let now = GetTickCount64();
    for (i, v) in data.iter().enumerate() {
      self.colors[i] = match self.levels[i].update(&self.c, i, v.unwrap_or_default(), now) {
        1 => 0x0177c2,
        2 => 0x3434d5,
        _ => 0,
      };
      self.series[i].rotate_left(1);
      self.series[i][31] = (v.unwrap_or_default()
        * match i {
          5 => 16.,
          10 => 6.,
          _ => 1.,
        })
      .clamp(0., 100.) as u8;
    }
  }
  fn hide(&mut self) {
    self.mode = 0;
    self.paused = false;
    self.busy = Busy::default()
  }
}
const DISMISS: u32 = WM_APP + 100;
const ACTION: u32 = DISMISS + 1;
const MOVE: u32 = DISMISS + 2;
const LAYOUT: u32 = DISMISS + 3;
const REDRAW: u32 = DISMISS + 4;
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
  let owner = GetWindow(hwnd, GW_OWNER);
  match msg {
    WM_PAINT => {
      ValidateRect(hwnd, null());
      if !owner.is_null() {
        PostMessageW(owner, REDRAW, 0, 0);
      }
    }
    WM_ERASEBKGND => return 1,
    WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
      if !owner.is_null() {
        PostMessageW(owner, LAYOUT, 0, 0);
      }
    }
    WM_KILLFOCUS
      if !owner.is_null() && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE == 0 =>
    {
      PostMessageW(owner, DISMISS, 0, 0);
    }
    WM_EXITSIZEMOVE => {
      PostMessageW(owner, MOVE, hwnd as usize, 0);
    }
    WM_KEYDOWN | WM_RBUTTONUP | WM_LBUTTONUP | WM_LBUTTONDOWN if !owner.is_null() => {
      PostMessageW(
        owner,
        ACTION,
        hwnd as usize,
        ((msg as isize) << 16)
          | if msg == WM_KEYDOWN {
            wp as isize
          } else {
            (lp >> 16) & 65535
          },
      );
    }
    WM_CLOSE => {
      PostMessageW(
        if owner.is_null() { hwnd } else { owner },
        if owner.is_null() { WM_QUIT } else { DISMISS },
        0,
        0,
      );
    }
    _ => return DefWindowProcW(hwnd, msg, wp, lp),
  }
  0
}
unsafe extern "system" fn display(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
  let list = &mut *(lp as *mut Vec<HMONITOR>);
  list.push(m);
  1
}
unsafe fn screen(m: HMONITOR) -> MONITORINFO {
  let mut info: MONITORINFO = zeroed();
  info.cbSize = size_of::<MONITORINFO>() as u32;
  GetMonitorInfoW(m, &mut info);
  info
}
fn fit(r: RECT, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
  (
    x.clamp(r.left, (r.right - w).max(r.left)),
    y.clamp(r.top, (r.bottom - h).max(r.top)),
  )
}
unsafe fn fullscreen(m: HMONITOR) -> bool {
  let hwnd = GetForegroundWindow();
  let mut r: RECT = zeroed();
  if hwnd.is_null() || hwnd == GetShellWindow() || GetWindowRect(hwnd, &mut r) == 0 {
    return false;
  }
  let a = screen(m).rcMonitor;
  r.left <= a.left
    && r.top <= a.top
    && r.right >= a.right
    && r.bottom >= a.bottom
    && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == 0
}
struct Tile {
  hwnd: HWND,
  b: usize,
  dpi: i32,
  cols: i32,
  cell: (i32, i32),
  monitor: HMONITOR,
  missing: bool,
}
impl Tile {
  unsafe fn place(&mut self, s: &State, displays: &[HMONITOR]) {
    let b = self.b;
    let a = s.c.0;
    let popup = b == 0;
    if (popup && s.mode == 0) || (!popup && a[b] == 0) {
      ShowWindow(self.hwnd, SW_HIDE);
      return;
    }
    let selected = a[b + 11] as usize;
    self.missing = !popup && selected > displays.len();
    self.monitor = if popup {
      MonitorFromPoint(s.anchor.unwrap(), MONITOR_DEFAULTTONEAREST)
    } else if b == DESK && s.moved.is_some() {
      MonitorFromPoint(s.moved.unwrap(), MONITOR_DEFAULTTONEAREST)
    } else if selected > 0 && !self.missing {
      displays[selected - 1]
    } else {
      MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
    };
    let info = screen(self.monitor);
    let r = info.rcWork;
    let m = info.rcMonitor;
    let vertical = b == BAR && (r.left > m.left || r.right < m.right);
    let mut dx = 96;
    let mut dy = 96;
    GetDpiForMonitor(self.monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    self.dpi = dx as i32;
    let px = |x| scale(x, dx as i32);
    let (mut w, mut h, x, y) = if popup {
      let h = px(if s.mode == PANEL { 448 } else { 90 });
      (
        px(if s.mode == PANEL { 364 } else { 316 }),
        h,
        s.anchor.unwrap().x - px(if s.mode == PANEL { 182 } else { 155 }),
        s.anchor.unwrap().y - h - px(8),
      )
    } else {
      let n = a[b + 15..b + 15 + METRICS]
        .iter()
        .filter(|&&v| v != 0)
        .count()
        .max(1) as i32;
      let size = a[b + 6] as i32;
      let mut cw = px(if a[b + 7] == 1 {
        158 + size * 20
      } else {
        92 + size * 12
      });
      let mut ch = px(26 + size * 5);
      let max_cols = ((r.right - r.left) / cw).max(1);
      let max_rows = ((r.bottom - r.top) / ch).max(1);
      self.cols = if vertical {
        1
      } else if a[b + 1] == 1 {
        n
      } else {
        1
      }
      .min(max_cols)
      .max((n + max_rows - 1) / max_rows);
      let rows = (n + self.cols - 1) / self.cols;
      cw = cw.min((r.right - r.left) / self.cols);
      ch = ch.min((r.bottom - r.top) / rows);
      self.cell = (cw, ch);
      let w = cw * self.cols;
      let h = ch * rows;
      let off = px(a[b + 13] as i32 * 16 + 4);
      let pos = a[b + 12];
      let left = matches!(pos, 1 | 3) || (pos == 0 && b == BAR && r.left > m.left);
      let top = matches!(pos, 1 | 2) || (pos == 0 && (b == DESK || r.top > m.top));
      let (x, y) = if let Some(p) = s.moved.filter(|_| b == DESK) {
        (p.x, p.y)
      } else {
        (
          if left {
            r.left + off
          } else {
            r.right - w - off
          },
          if top { r.top + off } else { r.bottom - h - off },
        )
      };
      (w, h, x, y)
    };
    w = w.min(r.right - r.left);
    h = h.min(r.bottom - r.top);
    let (x, y) = fit(r, x, y, w, h);
    let flags = WS_EX_TOOLWINDOW
      | WS_EX_LAYERED
      | if !popup && a[b + 2] != 0 {
        WS_EX_TRANSPARENT
      } else {
        0
      }
      | if !popup || s.mode == HOVER {
        WS_EX_NOACTIVATE
      } else {
        0
      };
    SetWindowLongW(self.hwnd, GWL_EXSTYLE, flags as i32);
    SetLayeredWindowAttributes(
      self.hwnd,
      0,
      if popup {
        255
      } else {
        [255, 230, 192, 153][a[b + 5] as usize]
      },
      LWA_ALPHA,
    );
    SetWindowPos(
      self.hwnd,
      if popup || a[b + 3] != 0 {
        HWND_TOPMOST
      } else {
        HWND_NOTOPMOST
      },
      x,
      y,
      w,
      h,
      SWP_NOACTIVATE,
    );
    if popup {
      ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
      if s.mode == PANEL {
        SetForegroundWindow(self.hwnd);
        SetFocus(self.hwnd);
      }
    }
  }
  unsafe fn paint(&self, s: &State) {
    let b = self.b;
    let a = s.c.0;
    if b == 0 && s.mode == 0 || b != 0 && a[b] == 0 {
      return;
    }
    if b != 0 {
      let hidden = fullscreen(self.monitor);
      if hidden == (IsWindowVisible(self.hwnd) != 0) {
        ShowWindow(self.hwnd, if hidden { SW_HIDE } else { SW_SHOWNA });
      }
      if hidden {
        return;
      }
    }
    let mut r: RECT = zeroed();
    GetClientRect(self.hwnd, &mut r);
    let out = GetDC(self.hwnd);
    let dc = CreateCompatibleDC(out);
    let bmp = CreateCompatibleBitmap(out, r.right, r.bottom);
    let old = SelectObject(dc, bmp);
    let px = |x| scale(x, self.dpi);
    let font = CreateFontW(
      -px(if b == 0 { 14 } else { 11 + 2 * a[b + 6] as i32 }),
      0,
      0,
      0,
      400,
      0,
      0,
      0,
      1,
      0,
      0,
      5,
      0,
      if b == 0 {
        w!("Segoe UI")
      } else {
        [w!("Segoe UI"), w!("Consolas"), w!("Arial")][a[b + 14] as usize]
      },
    );
    let prev = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    let fill = |x, y, w, h, color| {
      SetDCBrushColor(dc, color);
      FillRect(
        dc,
        &RECT {
          left: x,
          top: y,
          right: x + w,
          bottom: y + h,
        },
        GetStockObject(DC_BRUSH),
      );
    };
    let label = |x, y, width, height, text: &str, color, align| {
      SetTextColor(dc, color);
      DrawTextW(
        dc,
        info::wide(text).as_ptr(),
        -1,
        &mut RECT {
          left: x,
          top: y,
          right: x + width,
          bottom: y + height,
        },
        DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS | align,
      );
    };
    let ink = 0x392a22;
    fill(0, 0, r.right, r.bottom, 0xfcf9f6);
    if b == 0 && s.mode == PANEL {
      let bold = CreateFontW(
        -px(20),
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Segoe UI"),
      );
      fill(px(16), px(17), px(24), px(24), ink);
      for i in 0..3 {
        for j in 0..3 {
          fill(
            px(19 + 7 * i),
            px(20 + 7 * j),
            px(4),
            px(4),
            if i == 2 { 0xffaa44 } else { 0xffffff },
          )
        }
      }
      label(
        px(54),
        px(8),
        px(275),
        px(22),
        "TrayPulse Toolkit",
        ink,
        DT_LEFT,
      );
      let version = format!("v{}", about::version());
      label(
        px(54),
        px(29),
        px(275),
        px(20),
        if s.paused { "Updates paused" } else { &version },
        0x806858,
        DT_LEFT,
      );
      for (j, (i, col, shade)) in [
        (0, 0xe49800, 0xfbf3e0),
        (1, 0xff614f, 0xffeeee),
        (2, 0x6048e3, 0xf1ebff),
        (8, 0x408e07, 0xebf6e7),
      ]
      .iter()
      .copied()
      .enumerate()
      {
        let x = px(12 + (j % 2) as i32 * 174);
        let y = px(61 + (j / 2) as i32 * 100);
        let width = px(166);
        fill(x, y, width, px(93), 0xefeae7);
        fill(x + 1, y + 1, width - 2, px(93) - 2, 0xffffff);
        fill(x + px(12), y + px(16), px(7), px(7), col);
        let title = if i == 8 {
          format!("Network  ↑ {}", value(9, s.values[9], true))
        } else {
          NAMES[i].into()
        };
        label(
          x + px(24),
          y + px(6),
          width - px(30),
          px(26),
          &title,
          0x795d4c,
          DT_LEFT,
        );
        SelectObject(dc, bold);
        let mut v = value(i, s.values[i], true);
        if i == 8 {
          v.insert_str(0, "↓ ")
        }
        label(
          x + px(12),
          y + px(31),
          width - px(16),
          px(28),
          &v,
          if s.colors[i] == 0 { ink } else { s.colors[i] },
          DT_LEFT,
        );
        SelectObject(dc, font);
        let oldpen = SelectObject(dc, GetStockObject(DC_PEN));
        SetDCPenColor(dc, col);
        let peak = if i == 8 {
          (*s.series[i].iter().max().unwrap()).max(1) as i32
        } else {
          100
        };
        let mut last = y + px(90);
        for (n, v) in s.series[i].iter().enumerate() {
          let yy = y + px(90) - px(27) * (*v as i32) / peak;
          let a = x + 1 + (width - 2) * n as i32 / 32;
          let z = x + 1 + (width - 2) * (n + 1) as i32 / 32;
          fill(a, yy, z - a, y + px(92) - yy, shade);
          MoveToEx(dc, a, last, null_mut());
          LineTo(dc, z, yy);
          last = yy;
        }
        SelectObject(dc, oldpen);
      }
      DeleteObject(bold);
      label(px(16), px(263), px(220), px(25), "Busiest", ink, DT_LEFT);
      label(px(273), px(263), px(74), px(25), "CPU", ink, DT_RIGHT);
      if s.busy.rows.is_empty() {
        label(
          px(16),
          px(293),
          px(320),
          px(23),
          "Waiting for CPU activity…",
          ink,
          DT_LEFT,
        )
      }
      for (i, (name, cpu)) in s.busy.rows.iter().enumerate() {
        let y = px(289 + 31 * i as i32);
        label(px(16), y, px(240), px(30), name, ink, DT_LEFT);
        label(
          px(264),
          y,
          px(83),
          px(30),
          &format!("{cpu:.1}%"),
          ink,
          DT_RIGHT,
        )
      }
      fill(0, px(393), r.right, 1, 0xe6e4e1);
      for (i, name) in [
        "Open TrayPulse",
        if s.paused { "Resume" } else { "Pause" },
        "Settings",
        "Menu",
        "Exit",
      ]
      .iter()
      .enumerate()
      {
        let x = px([10, 126, 192, 258, 312][i]);
        let width = px([114, 64, 64, 52, 42][i]);
        let active = s.buttons == i;
        fill(
          x,
          px(403),
          width,
          px(34),
          if active { 0xc56b02 } else { 0xffffff },
        );
        label(
          x,
          px(403),
          width,
          px(34),
          name,
          if active { 0xffffff } else { ink },
          DT_CENTER,
        )
      }
    } else if b == 0 {
      label(
        px(14),
        0,
        px(280),
        px(34),
        "TrayPulse    ·    System activity",
        ink,
        DT_LEFT,
      );
      for (i, x) in [(0, 12), (1, 162)] {
        let x = px(x);
        fill(x, px(36), px(141), px(44), 0xffffff);
        label(
          x + px(6),
          px(36),
          px(133),
          px(42),
          &format!("{}   {}", NAMES[i], value(i, s.values[i], true)),
          if s.colors[i] == 0 { ink } else { s.colors[i] },
          DT_LEFT,
        );
        fill(
          x,
          px(77),
          px(141) * s.series[i][31] as i32 / 100,
          px(3),
          [0xe78412, 0xdb5b82][i],
        );
      }
    } else {
      let accent = TINT[a[b + 10] as usize];
      let tint = (accent & 0xff00) | ((accent & 255) << 16) | (accent >> 16);
      let (w, h) = self.cell;
      for (j, i) in (0..METRICS).filter(|i| a[b + 15 + i] != 0).enumerate() {
        let x = j as i32 % self.cols * w;
        let y = j as i32 / self.cols * h;
        let color = if s.colors[i] == 0 { tint } else { s.colors[i] };
        let share = w * s.series[i][31] as i32 / 100;
        fill(x + 1, y + 1, w - 2, h - 2, 0xffffff);
        match a[b + 4] {
          1 => {
            for (n, v) in s.series[i].iter().enumerate() {
              let dy = *v as i32 * (h - 4) / 100;
              fill(x + n as i32 * w / 32, y + h - 3 - dy, w / 32, dy, 0xfbeee0)
            }
          }
          2 => fill(x, y, share, h, 0xfbeee0),
          3 => {
            let brush = GetStockObject(DC_BRUSH);
            let prev = SelectObject(dc, brush);
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(dc, 0xfbeee0);
            RoundRect(dc, x + 2, y + 2, x + w - 2, y + h - 2, h, h);
            SelectObject(dc, pen);
            SelectObject(dc, prev);
          }
          _ => (),
        }
        if a[b + 7] != 0 {
          label(
            x + px(5),
            y,
            w / 2,
            h,
            if self.missing && j == 0 {
              "Primary*"
            } else {
              NAMES[i]
            },
            ink,
            DT_LEFT,
          )
        }
        label(
          x + px(4),
          y,
          w - px(9),
          h,
          &value(i, s.values[i], a[b + 8] != 0),
          color,
          DT_RIGHT,
        );
        if a[b + 9] != 0 {
          fill(x, y + h - px(2), share, px(2), color)
        }
      }
    }
    BitBlt(out, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, prev);
    DeleteObject(font);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(self.hwnd, out);
  }
}

unsafe fn open(settings: bool) {
  let h = FindWindowW(w!("TrayPulseProcesses"), null());
  if h.is_null() {
    if let Ok(exe) = std::env::current_exe() {
      let _ = std::process::Command::new(exe)
        .arg(if settings {
          "--components"
        } else {
          "--standard"
        })
        .spawn();
    }
  } else {
    if IsIconic(h) != 0 || IsWindowVisible(h) == 0 {
      ShowWindow(h, SW_RESTORE);
    }
    SetForegroundWindow(h);
    if settings {
      PostMessageW(h, SETTINGS, 0, 0);
    }
  }
}
unsafe fn action(s: &mut State, tiles: &[Tile], hwnd: HWND, lp: isize) {
  let Some(t) = tiles.iter().find(|t| t.hwnd == hwnd) else {
    return;
  };
  let msg = (lp >> 16) as u32;
  let key = lp as u16;
  if t.b != 0 {
    if msg == WM_RBUTTONUP {
      let menu = CreatePopupMenu();
      let mut p = zeroed();
      GetCursorPos(&mut p);
      for (i, name) in ["Quick panel", "Components", "Hide monitor"]
        .iter()
        .enumerate()
      {
        AppendMenuW(menu, 0, i + 1, info::wide(name).as_ptr());
      }
      let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, hwnd, null());
      DestroyMenu(menu);
      match cmd {
        1 => {
          PostMessageW(GetWindow(hwnd, GW_OWNER), PANEL, 0, 0);
        }
        2 => open(true),
        3 => {
          let mut c = Config::read();
          c.0[t.b] = 0;
          if c.save() && !tray().is_null() {
            PostMessageW(tray(), APPLY, 0, 0);
          }
        }
        _ => (),
      }
    } else if msg == WM_LBUTTONDOWN && t.b == DESK && s.c.0[LOCK] == 0 {
      let mut p: POINT = zeroed();
      GetCursorPos(&mut p);
      if DragDetect(hwnd, p) != 0 {
        SendMessageW(
          hwnd,
          WM_NCLBUTTONDOWN,
          HTCAPTION as usize,
          ((p.y as isize) << 16) | (p.x as u16 as isize),
        );
      } else {
        PostMessageW(GetWindow(hwnd, GW_OWNER), PANEL, 0, 0);
      }
    } else if msg == WM_LBUTTONUP && (t.b == BAR || s.c.0[LOCK] != 0) {
      PostMessageW(GetWindow(hwnd, GW_OWNER), PANEL, 0, 0);
    }
    return;
  }
  if msg == WM_KEYDOWN {
    match key {
      VK_ESCAPE => {
        s.hide();
        return;
      }
      VK_LEFT | VK_UP => {
        s.buttons = (s.buttons + 4) % 5;
        return;
      }
      VK_RIGHT | VK_DOWN | VK_TAB => {
        s.buttons = (s.buttons + 1) % 5;
        return;
      }
      VK_RETURN | VK_SPACE => (),
      _ => return,
    }
  } else if msg == WM_LBUTTONUP {
    if s.mode == HOVER {
      PostMessageW(GetWindow(hwnd, GW_OWNER), PANEL, 0, 0);
      return;
    }
    let mut p = zeroed();
    GetCursorPos(&mut p);
    ScreenToClient(hwnd, &mut p);
    let (x, y) = (p.x * 96 / t.dpi, p.y * 96 / t.dpi);
    if !(403..437).contains(&y) || !(10..354).contains(&x) {
      return;
    }
    s.buttons = [126, 192, 258, 312].partition_point(|&n| n <= x)
  } else {
    return;
  }
  if s.buttons == 1 {
    s.paused = !s.paused;
    return;
  }
  s.hide();
  match s.buttons {
    0 => open(false),
    2 => open(true),
    i => {
      let h = tray();
      if !h.is_null() {
        PostMessageW(h, if i == 3 { MENU } else { WM_CLOSE }, 0, 0);
      }
    }
  }
}
pub unsafe fn run(mode: &str) {
  let event = match mode {
    "--hover" => HOVER,
    "--panel" => PANEL,
    _ => APPLY,
  };
  let guard = CreateMutexW(null(), 0, w!("Local\\TrayPulseWidgets"));
  if guard.is_null() {
    return;
  }
  if GetLastError() == ERROR_ALREADY_EXISTS {
    let h = FindWindowW(w!("TrayPulseWidgets"), null());
    if !h.is_null() {
      PostMessageW(h, event, 0, 0);
    }
    CloseHandle(guard);
    return;
  }
  SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
  let instance = GetModuleHandleW(null());
  let mut class = WNDCLASSW {
    lpfnWndProc: Some(proc),
    hInstance: instance,
    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
    lpszClassName: w!("TrayPulseWidgets"),
    ..zeroed()
  };
  RegisterClassW(&class);
  let host = CreateWindowExW(
    WS_EX_TOOLWINDOW,
    class.lpszClassName,
    null(),
    WS_POPUP,
    0,
    0,
    0,
    0,
    null_mut(),
    null_mut(),
    instance,
    null(),
  );
  if host.is_null() {
    CloseHandle(guard);
    return;
  }
  class.lpszClassName = w!("TrayPulseMonitor");
  RegisterClassW(&class);
  let mut tiles = [DESK, BAR, 0].map(|b| {
    let hwnd = CreateWindowExW(
      WS_EX_TOOLWINDOW,
      class.lpszClassName,
      null(),
      WS_POPUP,
      0,
      0,
      0,
      0,
      host,
      null_mut(),
      instance,
      null(),
    );

    Tile {
      hwnd,
      b,
      dpi: 96,
      cols: 1,
      cell: (0, 0),
      monitor: null_mut(),
      missing: false,
    }
  });
  if tiles.iter().any(|t| t.hwnd.is_null()) {
    DestroyWindow(host);
    CloseHandle(guard);
    return;
  }
  let mut s = State {
    c: Config::read(),
    ..Default::default()
  };
  let mut displays = vec![];
  let mut msg: MSG = zeroed();
  PostMessageW(host, event, 0, 0);
  SetTimer(host, 1, 1000, None);
  while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
    if msg.hwnd != host {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
      continue;
    }
    let old = s.mode;
    let mut layout = false;
    let mut sample = false;
    match msg.message {
      APPLY => {
        let c = Config::read();
        if c.0[DESK + 11..=DESK + 13] != s.c.0[DESK + 11..=DESK + 13] {
          s.moved = None
        }
        s.c = c;
        s.levels = Default::default();
        layout = true;
        sample = true
      }
      PANEL | HOVER => {
        if msg.message == HOVER && s.mode != 0 {
          continue;
        }
        if msg.message == PANEL && s.mode == PANEL {
          s.hide()
        } else {
          let mut p = zeroed();
          GetCursorPos(&mut p);
          s.anchor = Some(p);
          s.mode = msg.message;
          s.since = GetTickCount64();
          s.buttons = 0;
          layout = true;
          sample = true
        }
      }
      MOVE => {
        let mut r: RECT = zeroed();
        GetWindowRect(msg.wParam as HWND, &mut r);
        s.moved = Some(POINT {
          x: r.left,
          y: r.top,
        });
        layout = true
      }
      ACTION => action(&mut s, &tiles, msg.wParam as HWND, msg.lParam),
      DISMISS => s.hide(),
      LAYOUT | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => layout = true,
      REDRAW => (),
      WM_TIMER => {
        if s.mode == HOVER {
          let mut p: POINT = zeroed();
          GetCursorPos(&mut p);
          let a = s.anchor.unwrap();
          if (p.x - a.x).abs() > 32 || (p.y - a.y).abs() > 32 || GetTickCount64() - s.since > 6000 {
            s.hide()
          }
        }
        sample = true
      }
      WM_CLOSE => break,
      _ => {
        DispatchMessageW(&msg);
        continue;
      }
    }
    if tray().is_null() || (s.mode == 0 && s.c.0[DESK] == 0 && s.c.0[BAR] == 0) {
      break;
    }
    if layout || old != s.mode {
      displays.clear();
      EnumDisplayMonitors(
        null_mut(),
        null(),
        Some(display),
        (&mut displays as *mut Vec<HMONITOR>) as isize,
      );
      for t in &mut tiles {
        t.place(&s, &displays)
      }
    }
    if sample && s.paused {
      continue;
    }
    if sample {
      s.sample()
    }
    for t in &tiles {
      t.paint(&s)
    }
  }
  DestroyWindow(host);
  CloseHandle(guard);
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn only_selected_monitors_start_extended_sampling() {
    let mut s = State::default();
    unsafe { s.sample() }
    assert!(s.sampler.is_none());
    assert!(s.busy.buffer.is_empty());
    s.c.0[DESK + 17] = 1;
    unsafe { s.sample() }
    assert!(s.sampler.is_none());
    s.mode = PANEL;
    unsafe { s.sample() }
    assert!(!s.busy.buffer.is_empty());
    s.hide();
    assert_eq!(s.busy.buffer.capacity(), 0);
  }
  #[test]
  #[ignore = "briefly shows disposable Win32 monitors on the interactive desktop"]
  fn native_placement_and_cleanup() {
    unsafe {
      let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
      let mut s = State::default();
      for b in [DESK, BAR] {
        let hwnd = CreateWindowExW(
          WS_EX_TOOLWINDOW,
          w!("STATIC"),
          null(),
          WS_POPUP,
          0,
          0,
          0,
          0,
          null_mut(),
          null_mut(),
          GetModuleHandleW(null()),
          null(),
        );
        assert!(!hwnd.is_null());
        let mut t = Tile {
          hwnd,
          b,
          dpi: 96,
          cols: 1,
          cell: (0, 0),
          monitor: null_mut(),
          missing: false,
        };
        s.c.0[b] = 1;
        s.c.0[b + 2] = 1;
        s.c.0[b + 11] = 8;
        s.c.0[b + 15..b + 15 + METRICS].fill(1);
        for style in 0..=3 {
          s.c.0[b + 4] = style;
          t.place(&s, &[]);
          t.paint(&s);
          assert!(t.missing);
          let work = screen(t.monitor).rcWork;
          let mut r = zeroed();
          assert_ne!(GetWindowRect(hwnd, &mut r), 0);
          assert!(
            r.left >= work.left
              && r.top >= work.top
              && r.right <= work.right
              && r.bottom <= work.bottom
          );
          assert!(r.right > r.left && r.bottom > r.top);
          assert_ne!(
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
            0
          );
        }
        s.c.0[b] = 0;
        t.place(&s, &[]);
        assert_eq!(IsWindowVisible(hwnd), 0);
        assert_ne!(DestroyWindow(hwnd), 0);
      }
      SetThreadDpiAwarenessContext(previous);
    }
  }
  #[test]
  fn negative_display_and_overflow() {
    let r = RECT {
      left: -1920,
      top: 0,
      right: 0,
      bottom: 1040,
    };
    assert_eq!(fit(r, -50, 1000, 320, 100), (-320, 940));
    assert_eq!(fit(r, -3000, -10, 2000, 1500), (-1920, 0));
  }
}
