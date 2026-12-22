//! Remember where the window was: position, size, monitor and maximized state.
use super::*;
use windows_sys::Win32::System::Registry::*;

const NAME: *const u16 = w!("Window");
/// Enough of the title bar to grab, in pixels.
const GRIP: i32 = 100;

fn overlap(a: &RECT, b: &RECT) -> (i32, i32) {
  (
    a.right.min(b.right) - a.left.max(b.left),
    a.bottom.min(b.bottom) - a.top.max(b.top),
  )
}

/// Keep a saved position while its title bar can be reached on one of the
/// monitors' `works` areas. Otherwise center the window on the first one.
fn fit(saved: RECT, works: &[RECT]) -> RECT {
  let title = RECT {
    bottom: saved.top + 40,
    ..saved
  };
  let reachable = |work: &RECT| {
    let (w, h) = overlap(&title, work);
    w >= GRIP && h >= 20
  };
  if works.is_empty() || works.iter().any(reachable) {
    return saved;
  }
  center(saved.right - saved.left, saved.bottom - saved.top, works[0])
}

fn center(width: i32, height: i32, work: RECT) -> RECT {
  let width = width.min(work.right - work.left);
  let height = height.min(work.bottom - work.top);
  let left = (work.left + work.right - width) / 2;
  let top = (work.top + work.bottom - height) / 2;
  RECT {
    left,
    top,
    right: left + width,
    bottom: top + height,
  }
}

unsafe fn monitor(handle: HMONITOR) -> MONITORINFO {
  let mut info = MONITORINFO {
    cbSize: size_of::<MONITORINFO>() as u32,
    ..zeroed()
  };
  GetMonitorInfoW(handle, &mut info);
  info
}

unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, works: LPARAM) -> BOOL {
  (*(works as *mut Vec<RECT>)).push(monitor(handle).rcWork);
  1
}

/// Where to open the window, and whether to maximize it.
pub unsafe fn load() -> (RECT, bool) {
  let mut data = [0i32; 5];
  let mut size = size_of_val(&data) as u32;
  let code = RegGetValueW(
    HKEY_CURRENT_USER,
    preferences::PATH,
    NAME,
    RRF_RT_REG_BINARY,
    null_mut(),
    data.as_mut_ptr().cast(),
    &mut size,
  );
  let [left, top, right, bottom, maximized] = data;
  let saved = RECT {
    left,
    top,
    right,
    bottom,
  };
  let known = code == 0
    && size as usize == size_of_val(&data)
    && right.saturating_sub(left) > 200
    && bottom.saturating_sub(top) > 200;
  if !known {
    let work = monitor(MonitorFromPoint(zeroed(), MONITOR_DEFAULTTOPRIMARY)).rcWork;
    let dpi = GetDpiForSystem() as i32;
    return (center(scale(1280, dpi), scale(800, dpi), work), false);
  }
  let nearest = MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST);
  let mut works = vec![monitor(nearest).rcWork];
  EnumDisplayMonitors(
    null_mut(),
    null(),
    Some(collect),
    &mut works as *mut Vec<RECT> as LPARAM,
  );
  (fit(saved, &works), maximized != 0)
}

/// Open at the default size and place next time.
pub unsafe fn forget() {
  RegDeleteKeyValueW(HKEY_CURRENT_USER, preferences::PATH, NAME);
}

pub unsafe fn save(hwnd: HWND) {
  let mut place = WINDOWPLACEMENT {
    length: size_of::<WINDOWPLACEMENT>() as u32,
    ..zeroed()
  };
  if GetWindowPlacement(hwnd, &mut place) == 0 {
    return;
  }
  let minimized = IsIconic(hwnd) != 0;
  let maximized = IsZoomed(hwnd) != 0 || minimized && place.flags & WPF_RESTORETOMAXIMIZED != 0;
  let mut r = place.rcNormalPosition;
  if !minimized && !maximized {
    GetWindowRect(hwnd, &mut r);
  } else {
    // The normal position is relative to the work area, and a maximized window
    // may since have moved to another monitor.
    let from = monitor(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST));
    let to = if maximized && !minimized {
      monitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))
    } else {
      from
    };
    OffsetRect(
      &mut r,
      to.rcWork.left - from.rcMonitor.left,
      to.rcWork.top - from.rcMonitor.top,
    );
  }
  let data = [r.left, r.top, r.right, r.bottom, i32::from(maximized)];
  RegSetKeyValueW(
    HKEY_CURRENT_USER,
    preferences::PATH,
    NAME,
    REG_BINARY,
    data.as_ptr().cast(),
    size_of_val(&data) as u32,
  );
}

#[cfg(test)]
mod tests {
  use super::*;
  fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
      left,
      top,
      right,
      bottom,
    }
  }
  fn sides(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
  }

  #[test]
  fn a_saved_position_is_kept_only_while_its_monitor_is_connected() {
    let main = rect(0, 0, 1920, 1040);
    let second = rect(1920, 6, 3840, 1158);
    let saved = rect(2100, 100, 3380, 900);
    assert_eq!(sides(fit(saved, &[main, second])), sides(saved));
    assert_eq!(sides(fit(saved, &[main])), [320, 120, 1600, 920]);
    // Snapped windows reach a few pixels past the screen edge.
    let snapped = rect(-7, 0, 967, 1047);
    assert_eq!(sides(fit(snapped, &[main])), sides(snapped));
    let huge = rect(5000, 5000, 9000, 9000);
    assert_eq!(sides(fit(huge, &[main])), sides(main));
  }
}
