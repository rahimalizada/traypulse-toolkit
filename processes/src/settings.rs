use super::*;
use performance::machines;
use preferences::*;
use std::cell::Cell;
use windows_sys::Win32::{
  System::Registry::*,
  UI::Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER},
};
mod transfer;
pub const ACTION: u32 = WM_APP + 111;
pub const CAPTURE: u32 = ACTION + 1;
/// The Reset button above the cards.
pub const RESET_ALL: usize = CAPTURE as usize + 1;
pub const FIRST: usize = 2000;
pub const NAV: usize = 1900;
/// Settings and Components share these: card step, first card and section step.
pub const CARD: i32 = 71;
pub const CARDS: i32 = STRIP + 38;
pub const NAV_STEP: i32 = 38;
pub const AUTO: usize = 27;
const RELEASES: *const u16 = w!("https://github.com/rahimalizada/traypulse-toolkit/releases");
const KEY_HELP: &str = "Ctrl+1–9    Switch pages\nCtrl+Tab    Next page\nCtrl+F    Search\nTab / Shift+Tab    Move focus\n↑ ↓    Navigate settings\nPage Up / Down    Scroll\nEnter / Space    Choose\nEsc    Clear search or cancel recording\nDelete    Remove the recorded shortcut\n\nIn Processes\n↑ ↓    Select    ← →    Close or open\nDelete    End selected processes\nCtrl+N    Run new task\nCtrl+A    Select all    Ctrl+C    Copy rows\n\nRight-click a table row for actions. Drag column dividers to resize.";
const HELP: usize = 28;
const IMPORT: usize = 29;
const EXPORT: usize = 30;
pub const RESET: usize = 31;
const DATA: usize = 32;
const RULES: usize = 34;
const UPDATE: usize = 35;
const GPU: usize = 36;
const TRAY: usize = 37;
const RESET_STYLE: usize = 38;
const MACHINES: usize = 39;
/// The first shown machine; the others follow.
const MACHINE: usize = 500;
/// The first saved rule; the others follow.
const RULE: usize = 1000;
const KEYS: &[&[usize]] = &[
  &[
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
  &[MACHINES],
  &[RULES],
  &[UPDATE],
  &[IMPORT, EXPORT, RESET],
];
pub const SECTION_NAMES: [&str; 10] = [
  "Appearance",
  "Startup and tray",
  "Keyboard shortcuts",
  "Permissions",
  "Animations",
  "Data and history",
  "Machines",
  "Rules",
  "Updates",
  "Import and export",
];
/// Setting names, by preference number and then by the actions after them.
const TITLES: [&str; 32] = [
  "", // the former language setting
  "Theme",
  "Navigation position",
  "Interface scale",
  "Font size",
  "Interface font",
  "Monospaced font",
  "Process overview band",
  "Hide system processes",
  "Accent color",
  "Region",
  "Units",
  "Window backdrop",
  "Startup page",
  "Reopen from tray",
  "Motion",
  "Charts",
  "Refresh interval",
  "Connections interval",
  "Hide details",
  "Process view",
  "Time format",
  "Show title search",
  "Tray interval",
  "Request elevation",
  "Close to tray",
  "Global shortcut",
  "Start with Windows",
  "Keyboard help",
  "Import",
  "Export",
  "Reset",
];
/// Section buttons on the left. The setting cards come after them.
pub const SECTIONS: usize = KEYS.len();
pub const PAGES: [&str; 9] = [
  "Processes",
  "Performance",
  "Services",
  "Startup",
  "Connections",
  "History",
  "Components",
  "Settings",
  "About",
];
thread_local! {
  /// Month, day or year first, as in the Windows region settings.
  static DATE_ORDER: usize = unsafe {
    use windows_sys::Win32::Globalization::*;
    let mut order = 0u32;
    GetLocaleInfoEx(
      null(),
      LOCALE_IDATE | LOCALE_RETURN_NUMBER,
      (&mut order as *mut u32).cast(),
      2,
    );
    order.min(2) as usize + 1
  };
  static CURRENT: Cell<Prefs> = const { Cell::new(Prefs::defaults()) };
  static REDUCED: Cell<bool> = const { Cell::new(false) };
  static RESTART: Cell<bool> = const { Cell::new(false) };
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
/// Changes a preference for this thread only.
#[cfg(test)]
pub fn preview(i: usize, value: u8) {
  let mut p = CURRENT.get();
  p.0[i] = value;
  CURRENT.set(p);
}
pub fn set(i: usize, value: u8) {
  let mut p = CURRENT.get();
  p.0[i] = value;
  if p.save() {
    CURRENT.set(p);
  }
}
pub fn accent() -> u32 {
  [0x0067c0, 0x6455d9, 0x00846f, 0xb74475, 0xb65a10, 0x49617a][pref(ACCENT)]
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
      (r.right * 96 / (MIN_WIDTH + rail()))
        .min(r.bottom * 96 / MIN_HEIGHT)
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
/// Whether the window closed to start again with the defaults.
pub fn restarting() -> bool {
  RESTART.get()
}
pub fn initialize() {
  CURRENT.set(Prefs::read())
}
/// True once per Windows account: the welcome page has not been shown yet.
pub unsafe fn first_run() -> bool {
  let name = w!("Welcomed");
  let seen = 1u32;
  RegGetValueW(
    HKEY_CURRENT_USER,
    PATH,
    name,
    RRF_RT_REG_DWORD,
    null_mut(),
    null_mut(),
    null_mut(),
  ) != 0
    && RegSetKeyValueW(
      HKEY_CURRENT_USER,
      PATH,
      name,
      REG_DWORD,
      (&seen as *const u32).cast(),
      4,
    ) == 0
}
/// The choice after the pages: Processes.
const LAST_START: usize = 8;
pub fn start_page() -> &'static str {
  match pref(START) {
    0 => PAGES[place::Place::load().tab],
    LAST_START => PAGES[0],
    n => PAGES[n],
  }
}
pub fn pace(connection: bool) -> u32 {
  tools::PACE[pref(if connection { CONNECTION } else { INTERVAL })]
}
pub fn region() -> usize {
  match pref(REGION) {
    0 => DATE_ORDER.with(|&v| v),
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
/// Whether this copy's tray starts at sign-in.
pub fn auto() -> bool {
  tray_exe().is_some_and(|exe| startup::starts(&exe))
}
fn tray_exe() -> Option<std::path::PathBuf> {
  let path = std::env::current_exe().ok()?;
  Some(path.with_file_name("traypulse-toolkit.exe"))
}
pub unsafe fn set_auto(hwnd: HWND) {
  let Some(exe) = tray_exe() else {
    return;
  };
  let on = !startup::starts(&exe);
  if on && !exe.is_file() {
    alert(hwnd, "The matching tray executable is missing.");
    return;
  }
  let question = if on {
    "Start the TrayPulse tray icons at sign-in for this Windows account?"
  } else {
    "Stop launching TrayPulse Toolkit at sign-in for this account?"
  };
  if !confirm(hwnd, question) {
    return;
  }
  if let Err(reason) = startup::set_starts(&exe, on) {
    alert(
      hwnd,
      &format!("Windows could not change sign-in preferences. {reason}"),
    )
  }
}
pub fn title(k: usize) -> &'static str {
  match k {
    DATA => "History",
    RULES => "Rules",
    MACHINES => "Machines in Performance",
    UPDATE => "Updates",
    GPU => "Graphics · Win32 GDI",
    TRAY => "Components",
    RESET_STYLE => "Reset",
    _ => TITLES[k],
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
    UNITS => "Sizes and speeds · Mbps shows network speed in bits",
    SIDE => "Side shows a compact vertical page rail",
    BACKDROP => "Windows 11 frame effect · solid fallback on older builds",
    START => "Last used also opens the section or device you left",
    REOPEN => "Choose the page when returning to the open window",
    HIDE => "Keep the window in memory until the tray exits",
    ELEVATE => "Ask via Windows only after a process access denial",
    MODS => "Open the Win32 window · Esc cancels, Delete clears",
    MOTION => "Windows accessibility preferences take priority",
    CHARTS => "History length of the live process charts",
    GPU => "Native rendering · Windows manages adapter selection",
    DATA => "Manage recording, retention and storage in History",
    RULES => "Set a program’s priority or efficiency mode each time it starts",
    MACHINES => "CPU and memory of other Linux computers, over SSH",
    UPDATE => "Open the installed package’s release page",
    IMPORT | EXPORT => "Excludes sign-in, permissions, shortcuts and personal data",
    RESET => "Restore defaults and reopen the window · keeps history",
    TRAY => "Manage icons, monitors and warnings",
    VISIBLE => "Ctrl+F always opens search",
    _ => "",
  }
}
pub fn options(k: usize) -> Vec<&'static str> {
  match k {
    THEME => vec!["Windows", "Light", "Dark"],
    SIDE => vec!["Top", "Side"],
    SCALE => vec!["80%", "90%", "100%", "110%", "120%", "130%", "140%", "150%"],
    SIZE => vec![
      "11 px", "12 px", "13 px", "14 px", "15 px", "16 px", "17 px", "18 px", "19 px", "20 px",
    ],
    FONT => vec![
      "Segoe UI Variable Text",
      "Arial",
      "Tahoma",
      "Verdana",
      "Calibri",
      "Segoe UI",
    ],
    MONO => vec!["Cascadia Mono", "Courier New", "Lucida Console", "Consolas"],
    OVERVIEW => vec!["Automatic", "On", "Off"],
    ACCENT => vec!["Blue", "Indigo", "Jade", "Rose", "Amber", "Slate"],
    REGION => vec![
      "Automatic",
      "MM/DD/YYYY",
      "DD/MM/YYYY",
      "YYYY/MM/DD",
      "ISO 8601",
    ],
    UNITS => vec![
      "1024 · KB",
      "1000 · kB",
      "1024 · KiB",
      "1024 · KB · Mbps",
      "1000 · kB · Mbps",
      "1024 · KiB · Mbps",
    ],
    CLOCK => vec!["Automatic", "24 h", "12 h"],
    BACKDROP => vec!["Off", "Mica", "Acrylic"],
    START => {
      let mut names = vec!["Last used"];
      names.extend(&PAGES[1..LAST_START]);
      names.push(PAGES[0]);
      names
    }
    REOPEN => vec!["Current page", title(START)],
    MOTION => vec!["Windows", "Standard", "Reduced"],
    CHARTS => vec!["60 samples", "30 samples", "Off"],
    INTERVAL | CONNECTION => vec!["1 s", "2 s", "5 s", "500 ms"],
    TRAY_RATE => vec!["250 ms", "500 ms", "1 s", "2 s"],
    MODE => vec!["Apps", "Tree", "List"],
    VISIBLE => vec!["On", "Off"],
    _ => vec!["Off", "On"],
  }
}
fn shortcut_name(m: u8, k: u8) -> String {
  if k == 0 {
    return "Off".into();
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
  /// Saved rules, each with its description.
  rules: Vec<(rules::Rule, String)>,
  /// The machines shown in Performance.
  machines: Vec<String>,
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
      rules: vec![],
      machines: machines::saved(),
    };
    p.read_rules();
    p
  }
  /// The section at the top, unless a search has shortened the list.
  pub fn section(&self) -> Option<usize> {
    let key = self.keys.get(self.first).filter(|_| self.query.is_empty());
    key.map(|k| k.0)
  }
  /// Opens at a section.
  pub fn at(mut self, section: usize) -> Self {
    self.first = self.keys.iter().position(|k| k.0 == section).unwrap_or(0);
    self
  }
  fn read_rules(&mut self) {
    let (query, first) = (self.query.clone(), self.first);
    self.rules = rules::read()
      .into_iter()
      .enumerate()
      .map(|(i, r)| {
        let about = tools::describe_rule(i, &r);
        (r, about)
      })
      .collect();
    self.filter(query);
    self.first = first;
  }
  pub fn title(&self, k: usize) -> &str {
    if let Some(name) = self.machines.get(k.wrapping_sub(MACHINE)) {
      return name;
    }
    self
      .rules
      .get(k.wrapping_sub(RULE))
      .map_or_else(|| title(k), |r| &r.0.name)
  }
  pub fn hint(&self, k: usize) -> &str {
    if (MACHINE..RULE).contains(&k) {
      return "Read once a second while this window runs";
    }
    self
      .rules
      .get(k.wrapping_sub(RULE))
      .map_or_else(|| hint(k), |r| &r.1)
  }
  pub fn filter(&mut self, q: String) {
    self.capture = false;
    self.status = "";
    self.first = 0;
    self.query = q.to_lowercase();
    self.keys.clear();
    for (i, group) in KEYS.iter().enumerate() {
      let saved = match group[0] {
        RULES => RULE..RULE + self.rules.len(),
        MACHINES => MACHINE..MACHINE + self.machines.len(),
        _ => 0..0,
      };
      for k in group.iter().copied().chain(saved) {
        if self.query.is_empty()
          || [SECTION_NAMES[i], self.title(k), self.hint(k)]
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
      AUTO => options(AUTO)[self.startup as usize].into(),
      HELP | IMPORT | EXPORT | RESET | RESET_STYLE => title(k).into(),
      GPU => "GDI".into(),
      DATA | TRAY => "Open".into(),
      RULES | MACHINES => "Add…".into(),
      MACHINE..RULE => "Remove".into(),
      RULE.. => if self.rules[k - RULE].0.off {
        "Off"
      } else {
        "On"
      }
      .into(),
      UPDATE => "Releases".into(),
      _ => options(k)[pref(k)].into(),
    }
  }
  /// Adds or removes a machine. True when the list has changed.
  unsafe fn change_machine(&mut self, hwnd: HWND, k: usize, at: POINT) -> bool {
    let mut list = self.machines.clone();
    if k != MACHINES {
      if k - MACHINE < list.len() {
        list.remove(k - MACHINE);
      }
    } else {
      let mut names = machines::known();
      names.retain(|n| !list.contains(n));
      if names.is_empty() {
        alert(
          hwnd,
          "There is no other machine in your SSH config, .ssh\\config in your user folder. \
Add a Host entry there that connects without a password, and connect to it once in a terminal.",
        );
        return false;
      }
      let menu = CreatePopupMenu();
      for (i, name) in names.iter().enumerate() {
        AppendMenuW(menu, MF_STRING, i + 1, info::wide(name).as_ptr());
      }
      let flags = TPM_RETURNCMD | TPM_RIGHTALIGN;
      let n = TrackPopupMenu(menu, flags, at.x, at.y, 0, hwnd, null());
      DestroyMenu(menu);
      if n < 1 {
        return false;
      }
      list.push(names.swap_remove(n as usize - 1));
    }
    if !machines::save(&list) {
      alert(hwnd, "Could not save the list of machines.");
      return false;
    }
    self.machines = list;
    let (query, first) = (self.query.clone(), self.first);
    self.filter(query);
    self.first = first;
    true
  }
  pub fn slots(l: Layout) -> usize {
    ((l.height - FOOT - CARDS) / CARD).max(1) as usize
  }
  pub fn bounds(l: Layout) -> (i32, i32, i32) {
    let edge = ((l.width - 1136) / 2).max(16);
    let side = 204;
    (edge, side, l.width - edge * 2 - side - 32)
  }
  pub fn reset(l: Layout) -> [i32; 4] {
    let (edge, side, width) = Self::bounds(l);
    let x = edge + side + 32 + width - 120;
    [x, STRIP + 4, 120, 30]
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
    let left = edge;
    let right = edge + side + 32;
    MoveWindow(
      self.edit,
      px(left + 34 + rail()),
      px(STRIP + 11),
      px(side - 44),
      px(19),
      1,
    );
    SendMessageW(
      self.edit,
      EM_SETCUEBANNER,
      1,
      info::wide("Search settings").as_ptr() as isize,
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
    p.first = p.first.min(p.keys.len().saturating_sub(1));
    let count = SECTIONS + slots.min(p.keys.len() - p.first);
    while p.buttons.len() > count {
      DestroyWindow(p.buttons.pop().unwrap());
    }
    for i in 0..count {
      let (id, x, y, w, h, label) = if i < SECTIONS {
        (
          NAV + i,
          left,
          STRIP + 44 + NAV_STEP * i as i32,
          side,
          NAV_STEP - 3,
          SECTION_NAMES[i].to_owned(),
        )
      } else {
        let k = p.keys[p.first + i - SECTIONS].1;
        (
          FIRST + i - SECTIONS,
          right,
          CARDS + CARD * (i - SECTIONS) as i32,
          width,
          CARD - 4,
          format!("{}  {}  {}", p.title(k), p.value(k), p.hint(k)),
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
    InvalidateRect(hwnd, null(), 0);
    self.remember();
  }
  pub(super) unsafe fn preference_scroll(&mut self, hwnd: HWND, code: i32, delta: isize) {
    let Some(p) = &mut self.options else { return };
    let slots = Page::slots(self.layout) as isize;
    let by = match code {
      SB_LINEUP => -1,
      SB_LINEDOWN => 1,
      SB_PAGEUP => -slots,
      SB_PAGEDOWN => slots,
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
    let mut restart = false;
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
      let k = if id == RESET_ALL {
        RESET
      } else if !(FIRST..FIRST + 200).contains(&id) {
        return;
      } else if let Some(&(_, k)) = p.keys.get(p.first + id - FIRST) {
        k
      } else {
        return;
      };
      let button = GetDlgItem(hwnd, id as i32);
      if button.is_null() && id != RESET_ALL {
        return;
      }
      let mut r = zeroed();
      GetWindowRect(button, &mut r);
      let mut pointer: POINT = zeroed();
      GetCursorPos(&mut pointer);
      let reset_edge = r.right - scale(77, self.dpi);
      let reset = lp != 0 && PtInRect(&r, pointer) != 0 && pointer.x >= reset_edge;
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
          let question = if k == RESET {
            "Reset all settings and reopen the window at its default size and position? A running recording stops. History, sign-in, components and rules will stay unchanged."
          } else {
            "Reset settings? History, sign-in and components will stay unchanged."
          };
          if confirm(hwnd, question) {
            if k == RESET {
              next = Prefs::defaults();
              restart = true;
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
        MACHINES | MACHINE..RULE => {
          let corner = POINT {
            x: r.right - 12,
            y: r.bottom - 6,
          };
          if p.change_machine(hwnd, k, corner) {
            self.recorder.machines();
          }
          self.preferences_layout(hwnd);
          return;
        }
        RULES | RULE.. => {
          let rule = match p.rules.get(k.wrapping_sub(RULE)) {
            Some(r) => Some(r.0.clone()),
            None => tools::file(hwnd, false)
              .and_then(|f| Some(tools::saved_rule(f.file_name()?.to_str()?))),
          };
          if let Some(rule) = rule {
            tools::rule_menu(hwnd, rule);
            p.read_rules();
          }
          self.preferences_layout(hwnd);
          return;
        }
        DATA | TRAY => {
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
        GPU => alert(hwnd, hint(k)),
        _ => {
          let choices = options(k);
          let cursor = pointer;
          let width = scale(if k == THEME { 260 } else { 130 }, self.dpi);
          let left = r.right - scale(17, self.dpi) - width;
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
            AppendMenuW(menu, 0, 100, info::wide("Reset").as_ptr());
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
    if next == old && !restart {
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
    if restart {
      RESTART.set(true);
      PostMessageW(hwnd, WM_CLOSE, 1, 0);
      return;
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
      // Busy laying out the page. Paint once that is done.
      InvalidateRect(item.hwndItem, null(), 0);
      return 1;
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
  if ctrl && !alt && !shift && (VK_1..=VK_9).contains(&v) {
    PostMessageW(hwnd, OPTIONS, (v - VK_1) as usize, 0);
    return true;
  }
  if ctrl && !alt && v == VK_TAB {
    let page = APP.with(|a| a.borrow().as_ref().map_or(0, Window::tab));
    let step = if shift { PAGES.len() - 1 } else { 1 };
    PostMessageW(hwnd, OPTIONS, (page + step) % PAGES.len(), 0);
    return true;
  }
  let Some((_, n, first, len)) = state else {
    return false;
  };
  let id = GetDlgCtrlID(msg.hwnd) as usize;
  let slots = n.saturating_sub(SECTIONS);
  match v {
    VK_F1 => {
      alert(hwnd, KEY_HELP);
    }
    VK_TAB => {
      let i = if msg.hwnd == edit {
        0
      } else if id >= FIRST {
        id - FIRST + SECTIONS + 1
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
        let target = if next <= SECTIONS {
          NAV + next - 1
        } else {
          FIRST + next - SECTIONS - 1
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
      for n in 1..=8 {
        pref.0[THEME] = n % 3;
        pref.0[SIDE] = n % 2;
        pref.0[SCALE] = n % 8;
        CURRENT.set(pref);
        APP.with(|app| {
          let mut app = app.borrow_mut();
          let w = app.as_mut().unwrap();
          w.dpi = 0;
          w.resize(h);
        });
        for i in 0..SECTIONS {
          SendMessageW(h, ACTION, NAV + i, 0);
          UpdateWindow(h);
          let nav = GetDlgItem(h, (NAV + i) as i32);
          let card = GetDlgItem(h, FIRST as i32);
          assert!(GetWindowTextLengthW(nav) > 0 && GetWindowTextLengthW(card) > 0);
          let mut a: RECT = zeroed();
          let mut b: RECT = zeroed();
          GetWindowRect(nav, &mut a);
          GetWindowRect(card, &mut b);
          assert!(a.right <= b.left);
          groups += 1;
        }
      }
      assert_eq!(groups, 8 * SECTIONS);
      DestroyWindow(h);
      UnregisterClassW(cls.lpszClassName, instance);
      CURRENT.set(Prefs::defaults());
    }
  }
  #[test]
  fn every_setting_has_a_name_and_a_value() {
    let mut page = unsafe { Page::new() };
    for &(_, k) in &page.keys {
      assert!(!page.title(k).is_empty());
      assert!(!page.value(k).is_empty())
    }
    page.filter(title(SCALE).to_owned());
    assert!(page.keys.contains(&(0, SCALE)));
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
