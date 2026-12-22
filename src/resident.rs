use super::*;
use components::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
thread_local! {
  pub static CONFIG: Cell<Config> = Cell::new(Config::default());
  static WARN: Cell<[Warning; 2]> = Cell::new([Warning::default(); 2]);
  static COLOR: Cell<[u8; 2]> = const { Cell::new([0; 2]) };
  static HISTORY: Cell<[[u32; 6]; 2]> = const { Cell::new([[0; 6]; 2]) };
  static LAST: Cell<u64> = const { Cell::new(0) };
}
pub unsafe fn widget() -> HWND {
  FindWindowW(windows_sys::core::w!("TrayPulseWidgets"), null())
}
pub unsafe fn send(hwnd: HWND, msg: u32) {
  let target = widget();
  if !target.is_null() {
    PostMessageW(target, msg, 0, 0);
    return;
  }
  let arg = match msg {
    PANEL => "panel",
    HOVER => "hover",
    _ => "monitors",
  };
  if !std::env::current_exe().is_ok_and(|p| {
    let exe = p.with_file_name("traypulse-processes.exe");
    exe.is_file() && start_process(wide(&format!("\"{}\" --{arg}", exe.display())))
  }) {
    if msg == PANEL {
      show_menu(hwnd)
    } else if msg == APPLY {
      notify(
        hwnd,
        "Monitors unavailable",
        "Install the Win32 Processes companion beside TrayPulse.",
      )
    }
  }
}
pub unsafe fn hover(hwnd: HWND) {
  let now = GetTickCount64();
  if CONFIG.get().0[CARD] != 0 && now - LAST.get() > 1200 {
    LAST.set(now);
    send(hwnd, HOVER)
  }
}
unsafe fn shortcut(hwnd: HWND, id: i32, key: u32) -> bool {
  key == 0 || RegisterHotKey(hwnd, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, key) != 0
}
#[cfg(test)]
#[test]
fn shortcut_conflicts_leave_the_first_registration_intact() {
  unsafe {
    let hwnd = null_mut();
    if shortcut(hwnd, 3, 0x86) {
      let conflict = shortcut(hwnd, 4, 0x86);
      if conflict {
        UnregisterHotKey(hwnd, 4);
      }
      assert_ne!(UnregisterHotKey(hwnd, 3), 0);
      assert!(!conflict)
    }
  }
}
pub unsafe fn apply(hwnd: HWND) {
  let c = Config::read();
  let initial = SHOWN_MEM.get() == u32::MAX && SHOWN_CPU.get() == u32::MAX;
  let old = CONFIG.replace(c);
  if initial || old.0[HOLD..DESK] != c.0[HOLD..DESK] {
    WARN.set([Warning::default(); 2]);
  }
  if initial || old.0[KEY] != c.0[KEY] {
    UnregisterHotKey(hwnd, 2);
    let key = [0, 27, 80, 84, 81][c.0[KEY] as usize];
    if !shortcut(hwnd, 2, key) {
      MessageBoxW(
        hwnd,
        windows_sys::core::w!(
          "The quick panel shortcut is already in use. Choose another shortcut in Components."
        ),
        windows_sys::core::w!("TrayPulse"),
        MB_ICONWARNING,
      );
    }
  }
  if initial || old.0[..2] != c.0[..2] {
    add_icons(hwnd)
  } else if old.0[STYLE] != c.0[STYLE] {
    if c.0[CPU_ICON] != 0 {
      show(hwnd, &CPU, NIM_MODIFY, SHOWN_CPU.get())
    }
    if c.0[RAM_ICON] != 0 {
      show(hwnd, &MEM, NIM_MODIFY, SHOWN_MEM.get())
    }
  }
  if c.0[DESK] != 0 || c.0[BAR] != 0 || !widget().is_null() {
    send(hwnd, APPLY)
  }
}
pub fn update(
  hwnd: HWND,
  gauge: &Gauge,
  index: usize,
  value: u32,
  previous: &'static std::thread::LocalKey<Cell<u32>>,
) {
  let c = CONFIG.get();
  if c.0[index] == 0 {
    return;
  }
  let mut w = WARN.get();
  let level = w[index].update(&c, index, value as f64, unsafe { GetTickCount64() });
  WARN.set(w);
  let mut color = COLOR.get();
  if previous.replace(value) == value && level == color[index] {
    return;
  }
  color[index] = level;
  COLOR.set(color);
  let mut history = HISTORY.get();
  history[index].rotate_left(1);
  history[index][5] = value;
  HISTORY.set(history);
  show(hwnd, gauge, NIM_MODIFY, value);
}
pub fn icon(g: &Gauge, v: u32) -> HICON {
  let i = usize::from(g.label == "Memory");
  let style = CONFIG.get().0[STYLE];
  let level = COLOR.get()[i];
  let color = match level {
    1 => AMBER,
    2 => RED,
    _ => level_color(v, g.levels),
  };
  let solid = [(u32::MAX, color)];
  let levels = if level == 0 { g.levels } else { &solid };
  match style {
    0 => (g.draw)(v, levels),
    3 => pie_icon(v, levels),
    _ => {
      let size = tray_size();
      let history = HISTORY.get()[i];
      let digits = [
        0x7b6f, 0x2492, 0x73e7, 0x73cf, 0x5bc9, 0x79cf, 0x79ef, 0x7249, 0x7bef, 0x7bcf,
      ];
      make_icon(size, |x, y| {
        let (x, y) = (x * 12 / size, y * 12 / size);
        let on = match style {
          1 => x % 4 < 3 && y % 4 < 3,
          2 => x % 2 == 0 && (12 - y) * 100 <= 12 * history[x / 2].max(9) as usize,
          4 => {
            let d = [v / 100, v / 10 % 10, v % 10];
            let x = x
              + if v < 10 {
                4
              } else if v < 100 {
                2
              } else {
                0
              };
            (1..11).contains(&y)
              && x < 12
              && x % 4 < 3
              && (x >= 8 || (x >= 4 && v >= 10) || v == 100)
              && digits[d[x / 4] as usize] & (1 << (14 - ((y - 1) / 2 * 3 + x % 4))) != 0
          }
          _ => {
            let stride = (v / 5 % 5) as usize;
            (y < 3 && (6..9).contains(&x))
              || ((3..7).contains(&y) && (10 - y..13 - y).contains(&x))
              || (y == 4 && (2..11).contains(&x))
              || (y >= 7
                && (x.abs_diff(5) <= 1 + (y - 7) * stride / 4
                  && x.abs_diff(5) >= (y - 7) * stride / 4))
          }
        };
        on.then_some(color)
      })
    }
  }
}
