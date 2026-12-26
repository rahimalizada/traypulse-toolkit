//! The About page: version, links, privacy and licenses, and the welcome page
//! shown on the first start. Neither samples anything.
use super::*;

const REPO: &str = "https://github.com/rahimalizada/traypulse-toolkit";
pub const PRIVACY: &str =
  "TrayPulse collects no personal information and never connects to the internet, \
except over SSH to the machines you add in Settings. \
Settings, and History recordings you turn on, stay on this PC.\n\n\
The links on this page open in your web browser.";
pub const ROW_TOP: i32 = STRIP + 62;
pub const ROW_STEP: i32 = 54;
/// The welcome page's choices: theme, start with Windows and close to tray.
pub const CHOICES: [usize; 3] = [preferences::THEME, settings::AUTO, preferences::HIDE];
pub const TIPS: [(&str, &str); 4] = [
  (
    "\u{e8b0}",
    "Right-click a program for its actions, such as priority, rules and ending it.",
  ),
  (
    "\u{e712}",
    "Open the three-dot menu to run a task, restart Explorer and more.",
  ),
  (
    "\u{e8a5}",
    "Drop a file or folder on this window to see which program is using it.",
  ),
  (
    "\u{e81c}",
    "Open History to record performance on this PC. Recording is off until you start it.",
  ),
];
pub const TIPS_TOP: i32 = ROW_TOP + CHOICES.len() as i32 * ROW_STEP;
pub const TIP_STEP: i32 = 26;
pub const START_TOP: i32 = TIPS_TOP + TIPS.len() as i32 * TIP_STEP + 26;
pub const START_SIZE: (i32, i32) = (160, 34);
/// Width of the theme choice.
pub const THEMES: i32 = 260;
/// The centered column: its left edge and width.
pub fn column(l: Layout) -> (i32, i32) {
  let w = (l.width - 2 * MARGIN).min(860);
  ((l.width - w) / 2, w)
}

#[derive(Clone, Copy)]
pub enum Action {
  Copy,
  Open(&'static str),
  Privacy,
  License,
  Welcome,
}

pub struct Row {
  pub title: &'static str,
  pub hint: &'static str,
  pub button: &'static str,
  pub action: Action,
}

const fn row(title: &'static str, hint: &'static str, button: &'static str, action: Action) -> Row {
  Row {
    title,
    hint,
    button,
    action,
  }
}

pub const ROWS: [Row; 7] = [
  row(
    "Welcome page",
    "First choices and tips",
    "Show",
    Action::Welcome,
  ),
  row(
    "Version details",
    "Version, Windows build, access level and display scale",
    "Copy",
    Action::Copy,
  ),
  row(
    "What's new",
    "Release notes for every version",
    "Open",
    Action::Open("/releases"),
  ),
  row(
    "Source code",
    "MIT-licensed, on GitHub",
    "Open",
    Action::Open(""),
  ),
  row(
    "Report a problem",
    "Nothing is sent automatically",
    "Open",
    Action::Open("/issues"),
  ),
  row("Privacy", "What stays on this PC", "Read", Action::Privacy),
  row(
    "License and notices",
    "TrayPulse and the libraries it uses",
    "Read",
    Action::License,
  ),
];

/// The app's version. Only the root manifest is bumped by releases, so the
/// companion reads it from there rather than from its own.
pub fn version() -> &'static str {
  include_str!("../../Cargo.toml")
    .lines()
    .find_map(|l| l.strip_prefix("version = "))
    .map_or("", |v| v.trim_matches('"'))
}

fn details(build: u32, admin: Option<bool>, dpi: i32) -> String {
  format!(
    "TrayPulse Toolkit {}\nWindows build {build}\nArchitecture {}\nAccess {}\nDisplay scale {}%",
    version(),
    std::env::consts::ARCH,
    match admin {
      Some(true) => "administrator",
      Some(false) => "standard",
      None => "unknown",
    },
    dpi * 100 / 96
  )
}

fn license() -> String {
  format!(
    "{}\nLibraries: windows-sys and windows, by Microsoft, under the MIT or Apache 2.0 license.",
    include_str!("../../LICENSE")
  )
}

fn build() -> u32 {
  let mut v = unsafe { zeroed::<windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW>() };
  v.dwOSVersionInfoSize = size_of_val(&v) as u32;
  unsafe { windows_sys::Wdk::System::SystemServices::RtlGetVersion(&mut v) };
  v.dwBuildNumber
}

#[derive(Default)]
pub struct Page {
  pub focus: usize,
  /// Shows the welcome page instead.
  pub welcome: bool,
  /// Whether the tray starts at sign-in, read once for the welcome page.
  pub startup: bool,
  pub status: &'static str,
}

impl Page {
  pub fn welcome() -> Self {
    Self {
      focus: CHOICES.len(),
      welcome: true,
      startup: settings::auto(),
      ..Default::default()
    }
  }

  fn last(&self) -> usize {
    if self.welcome {
      CHOICES.len() // the Start button
    } else {
      ROWS.len() - 1
    }
  }

  pub fn step(&mut self, delta: isize) {
    self.focus = self.focus.saturating_add_signed(delta).min(self.last());
  }

  pub unsafe fn run(&mut self, hwnd: HWND, dpi: i32) {
    self.status = "";
    let show = |text: &str| {
      MessageBoxW(
        hwnd,
        info::wide(text).as_ptr(),
        w!("TrayPulse"),
        MB_OK | MB_ICONINFORMATION,
      );
    };
    match ROWS[self.focus].action {
      Action::Copy => {
        tools::clipboard(hwnd, &details(build(), launch::elevated(), dpi));
        self.status = "Version details copied";
      }
      Action::Open(path) => {
        let opened = windows_sys::Win32::UI::Shell::ShellExecuteW(
          hwnd,
          w!("open"),
          info::wide(&format!("{REPO}{path}")).as_ptr(),
          null(),
          null(),
          SW_SHOWNORMAL,
        );
        if opened as usize <= 32 {
          self.status = "Windows could not open the link";
        }
      }
      Action::Privacy => show(PRIVACY),
      Action::License => show(&license()),
      Action::Welcome => *self = Self::welcome(),
    }
  }
}

impl Window {
  /// Runs the focused row. A click on the theme says which one.
  pub(super) unsafe fn about_action(&mut self, hwnd: HWND, theme: Option<usize>) {
    use preferences::{HIDE, THEME};
    let dpi = self.dpi;
    let Some(p) = &mut self.about else { return };
    if !p.welcome {
      p.run(hwnd, dpi);
    } else {
      match CHOICES.get(p.focus) {
        Some(&THEME) => {
          let next = theme.unwrap_or((settings::pref(THEME) + 1) % 3);
          settings::set(THEME, next as u8);
          settings::effects(hwnd);
          self.dpi = 0;
          self.resize(hwnd);
        }
        Some(&settings::AUTO) => {
          settings::set_auto(hwnd);
          p.startup = settings::auto()
        }
        Some(_) => settings::set(HIDE, 1 - settings::pref(HIDE) as u8),
        None => self.switch_page(hwnd, "Processes"),
      }
    }
    self.update(hwnd);
  }

  pub(super) unsafe fn about_click(&mut self, hwnd: HWND, x: i32, y: i32) {
    let (left, w) = column(self.layout);
    let Some(p) = &mut self.about else { return };
    let row = (y - ROW_TOP).div_euclid(ROW_STEP);
    let mut theme = None;
    if p.welcome && y >= START_TOP {
      if y >= START_TOP + START_SIZE.1 || !(left..left + START_SIZE.0).contains(&x) {
        return;
      }
      p.focus = CHOICES.len();
    } else {
      let rows = if p.welcome { CHOICES.len() } else { ROWS.len() };
      if row < 0 || row as usize >= rows || !(left..left + w).contains(&x) {
        return;
      }
      p.focus = row as usize;
      if p.welcome && row == 0 {
        let at = x - (left + w - 17 - THEMES);
        if !(0..THEMES).contains(&at) {
          return self.update(hwnd);
        }
        theme = Some((at * 3 / THEMES) as usize);
      }
    }
    self.about_action(hwnd, theme);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn version_is_the_released_app_version() {
    assert!(version().split('.').count() == 3, "{}", version());
    assert!(details(26300, Some(false), 144).contains(version()));
    assert!(details(26300, Some(false), 144).ends_with("Display scale 150%"));
  }

  #[test]
  fn every_row_fits_the_minimum_window() {
    let l = Layout::new(MIN_WIDTH, MIN_HEIGHT, false);
    assert!(ROW_TOP + ROWS.len() as i32 * ROW_STEP <= l.height - FOOT);
    assert!(START_TOP + START_SIZE.1 <= l.height - FOOT);
  }

  #[test]
  fn focus_stays_on_a_row() {
    let mut p = Page::default();
    p.step(-1);
    assert_eq!(p.focus, 0);
    p.step(100);
    assert_eq!(p.focus, ROWS.len() - 1);
    let mut p = Page::welcome();
    p.step(1);
    assert_eq!(p.focus, CHOICES.len());
  }
}
