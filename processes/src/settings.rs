use super::*;
use preferences::*;
use std::cell::Cell;
use windows_sys::Win32::{
  System::Registry::*,
  UI::Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER},
};
mod language;
mod transfer;
pub use language::{rtl, tr};
pub const ACTION: u32 = WM_APP + 111;
pub const CAPTURE: u32 = ACTION + 1;
pub const FIRST: usize = 2000;
pub const NAV: usize = 1900;
const AUTO: usize = 27;
const RELEASES: *const u16 = w!("https://github.com/rahimalizada/traypulse-toolkit/releases");
const KEY_HELP: &str = "Ctrl+1–8    Switch pages\nCtrl+F    Search\nTab / Shift+Tab    Move focus\n↑ ↓    Navigate settings\nPage Up / Down    Scroll\nEnter / Space    Choose\nEsc    Clear search or cancel recording\nDelete    Remove the recorded shortcut\n\nRight-click a table row for actions. Drag column dividers to resize.";
const HELP: usize = 28;
const IMPORT: usize = 29;
const EXPORT: usize = 30;
const RESET: usize = 31;
const DATA: usize = 32;
const AI: usize = 33;
const RULES: usize = 34;
const UPDATE: usize = 35;
const GPU: usize = 36;
const TRAY: usize = 37;
const RESET_STYLE: usize = 38;
const KEYS: &[&[usize]] = &[
  &[
    LANGUAGE,
    THEME,
    SIDE,
    SCALE,
    SIZE,
    FONT,
    MONO,
    OVERVIEW,
    SYSTEM,
    ACCENT,
    REGION,
    UNITS,
    CLOCK,
    BACKDROP,
    DETAIL,
    MODE,
    VISIBLE,
    RESET_STYLE,
  ],
  &[AUTO, HIDE, START, REOPEN, TRAY_RATE, TRAY],
  &[MODS, HELP],
  &[ELEVATE],
  &[MOTION, CHARTS, GPU],
  &[INTERVAL, CONNECTION, DATA],
  &[AI],
  &[RULES],
  &[UPDATE],
  &[IMPORT, EXPORT, RESET],
];
pub const PAGES: [&str; 8] = [
  "Processes",
  "Performance",
  "Services",
  "Startup",
  "Connections",
  "History",
  "Components",
  "Settings",
];
thread_local! {
  static CURRENT: Cell<Prefs> = const { Cell::new(Prefs::defaults()) };
  static REDUCED: Cell<bool> = const { Cell::new(false) };
}
pub fn family(k: usize) -> String {
  let p = CURRENT.get();
  let name = p.face(k);
  if name[0] != 0 {
    return info::string(&name);
  }
  options(k)[p.0[k] as usize].into()
}
unsafe fn choose_font(hwnd: HWND, k: usize, p: &mut Prefs) {
  use windows_sys::Win32::UI::Controls::Dialogs::*;
  let mut font: LOGFONTW = zeroed();
  for (x, v) in font.lfFaceName.iter_mut().zip(family(k).encode_utf16()) {
    *x = v
  }
  font.lfHeight = -14;
  let mut dlg = CHOOSEFONTW {
    lStructSize: size_of::<CHOOSEFONTW>() as u32,
    hwndOwner: hwnd,
    lpLogFont: &mut font,
    Flags: CF_INITTOLOGFONTSTRUCT
      | CF_SCREENFONTS
      | CF_FORCEFONTEXIST
      | CF_NOVERTFONTS
      | CF_NOSIZESEL
      | CF_NOSTYLESEL
      | if k == MONO { CF_FIXEDPITCHONLY } else { 0 },
    ..zeroed()
  };
  if ChooseFontW(&mut dlg) == 0 {
    return;
  }
  let pos = FACES + (k - FONT) * 64;
  p.0[pos..pos + 64].fill(0);
  for (i, &c) in font.lfFaceName.iter().take_while(|&&n| n != 0).enumerate() {
    p.0[pos + i * 2..pos + i * 2 + 2].copy_from_slice(&c.to_le_bytes())
  }
}
pub fn pref(i: usize) -> usize {
  CURRENT.get().0[i] as usize
}
pub fn accent() -> u32 {
  [0x167bdd, 0x6455d9, 0x00846f, 0xb74475, 0xb65a10, 0x49617a][pref(ACCENT)]
}
pub fn dpi(hwnd: HWND) -> i32 {
  unsafe {
    let d = GetDpiForWindow(hwnd) as i32;
    let mut r = zeroed();
    GetClientRect(hwnd, &mut r);
    let desired = d * (80 + pref(SCALE) as i32 * 10) / 100;
    if r.right < 1 || r.bottom < 1 {
      return desired;
    }
    desired.min(
      (r.right * 96 / (850 + rail()))
        .min(r.bottom * 96 / 500)
        .max(d * 8 / 10),
    )
  }
}
pub fn reduced() -> bool {
  REDUCED.get() || pref(MOTION) == 2
}
pub unsafe fn effects(hwnd: HWND) {
  use windows_sys::Win32::Graphics::Dwm::*;
  let mut enabled = 1i32;
  SystemParametersInfoW(
    SPI_GETCLIENTAREAANIMATION,
    0,
    (&mut enabled as *mut i32).cast(),
    0,
  );
  REDUCED.set(enabled == 0 || high_contrast());
  let effect =
    |attr, val: i32| DwmSetWindowAttribute(hwnd, attr as u32, (&val as *const i32).cast(), 4);
  effect(DWMWA_TRANSITIONS_FORCEDISABLED, i32::from(reduced()));
  let backdrop = if high_contrast() {
    1
  } else {
    [1, 2, 3][pref(BACKDROP)]
  };
  effect(DWMWA_SYSTEMBACKDROP_TYPE, backdrop);
  let margins = windows_sys::Win32::UI::Controls::MARGINS {
    cyTopHeight: if backdrop == 1 { 0 } else { 1 },
    ..zeroed()
  };
  DwmExtendFrameIntoClientArea(hwnd, &margins);
}
pub unsafe fn high_contrast() -> bool {
  use windows_sys::Win32::UI::Accessibility::*;
  let mut h = HIGHCONTRASTW {
    cbSize: size_of::<HIGHCONTRASTW>() as u32,
    ..zeroed()
  };
  SystemParametersInfoW(
    SPI_GETHIGHCONTRAST,
    h.cbSize,
    (&mut h as *mut HIGHCONTRASTW).cast(),
    0,
  ) != 0
    && h.dwFlags & HCF_HIGHCONTRASTON != 0
}
pub fn initialize() {
  CURRENT.set(Prefs::read())
}
pub fn start_page() -> &'static str {
  PAGES[pref(START)]
}
pub fn pace(connection: bool) -> u32 {
  tools::PACE[pref(if connection { CONNECTION } else { INTERVAL })]
}
pub fn region() -> usize {
  match pref(REGION) {
    0 => match language::lang() {
      1 => 1,
      2..=8 => 2,
      _ => 3,
    },
    n => n,
  }
}
pub fn date(t: &SYSTEMTIME) -> String {
  let (m, d, y) = (t.wMonth, t.wDay, t.wYear);
  match region() {
    1 => format!("{m:02}/{d:02}/{y}"),
    2 => format!("{d:02}/{m:02}/{y}"),
    3 => format!("{y}/{m:02}/{d:02}"),
    _ => format!("{y}-{m:02}-{d:02}"),
  }
}
pub fn clock(t: &SYSTEMTIME) -> String {
  let (h, m, s) = (t.wHour, t.wMinute, t.wSecond);
  if pref(CLOCK) == 2 || pref(CLOCK) == 0 && region() == 1 {
    format!(
      "{}:{m:02}:{s:02} {}",
      (h + 11) % 12 + 1,
      if h < 12 { "AM" } else { "PM" }
    )
  } else {
    format!("{h:02}:{m:02}:{s:02}")
  }
}
pub fn rail() -> i32 {
  if pref(SIDE) == 1 {
    42
  } else {
    0
  }
}
pub const ICONS: [&str; 9] = [
  "\u{e8fd}", "\u{e9d9}", "\u{e90f}", "\u{e7e8}", "\u{e968}", "\u{e81c}", "\u{e7f4}", "\u{e713}",
  "\u{e946}",
];
pub fn current_tray() -> HWND {
  unsafe {
    let t = components::tray();
    if !t.is_null() && !GetPropW(t, w!("TrayPulse.SettingsV1")).is_null() {
      t
    } else {
      null_mut()
    }
  }
}
unsafe fn confirm(hwnd: HWND, text: &str) -> bool {
  MessageBoxW(
    hwnd,
    info::wide(text).as_ptr(),
    w!("TrayPulse"),
    MB_OKCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2,
  ) == IDOK
}
unsafe fn alert(hwnd: HWND, text: &str) {
  MessageBoxW(
    hwnd,
    info::wide(text).as_ptr(),
    w!("TrayPulse"),
    MB_OK | MB_ICONINFORMATION,
  );
}
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const ENTRY: *const u16 = w!("TrayPulse Toolkit");
unsafe fn auto() -> bool {
  RegGetValueW(
    HKEY_CURRENT_USER,
    RUN,
    ENTRY,
    RRF_RT_REG_SZ,
    null_mut(),
    null_mut(),
    null_mut(),
  ) == 0
}
unsafe fn set_auto(hwnd: HWND) {
  let Ok(path) = std::env::current_exe() else {
    return;
  };
  let exe = path.with_file_name("traypulse-toolkit.exe");
  let cmd = info::wide(&format!("\"{}\"", exe.display()));
  let code = if auto() {
    if !confirm(
      hwnd,
      "Stop launching TrayPulse Toolkit at sign-in for this account?",
    ) {
      return;
    }
    RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, ENTRY)
  } else {
    if !exe.is_file() {
      alert(hwnd, "The matching tray executable is missing.");
      return;
    }
    if !confirm(
      hwnd,
      "Start the TrayPulse tray icons at sign-in for this Windows account?",
    ) {
      return;
    }
    RegSetKeyValueW(
      HKEY_CURRENT_USER,
      RUN,
      ENTRY,
      REG_SZ,
      cmd.as_ptr().cast(),
      (cmd.len() * 2) as u32,
    )
  };
  if code != 0 {
    alert(hwnd, "Windows could not change sign-in preferences.")
  }
}
pub fn title(k: usize) -> &'static str {
  match k {
    DATA => tr(5),
    AI => tr(15),
    RULES => tr(16),
    UPDATE => tr(17),
    GPU => "Graphics · Win32 GDI",
    TRAY => tr(6),
    RESET_STYLE => tr(51),
    _ => tr(20 + k),
  }
}
pub fn hint(k: usize) -> &'static str {
  match k {
    SCALE => "80–150% · limited by available window space",
    SIZE => "11–20 px · headings scale with text",
    FONT => "Interface text uses Windows font fallback",
    MONO => "Fixed-width text, paths and addresses",
    OVERVIEW => "Automatic hides the charts in short windows",
    SYSTEM => "Hide the System group in Processes",
    SIDE => "Side shows a compact vertical page rail",
    BACKDROP => "Windows 11 frame effect · solid fallback on older builds",
    REOPEN => "Choose the page when returning to the open window",
    HIDE => "Keep the window in memory until the tray exits",
    ELEVATE => "Ask via Windows only after a process access denial",
    MODS => "Open the Win32 window · Esc cancels, Delete clears",
    MOTION => "Windows accessibility preferences take priority",
    CHARTS => "History length of the live process charts",
    GPU => "Native rendering · Windows manages adapter selection",
    DATA => "Manage recording, retention and storage in History",
    AI => "Off · no AI service or remote endpoint is installed",
    RULES => "Review process watches in History · no automatic actions",
    UPDATE => "Open the installed package’s release page",
    IMPORT | EXPORT => "Excludes sign-in, permissions, shortcuts and personal data",
    RESET => "Restore Settings defaults without deleting history",
    TRAY => "Manage icons, monitors and warnings",
    VISIBLE => "Ctrl+F always opens search",
    _ => "",
  }
}
pub fn options(k: usize) -> Vec<&'static str> {
  match k {
    LANGUAGE => language::LANGUAGES.to_vec(),
    THEME => vec!["Windows", tr(52), tr(53)],
    SIDE => vec![tr(55), tr(54)],
    SCALE => vec!["80%", "90%", "100%", "110%", "120%", "130%", "140%", "150%"],
    SIZE => vec![
      "11 px", "12 px", "13 px", "14 px", "15 px", "16 px", "17 px", "18 px", "19 px", "20 px",
    ],
    FONT => vec!["Segoe UI", "Arial", "Tahoma", "Verdana", "Calibri"],
    MONO => vec!["Consolas", "Courier New", "Lucida Console"],
    OVERVIEW => vec![tr(58), tr(57), tr(56)],
    ACCENT => vec!["Blue", "Indigo", "Jade", "Rose", "Amber", "Slate"],
    REGION => vec![tr(58), "MM/DD/YYYY", "DD/MM/YYYY", "YYYY/MM/DD", "ISO 8601"],
    UNITS => vec!["1024 · KB", "1000 · kB", "1024 · KiB"],
    CLOCK => vec![tr(58), "24 h", "12 h"],
    BACKDROP => vec![tr(56), "Mica", "Acrylic"],
    START => (0..8).map(tr).collect(),
    REOPEN => vec!["Current page", title(START)],
    MOTION => vec!["Windows", "Standard", "Reduced"],
    CHARTS => vec!["60 samples", "30 samples", tr(56)],
    INTERVAL | CONNECTION => vec!["1 s", "2 s", "5 s", "500 ms"],
    TRAY_RATE => vec!["250 ms", "500 ms", "1 s", "2 s"],
    MODE => vec!["Apps", "Tree", "List"],
    VISIBLE => vec![tr(57), tr(56)],
    _ => vec![tr(56), tr(57)],
  }
}
fn shortcut_name(m: u8, k: u8) -> String {
  if k == 0 {
    return tr(56).into();
  }
  let mut keys = String::new();
  for (flag, label) in [(2, "Ctrl + "), (1, "Alt + "), (4, "Shift + ")] {
    if m & flag != 0 {
      keys += label
    }
  }
  if k >= 112 {
    keys += &format!("F{}", k - 111)
  } else {
    keys.push(k as char)
  }
  keys
}
pub struct Page {
  pub query: String,
  pub keys: Vec<(usize, usize)>,
  pub first: usize,
  pub buttons: Vec<HWND>,
  pub capture: bool,
  pub startup: bool,
  pub status: &'static str,
}
impl Page {
  pub unsafe fn new() -> Self {
    let mut p = Self {
      query: String::new(),
      keys: vec![],
      first: 0,
      buttons: vec![],
      capture: false,
      startup: auto(),
      status: "",
    };
    p.filter(String::new());
    p
  }
  pub fn filter(&mut self, q: String) {
    self.capture = false;
    self.status = "";
    self.first = 0;
    self.query = q.to_lowercase();
    self.keys.clear();
    for (i, group) in KEYS.iter().enumerate() {
      for &k in *group {
        if self.query.is_empty()
          || [tr(9 + i), title(k), hint(k)]
            .iter()
            .any(|v| v.to_lowercase().contains(&self.query))
          || self.value(k).to_lowercase().contains(&self.query)
        {
          self.keys.push((i, k))
        }
      }
    }
  }
  pub fn value(&self, k: usize) -> String {
    match k {
      FONT | MONO => family(k),
      MODS if self.capture => "Press keys…".into(),
      MODS => shortcut_name(pref(MODS) as u8, pref(KEY) as u8),
      AUTO => tr(56 + self.startup as usize).into(),
      HELP | IMPORT | EXPORT | RESET | RESET_STYLE => title(k).into(),
      GPU => "GDI".into(),
      AI => tr(56).into(),
      RULES | DATA | TRAY => "Open".into(),
      UPDATE => "Releases".into(),
      _ => options(k)[pref(k)].into(),
    }
  }
  pub fn slots(l: Layout) -> usize {
    ((l.height - FOOT - 108) / 64).max(1) as usize
  }
  pub fn bounds(l: Layout) -> (i32, i32, i32) {
    let edge = ((l.width - 1160) / 2).max(16);
    let side = (l.width / 5).clamp(186, 250);
    (edge, side, l.width - edge * 2 - side - 24)
  }
  pub unsafe fn remove(&mut self) {
    for h in self.buttons.drain(..) {
      DestroyWindow(h);
    }
  }
}

impl Window {
  pub(super) fn record_layout(&self) {
    if self.options.is_some() {
      return;
    }
    let mut p = CURRENT.get();
    let v = &self.view;
    for (i, x) in [
      (MODE, v.browser.mode),
      (INTERVAL, v.browser.interval),
      (DETAIL, v.hidden as usize),
      (SYSTEM, v.browser.hide_system as usize),
    ] {
      p.0[i] = x as u8
    }
    let mut sort = |i: usize, col: usize, desc: bool| {
      if p.0[SORT + i * 2] == 0 && col == if i == 3 { 4 } else { 0 } && !desc {
        return;
      }
      p.0[SORT + i * 2] = (col + 1) as u8;
      p.0[SORT + i * 2 + 1] = desc as u8;
    };
    sort(0, v.sort, v.desc);
    if let Some(x) = &self.services {
      sort(1, x.sort, x.desc)
    }
    if let Some(x) = &self.startup {
      sort(2, x.sort, x.desc)
    }
    if let Some(x) = &self.connection {
      sort(3, x.sort, x.desc)
    }
    if p != CURRENT.get() && p.save() {
      CURRENT.set(p)
    }
  }
  pub(super) fn restore_layout(&mut self) {
    let v = &mut self.view;
    v.browser.mode = pref(MODE);
    v.browser.interval = pref(INTERVAL);
    v.hidden = pref(DETAIL) != 0;
    v.browser.hide_system = pref(SYSTEM) != 0;
    let sort = |i: usize, len: usize, col: &mut usize, desc: &mut bool| {
      let n = pref(SORT + 2 * i);
      if n > 0 && n <= len {
        *col = n - 1;
        *desc = pref(SORT + 2 * i + 1) != 0
      }
    };
    sort(0, LABELS.len(), &mut v.sort, &mut v.desc);
    if let Some(x) = &mut self.services {
      sort(1, services::COLUMNS.len(), &mut x.sort, &mut x.desc)
    }
    if let Some(x) = &mut self.startup {
      sort(2, startup::COLUMNS.len(), &mut x.sort, &mut x.desc)
    }
    if let Some(x) = &mut self.connection {
      sort(3, connections::COLUMNS.len(), &mut x.sort, &mut x.desc)
    }
  }
  pub(super) unsafe fn preferences_layout(&mut self, hwnd: HWND) {
    let Some(p) = &mut self.options else { return };
    let l = self.layout;
    let px = |n| scale(n, self.dpi);
    let (edge, side, width) = Page::bounds(l);
    let left = if rtl() { l.width - edge - side } else { edge };
    let right = if rtl() { edge } else { edge + side + 24 };
    MoveWindow(
      self.edit,
      px(left + 26 + rail()),
      px(81),
      px(side - 36),
      px(19),
      1,
    );
    SendMessageW(
      self.edit,
      EM_SETCUEBANNER,
      1,
      info::wide(tr(19)).as_ptr() as isize,
    );
    ShowWindow(
      self.edit,
      if !p.query.is_empty() || GetFocus() == self.edit {
        SW_SHOWNA
      } else {
        SW_HIDE
      },
    );
    let slots = Page::slots(l);
    let row = ((l.height - FOOT - 117) / 10).clamp(26, 36);
    p.first = p.first.min(p.keys.len().saturating_sub(1));
    let count = 10 + slots.min(p.keys.len() - p.first);
    while p.buttons.len() > count {
      DestroyWindow(p.buttons.pop().unwrap());
    }
    for i in 0..count {
      let (id, x, y, w, h, label) = if i < 10 {
        (
          NAV + i,
          left,
          112 + row * i as i32,
          side,
          row,
          tr(9 + i).to_owned(),
        )
      } else {
        let k = p.keys[p.first + i - 10].1;
        (
          FIRST + i - 10,
          right,
          108 + 64 * (i - 10) as i32,
          width,
          64,
          format!("{}  {}  {}", title(k), p.value(k), hint(k)),
        )
      };
      if i == p.buttons.len() {
        let h = CreateWindowExW(
          0,
          w!("BUTTON"),
          null(),
          WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
          0,
          0,
          0,
          0,
          hwnd,
          id as HMENU,
          GetModuleHandleW(null()),
          null(),
        );
        p.buttons.push(h)
      }
      let hnd = p.buttons[i];
      SetWindowTextW(hnd, info::wide(&label).as_ptr());
      MoveWindow(hnd, px(x + rail()), px(y), px(w), px(h), 1);
      InvalidateRect(hnd, null(), 0);
    }
    let si = SCROLLINFO {
      cbSize: size_of::<SCROLLINFO>() as u32,
      fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
      nMin: 0,
      nMax: (p.keys.len() + slots).saturating_sub(2) as i32,
      nPage: slots as u32,
      nPos: p.first as i32,
      ..zeroed()
    };
    MoveWindow(
      self.bar,
      px(l.width - 12 + rail()),
      px(76),
      px(10),
      px(l.height - FOOT - 80),
      1,
    );
    SendMessageW(self.bar, SBM_SETSCROLLINFO, 1, &si as *const _ as isize);
    ShowWindow(
      self.bar,
      if p.keys.len() > slots {
        SW_SHOWNA
      } else {
        SW_HIDE
      },
    );
    InvalidateRect(hwnd, null(), 0);
  }
  pub(super) unsafe fn preference_scroll(&mut self, hwnd: HWND, code: i32, delta: isize) {
    let Some(p) = &mut self.options else { return };
    let slots = Page::slots(self.layout) as isize;
    let by = match code {
      SB_LINEUP => -1,
      SB_LINEDOWN => 1,
      SB_PAGEUP => -slots,
      SB_PAGEDOWN => slots,
      SB_THUMBPOSITION | SB_THUMBTRACK => {
        let mut si = SCROLLINFO {
          cbSize: size_of::<SCROLLINFO>() as u32,
          fMask: SIF_TRACKPOS,
          ..zeroed()
        };
        SendMessageW(self.bar, SBM_GETSCROLLINFO, 0, &mut si as *mut _ as isize);
        si.nTrackPos as isize - p.first as isize
      }
      SB_TOP => -(p.first as isize),
      SB_BOTTOM => p.keys.len() as isize,
      _ => delta,
    };
    p.first = p
      .first
      .saturating_add_signed(by)
      .min(p.keys.len().saturating_sub(1));
    self.preferences_layout(hwnd)
  }
  pub(super) unsafe fn preference_action(&mut self, hwnd: HWND, id: usize, lp: isize) {
    let Some(p) = &mut self.options else { return };
    let old = CURRENT.get();
    let mut next = old;
    p.status = "";
    if id != CAPTURE as usize {
      p.capture = false;
    }
    if (NAV..FIRST).contains(&id) {
      let section = id - NAV;
      if let Some(idx) = p.keys.iter().position(|v| v.0 == section) {
        p.first = idx;
        self.preferences_layout(hwnd);
        let offset = idx - self.options.as_ref().unwrap().first;
        SetFocus(GetDlgItem(hwnd, (FIRST + offset) as i32));
      }
      return;
    }
    let mut key_change = false;
    if id == CAPTURE as usize {
      if !p.capture {
        return;
      }
      p.capture = false;
      let k = lp as u8;
      let m = (lp >> 8) as u8;
      if k == VK_ESCAPE as u8 {
        self.preferences_layout(hwnd);
        return;
      }
      if k == VK_DELETE as u8 {
        next.0[MODS] = 0;
        next.0[KEY] = 0
      } else if !shortcut(m, k) {
        p.status =
          "Use Ctrl or Alt with a letter, number or F1–F11. Reserved shortcuts cannot be used.";
        self.preferences_layout(hwnd);
        return;
      } else {
        next.0[MODS] = m;
        next.0[KEY] = k
      }
      key_change = true
    } else {
      if !(FIRST..FIRST + 200).contains(&id) {
        return;
      }
      let Some(&(_, k)) = p.keys.get(p.first + id - FIRST) else {
        return;
      };
      let button = GetDlgItem(hwnd, id as i32);
      if button.is_null() {
        return;
      }
      let mut r = zeroed();
      GetWindowRect(button, &mut r);
      let mut pointer: POINT = zeroed();
      GetCursorPos(&mut pointer);
      let reset_edge = if rtl() {
        r.left + scale(83, self.dpi)
      } else {
        r.right - scale(83, self.dpi)
      };
      let reset = lp != 0
        && PtInRect(&r, pointer) != 0
        && if rtl() {
          pointer.x <= reset_edge
        } else {
          pointer.x >= reset_edge
        };
      match k {
        SCALE..=MONO if reset => {
          next.0[k] = Prefs::defaults().0[k];
          if matches!(k, FONT | MONO) {
            let face = FACES + (k - FONT) * 64;
            next.0[face..face + 64].fill(0);
          }
        }
        FONT | MONO => choose_font(hwnd, k, &mut next),
        AUTO => {
          set_auto(hwnd);
          p.startup = auto()
        }
        HELP => alert(hwnd, KEY_HELP),
        IMPORT | EXPORT => match transfer::file(hwnd, k == EXPORT, old) {
          Ok(Some(v)) => next = v,
          Ok(None) => (),
          Err(e) => alert(hwnd, e),
        },
        RESET | RESET_STYLE => {
          let question = "Reset settings? History, sign-in and components will stay unchanged.";
          if confirm(hwnd, question) {
            if k == RESET {
              next = Prefs::defaults();
              key_change = old.0[KEY] != 0
            } else {
              next.0[FACES..].fill(0);
              for &idx in KEYS[0] {
                if idx < PORTABLE {
                  next.0[idx] = Prefs::defaults().0[idx]
                }
              }
            }
          }
        }
        MODS => {
          p.capture = true;
          p.status = "Press a shortcut · Esc cancels · Delete clears";
          SetFocus(button);
        }
        DATA | RULES | TRAY => {
          SetFocus(hwnd);
          self.switch_page(hwnd, if k == TRAY { "Components" } else { "History" });
          return;
        }
        UPDATE => {
          let result = windows_sys::Win32::UI::Shell::ShellExecuteW(
            hwnd,
            w!("open"),
            RELEASES,
            null(),
            null(),
            SW_SHOWNORMAL,
          );
          if result as usize <= 32 {
            alert(hwnd, "Windows could not open the releases page.")
          }
        }
        AI | GPU => alert(hwnd, hint(k)),
        _ => {
          let choices = options(k);
          let cursor = pointer;
          let width = scale(if k == THEME { 226 } else { 122 }, self.dpi);
          let left = if rtl() {
            r.left + scale(15, self.dpi)
          } else {
            r.right - scale(15, self.dpi) - width
          };
          if matches!(k, THEME | SIDE)
            && lp != 0
            && (left..left + width).contains(&cursor.x)
            && (r.top..r.bottom).contains(&cursor.y)
          {
            next.0[k] = ((cursor.x - left) * choices.len() as i32 / width) as u8;
          } else if choices.len() == 2 {
            next.0[k] ^= 1
          } else {
            let menu = CreatePopupMenu();
            if menu.is_null() {
              return;
            }
            for (i, s) in choices.iter().enumerate() {
              AppendMenuW(
                menu,
                if pref(k) == i { MF_CHECKED } else { 0 },
                i + 1,
                info::wide(s).as_ptr(),
              );
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, 0, 100, info::wide(tr(51)).as_ptr());
            let n = TrackPopupMenu(
              menu,
              TPM_RETURNCMD | TPM_RIGHTALIGN,
              r.right - 12,
              r.bottom - 6,
              0,
              hwnd,
              null(),
            );
            DestroyMenu(menu);
            if n == 100 {
              next.0[k] = Prefs::defaults().0[k]
            } else if n > 0 {
              next.0[k] = (n - 1) as u8
            }
          }
        }
      }
    }
    if next == old {
      self.preferences_layout(hwnd);
      return;
    }
    let t = current_tray();
    if key_change && next.0[KEY] != 0 {
      let combo = shortcut_name(next.0[MODS], next.0[KEY]);
      let question = format!("Use {combo} to open TrayPulse? Other apps may use this shortcut.");
      if !confirm(hwnd, &question) {
        self.preferences_layout(hwnd);
        return;
      }
    }
    if key_change && next.0[KEY] != 0 && t.is_null() {
      if RegisterHotKey(
        hwnd,
        91,
        next.0[MODS] as u32 | MOD_NOREPEAT,
        next.0[KEY] as u32,
      ) == 0
      {
        p.status = "Shortcut unavailable · choose a different combination";
        self.preferences_layout(hwnd);
        return;
      }
      UnregisterHotKey(hwnd, 91);
    }
    if !next.save() {
      alert(hwnd, "Could not save preferences.");
      self.preferences_layout(hwnd);
      return;
    }
    if key_change || old.0[TRAY_RATE] != next.0[TRAY_RATE] {
      if t.is_null() {
        p.status = "Saved · start the matching tray executable to apply"
      } else {
        let mut result = 0;
        if SendMessageTimeoutW(t, RELOAD, 0, 0, SMTO_ABORTIFHUNG, 1000, &mut result) == 0
          || result != 1
        {
          if old.save() {
            PostMessageW(t, RELOAD, 0, 0);
            p.status = "Shortcut conflict or tray unavailable · previous settings kept"
          } else {
            p.status = "Could not restore the previous settings"
          }
          self.preferences_layout(hwnd);
          return;
        }
      }
    }
    CURRENT.set(next);
    if next.0[LANGUAGE] != old.0[LANGUAGE] {
      p.filter(p.query.clone())
    }
    self.restore_layout();
    self.view.rebuild();
    effects(hwnd);
    self.dpi = 0;
    self.resize(hwnd);
  }
}
pub unsafe fn draw_item(item: &DRAWITEMSTRUCT) -> LRESULT {
  APP.with(|app| {
    let Ok(state) = app.try_borrow() else {
      return 0;
    };
    let Some(win) = state.as_ref() else { return 0 };
    if let Some(p) = &win.options {
      win.paint.preference_button(item, win.layout, p);
      return 1;
    }
    0
  })
}

pub unsafe fn key(hwnd: HWND, edit: HWND, msg: &MSG) -> bool {
  let v = msg.wParam as u16;
  let held = |k: u16| GetKeyState(k as i32) < 0;
  let ctrl = held(VK_CONTROL);
  let alt = held(VK_MENU);
  let shift = held(VK_SHIFT);
  let state = APP.with(|a| {
    let app = a.borrow();
    let p = app.as_ref()?.options.as_ref()?;
    Some((p.capture, p.buttons.len(), p.first, p.keys.len()))
  });
  if state.is_some_and(|x| x.0) {
    if !matches!(v, VK_CONTROL | VK_MENU | VK_SHIFT) && msg.lParam & (1 << 30) == 0 {
      let mods = alt as isize + 2 * ctrl as isize + 4 * shift as isize;
      PostMessageW(hwnd, ACTION, CAPTURE as usize, (mods << 8) | v as isize);
    }
    return true;
  }
  if ctrl && !alt && !shift && (VK_1..=VK_8).contains(&v) {
    PostMessageW(hwnd, OPTIONS, (v - VK_1) as usize, 0);
    return true;
  }
  let Some((_, n, first, len)) = state else {
    return false;
  };
  let id = GetDlgCtrlID(msg.hwnd) as usize;
  let slots = n.saturating_sub(10);
  match v {
    VK_F1 => {
      alert(hwnd, KEY_HELP);
    }
    VK_TAB => {
      let i = if msg.hwnd == edit {
        0
      } else if id >= FIRST {
        id - FIRST + 11
      } else if id >= NAV {
        id - NAV + 1
      } else {
        0
      };
      let next = if shift {
        (i + n) % (n + 1)
      } else {
        (i + 1) % (n + 1)
      };
      if next == 0 {
        focus_search(edit)
      } else {
        let target = if next <= 10 {
          NAV + next - 1
        } else {
          FIRST + next - 11
        };
        SetFocus(GetDlgItem(hwnd, target as i32));
      }
    }
    VK_RETURN if id >= NAV => {
      PostMessageW(hwnd, ACTION, id, 0);
    }
    VK_ESCAPE if msg.hwnd != edit => {
      SetWindowTextW(edit, w!(""));
      focus_search(edit);
    }
    VK_PRIOR | VK_NEXT | VK_HOME | VK_END if msg.hwnd != edit => {
      let code = match v {
        VK_PRIOR => SB_PAGEUP,
        VK_NEXT => SB_PAGEDOWN,
        VK_HOME => SB_TOP,
        _ => SB_BOTTOM,
      };
      PostMessageW(hwnd, WM_VSCROLL, code as usize, 0);
    }
    VK_UP | VK_DOWN => {
      let up = v == VK_UP;
      if id >= FIRST
        && ((up && id == FIRST && first > 0)
          || (!up && id + 1 == FIRST + slots && first + slots < len))
      {
        PostMessageW(
          hwnd,
          WM_VSCROLL,
          if up { SB_LINEUP } else { SB_LINEDOWN } as usize,
          0,
        );
      } else {
        let dest = if id >= NAV {
          if up {
            id - 1
          } else {
            id + 1
          }
        } else {
          FIRST
        };
        let h = GetDlgItem(hwnd, dest as i32);
        if !h.is_null() {
          SetFocus(h);
        } else if up {
          focus_search(edit);
        }
      }
    }
    _ => return false,
  }
  true
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  #[ignore = "creates a disposable native Settings window on an interactive desktop"]
  fn native_settings_controls() {
    unsafe {
      let instance = GetModuleHandleW(null());
      let cls = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: w!("TrayPulseSettingsTest"),
        ..zeroed()
      };
      assert_ne!(RegisterClassW(&cls), 0);
      let mut pref = Prefs::defaults();
      pref.0[START] = 7;
      CURRENT.set(pref);
      let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        cls.lpszClassName,
        w!("Settings layout test"),
        WS_OVERLAPPEDWINDOW,
        0,
        0,
        1110,
        710,
        null_mut(),
        null_mut(),
        instance,
        null(),
      );
      assert!(!h.is_null());
      ShowWindow(h, SW_SHOWNOACTIVATE);
      let mut groups = 0;
      for locale in 1..=14 {
        pref.0[LANGUAGE] = locale;
        pref.0[THEME] = locale % 3;
        pref.0[SIDE] = locale % 2;
        pref.0[SCALE] = locale % 8;
        CURRENT.set(pref);
        APP.with(|app| {
          let mut app = app.borrow_mut();
          let w = app.as_mut().unwrap();
          w.dpi = 0;
          w.resize(h);
        });
        for i in 0..10 {
          SendMessageW(h, ACTION, NAV + i, 0);
          UpdateWindow(h);
          let nav = GetDlgItem(h, (NAV + i) as i32);
          let card = GetDlgItem(h, FIRST as i32);
          assert!(GetWindowTextLengthW(nav) > 0 && GetWindowTextLengthW(card) > 0);
          let mut a: RECT = zeroed();
          let mut b: RECT = zeroed();
          GetWindowRect(nav, &mut a);
          GetWindowRect(card, &mut b);
          assert!(if rtl() {
            a.left >= b.right
          } else {
            a.right <= b.left
          });
          groups += 1;
        }
      }
      assert_eq!(groups, 140);
      DestroyWindow(h);
      UnregisterClassW(cls.lpszClassName, instance);
      CURRENT.set(Prefs::defaults());
    }
  }
  #[test]
  fn localized_labels_filter_and_rtl() {
    let mut page = unsafe { Page::new() };
    let mut p = Prefs::defaults();
    for locale in 1..=14 {
      p.0[LANGUAGE] = locale;
      CURRENT.set(p);
      assert_eq!(rtl(), locale >= 13);
      page.filter(String::new());
      for &(_, k) in &page.keys {
        assert!(!title(k).is_empty());
        assert!(!page.value(k).is_empty())
      }
      page.filter(title(SCALE).to_owned());
      assert!(page.keys.contains(&(0, SCALE)));
    }
    CURRENT.set(Prefs::defaults());
  }
  #[test]
  fn regional_midnight_noon_and_date_order() {
    let mut p = Prefs::defaults();
    p.0[REGION] = 2;
    p.0[CLOCK] = 2;
    CURRENT.set(p);
    let mut t: SYSTEMTIME = unsafe { zeroed() };
    t.wYear = 2026;
    t.wMonth = 3;
    t.wDay = 14;
    assert_eq!(date(&t), "14/03/2026");
    assert_eq!(clock(&t), "12:00:00 AM");
    t.wHour = 12;
    assert_eq!(clock(&t), "12:00:00 PM");
    p.0[CLOCK] = 1;
    p.0[REGION] = 4;
    CURRENT.set(p);
    assert_eq!(clock(&t), "12:00:00");
    assert_eq!(date(&t), "2026-03-14");
    CURRENT.set(Prefs::defaults());
  }
}
