use super::*;
use ::windows::ApplicationModel::{StartupTask, StartupTaskState};
use ::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use services::{LIST, SUMMARY};
use std::{
  collections::HashMap,
  path::{Path, PathBuf},
  time::{Duration, Instant, SystemTime},
};
mod catalog;
mod classic;
pub const COLUMNS: [&str; 5] = ["Name", "Publisher", "Status", "Location", "Command"];
pub const BUTTONS: [(i32, &str, &str); 2] = [
  (
    69,
    "\u{e81d}",
    "Open file location\nShows the selected item's file in Explorer.",
  ),
  (
    29,
    "\u{e712}",
    "More\nMore actions for the selected startup item.",
  ),
];
#[derive(Clone, PartialEq)]
enum Source {
  Run(bool, &'static str),
  Folder(bool, PathBuf),
  Package(String, bool),
  Task(String),
}
#[derive(Clone, Copy, PartialEq)]
pub enum State {
  Enabled,
  Disabled,
  Blocked,
  Managed,
  Unknown,
}
#[derive(Clone, PartialEq)]
pub struct Entry {
  source: Source,
  pub raw: String,
  pub name: String,
  pub publisher: String,
  pub state: State,
  pub location: &'static str,
  pub command: String,
  path: PathBuf,
  pub missing: bool,
}
impl Entry {
  fn new(
    source: Source,
    raw: &str,
    location: &'static str,
    state: State,
    path: PathBuf,
    command: String,
  ) -> Self {
    let name = raw
      .rsplit('\\')
      .next()
      .unwrap_or(raw)
      .trim_end_matches(".lnk")
      .to_owned();
    Self {
      source,
      raw: raw.into(),
      location,
      state,
      name,
      publisher: String::new(),
      path,
      command,
      missing: false,
    }
  }
  fn same(&self, r: &Self) -> bool {
    self.source == r.source
      && self.raw == r.raw
      && self.command == r.command
      && self.state == r.state
      && self.path == r.path
      && self.location == r.location
  }
  pub fn text(&self, col: usize) -> &str {
    match col {
      0 => &self.name,
      1 => &self.publisher,
      2 => match self.state {
        State::Enabled => "Enabled",
        State::Disabled => "Disabled",
        State::Blocked => "Blocked",
        State::Managed => "Managed",
        State::Unknown => "Unknown",
      },
      3 => self.location,
      _ => &self.command,
    }
  }
  fn group(&self) -> usize {
    match self.source {
      Source::Run(..) => 1,
      Source::Folder(..) => 2,
      Source::Package(..) => 3,
      Source::Task(..) => 4,
    }
  }
  pub fn editable(&self) -> bool {
    matches!(self.state, State::Enabled | State::Disabled)
  }
  fn matches(&self, q: &str) -> bool {
    q.is_empty()
      || (0..5).any(|i| self.text(i).to_lowercase().contains(q))
      || self.raw.to_lowercase().contains(q)
      || self.path.to_string_lossy().to_lowercase().contains(q)
      || (self.missing && "file missing".contains(q))
  }
}
fn expand(s: &str) -> String {
  use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
  if !s.contains('%') {
    return s.into();
  }
  let mut b = vec![0; 32768];
  let n =
    unsafe { ExpandEnvironmentStringsW(info::wide(s).as_ptr(), b.as_mut_ptr(), b.len() as u32) };
  if n == 0 || n as usize > b.len() {
    return String::new();
  }
  info::string(&b)
}
fn resolve(exe: &str, dir: &str) -> PathBuf {
  let p = PathBuf::from(expand(exe.trim().trim_matches('"')));
  if p.as_os_str().is_empty() || p.is_absolute() {
    return p;
  }
  let base = PathBuf::from(expand(dir.trim_matches('"')));
  if base.is_absolute() {
    return base.join(p);
  }
  let mut sys = PathBuf::from(expand(r"%SystemRoot%\System32")).join(p);
  if sys.extension().is_none() {
    sys.set_extension("exe");
  }
  if sys.is_file() {
    sys
  } else {
    PathBuf::new()
  }
}
fn target(cmd: &str, dir: &str) -> PathBuf {
  let cmd = cmd.trim();
  let exe = if let Some(s) = cmd.strip_prefix('"') {
    s.split('"').next().unwrap_or("")
  } else {
    let lower = cmd.to_ascii_lowercase();
    if let Some((i, _)) = lower.match_indices(".exe").find(|(i, _)| {
      lower[i + 4..]
        .chars()
        .next()
        .is_none_or(char::is_whitespace)
    }) {
      &cmd[..i + 4]
    } else {
      cmd.split_whitespace().next().unwrap_or("")
    }
  };
  resolve(exe, dir)
}
fn command(exe: &str, args: &str) -> String {
  let mut cmd = exe.to_string();
  if exe.contains(' ') && !exe.starts_with('"') {
    cmd = format!("\"{exe}\"")
  }
  if !args.is_empty() {
    cmd.push(' ');
    cmd.push_str(args)
  }
  cmd
}
pub struct Snapshot {
  rows: Vec<Entry>,
  notice: String,
  status: String,
}
pub struct Job(Entry, bool);
pub struct Reader {
  com: bool,
  packages: HashMap<String, Vec<Entry>>,
  versions: HashMap<PathBuf, (SystemTime, [String; 3])>,
}
impl Drop for Reader {
  fn drop(&mut self) {
    if self.com {
      unsafe { RoUninitialize() }
    }
  }
}
impl Reader {
  pub fn new() -> Self {
    Self {
      com: unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() },
      packages: HashMap::new(),
      versions: HashMap::new(),
    }
  }
  fn inventory(&mut self) -> Snapshot {
    let mut rows = Vec::new();
    let mut failures = vec![];
    for (machine, group) in [(false, "Run"), (true, "Run"), (true, "Run32")] {
      if classic::registry(&mut rows, machine, group).is_err() {
        failures.push(group)
      }
    }
    for machine in [false, true] {
      if classic::folder(&mut rows, machine).is_err() {
        failures.push("Startup folder")
      }
    }
    if !self.com || !catalog::packages(&mut self.packages, &mut rows).unwrap_or(false) {
      failures.push("app packages")
    }
    if !self.com || !catalog::tasks(&mut rows).unwrap_or(false) {
      failures.push("scheduled tasks")
    }
    let mut old = std::mem::take(&mut self.versions);
    for r in &mut rows {
      if !r.path.is_absolute() || r.path.to_string_lossy().starts_with(r"\\") {
        continue;
      }
      match r.path.metadata() {
        Ok(m) => {
          let stamp = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
          let (_, [name, publisher, _]) =
            self.versions.entry(r.path.clone()).or_insert_with(|| {
              old
                .remove(&r.path)
                .filter(|v| v.0 == stamp)
                .unwrap_or_else(|| (stamp, info::version(&r.path.to_string_lossy())))
            });
          let file = r
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
          if !name.is_empty()
            && r.group() != 3
            && !matches!(
              file.as_str(),
              "cmd.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "wscript.exe"
                | "cscript.exe"
                | "rundll32.exe"
                | "mshta.exe"
            )
          {
            r.name.clone_from(name)
          }
          if !publisher.is_empty() && r.group() != 3 {
            r.publisher.clone_from(publisher)
          }
        }
        Err(e) => r.missing = e.kind() == std::io::ErrorKind::NotFound,
      }
    }
    Snapshot {
      rows,
      notice: if failures.is_empty() {
        String::new()
      } else {
        format!("Incomplete inventory · {}", failures.join(", "))
      },
      status: services::system_status(),
    }
  }
  pub fn collect(&mut self, job: Option<Box<Job>>) -> Snapshot {
    let mut result = self.inventory();
    if let Some(job) = job {
      let Job(r, remove) = *job;
      if !r.editable() || !result.rows.iter().any(|v| v.same(&r)) {
        result.notice = "Entry changed or unavailable. Refresh and try again.".into();
        return result;
      }
      let outcome = if r.group() == 4 {
        catalog::apply(&r, remove)
      } else {
        classic::apply(&r, remove)
      };
      result = self.inventory();
      if let Err(reason) = outcome {
        result.notice = format!("Startup change failed · {reason}")
      } else if !remove
        && !result
          .rows
          .iter()
          .any(|v| v.source == r.source && v.raw == r.raw && v.state != r.state && v.editable())
      {
        result.notice = "Windows did not confirm the new startup state.".into()
      }
    }
    result
  }
}
/// The Run value of a copy without a shortcut. Tests never touch the real one.
const RUN_NAME: &str = if cfg!(test) {
  "TrayPulse switch test"
} else {
  "TrayPulse Toolkit"
};
/// The tray's startup task in the Store package, or None outside it.
fn store_task() -> Option<::windows::core::Result<StartupTask>> {
  use windows_sys::Win32::{
    Storage::Packaging::Appx::GetCurrentPackageFamilyName, System::Com::CoIncrementMTAUsage,
  };
  let mut n = 0;
  if unsafe { GetCurrentPackageFamilyName(&mut n, null_mut()) } == APPMODEL_ERROR_NO_PACKAGE {
    return None;
  }
  // The task's class stays cached, so what serves it must outlive this thread.
  static KEEP: std::sync::Once = std::sync::Once::new();
  KEEP.call_once(|| unsafe {
    CoIncrementMTAUsage(&mut null_mut());
  });
  Some(StartupTask::GetAsync(&"TrayPulseToolkit".into()).and_then(|task| task.get()))
}
fn is_on(state: StartupTaskState) -> bool {
  matches!(
    state,
    StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
  )
}
/// This user's entries that start `exe`: the installer's Startup shortcut or a Run value.
fn own(exe: &Path) -> Result<Vec<Entry>, String> {
  let mut rows = vec![];
  classic::registry(&mut rows, false, "Run")?;
  classic::folder(&mut rows, false)?;
  let exe = exe.canonicalize().map_err(|e| e.to_string())?;
  rows.retain(|r| r.path.canonicalize().is_ok_and(|p| p == exe));
  Ok(rows)
}
fn started(exe: &Path) -> bool {
  match store_task() {
    Some(task) => task.and_then(|t| t.State()).is_ok_and(is_on),
    None => own(exe).is_ok_and(|rows| rows.iter().any(|r| r.state == State::Enabled)),
  }
}
fn start(exe: &Path, on: bool) -> Result<(), String> {
  if let Some(task) = store_task() {
    let task = task.map_err(|e| e.message())?;
    if on {
      task
        .RequestEnableAsync()
        .and_then(|v| v.get())
        .map_err(|e| e.message())?;
    } else {
      task.Disable().map_err(|e| e.message())?;
    }
  } else {
    let mut rows = own(exe)?;
    if on && rows.is_empty() {
      classic::add_run(RUN_NAME, exe)?;
      rows = own(exe)?;
    }
    let (old, limit) = if on {
      (State::Disabled, usize::from(!started(exe)))
    } else {
      (State::Enabled, rows.len())
    };
    for r in rows.iter().filter(|r| r.state == old).take(limit) {
      classic::apply(r, false)?;
    }
  }
  if started(exe) == on {
    Ok(())
  } else {
    Err("Use Task Manager → Startup apps instead.".into())
  }
}
/// Runs on its own thread: the window's thread is not set up for these Windows calls.
fn apart<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
  std::thread::scope(|s| {
    let work = s.spawn(|| {
      let _reader = Reader::new();
      f()
    });
    work.join().ok()
  })
}
/// Whether this copy's tray, `exe`, starts at sign-in.
pub fn starts(exe: &Path) -> bool {
  apart(|| started(exe)).unwrap_or(false)
}
/// Turns that on or off the way this copy was set up to start, as Task Manager does.
pub fn set_starts(exe: &Path, on: bool) -> Result<(), String> {
  apart(|| start(exe, on)).unwrap_or(Err(String::new()))
}
#[derive(Default)]
pub struct Page {
  pub rows: Vec<Entry>,
  pub visible: Vec<usize>,
  pub first: usize,
  pub selected: Option<usize>,
  pub sort: usize,
  pub desc: bool,
  pub filter: usize,
  pub next: Option<Instant>,
  pub query: String,
  pub notice: String,
  pub loading: bool,
  pub working: bool,
  pub status: String,
  pub hints_dirty: bool,

  pub widths: [i32; 4],
  pub drag: Option<(usize, i32, i32)>,
  pub running: usize,
}
fn width_path() -> Option<PathBuf> {
  Some(
    PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
      .join("TrayPulse Toolkit")
      .join("startup-widths.txt"),
  )
}
impl Page {
  pub fn new() -> Self {
    let mut p = Self {
      loading: true,
      ..Default::default()
    };
    if let Some(text) = width_path().and_then(|f| std::fs::read_to_string(f).ok()) {
      for (n, v) in p.widths.iter_mut().zip(text.split_whitespace()) {
        *n = v.parse::<i32>().unwrap_or(0).clamp(0, 900);
      }
    }
    p
  }
  pub fn save(&self) {
    if let Some(file) = width_path() {
      if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
      }
      let _ = std::fs::write(file, self.widths.map(|n| n.to_string()).join(" "));
    }
  }
  pub fn slots(l: Layout) -> usize {
    ((l.height - FOOT - SUMMARY - LIST) / ROW).max(1) as usize
  }
  pub fn edges(&self, l: Layout) -> [i32; 6] {
    let mut edges = [MARGIN; 6];
    let end = l.width - MARGIN - BAR;
    let width = end - MARGIN;
    let mut sizes = [
      width * 16 / 100,
      width * 12 / 100,
      (width / 10).max(114),
      width * 15 / 100,
    ];
    let mins = [105, 78, 108, 120];
    for i in 0..4 {
      if self.widths[i] != 0 {
        sizes[i] = self.widths[i].max(mins[i]);
      }
    }
    let mut excess = (sizes.iter().sum::<i32>() + 150 - width).max(0);
    for i in [0, 1, 3, 2] {
      let reduce = (sizes[i] - mins[i]).min(excess);
      sizes[i] -= reduce;
      excess -= reduce;
    }
    for i in 0..4 {
      edges[i + 1] = edges[i] + sizes[i];
    }
    edges[5] = end;
    edges
  }

  pub fn refresh(&mut self, result: Snapshot, l: Layout) {
    self.next = Some(Instant::now() + Duration::from_secs(10));
    self.loading = false;
    self.working = false;
    self.notice = result.notice;
    self.status = result.status;
    if self.rows != result.rows {
      self.selected = self.selection().and_then(|s| {
        result
          .rows
          .iter()
          .position(|r| r.source == s.source && r.raw == s.raw)
      });
      self.rows = result.rows;
      self.rebuild(l);
    }
  }
  pub fn rebuild(&mut self, l: Layout) {
    self.hints_dirty = true;
    let q = self.query.trim().to_lowercase();
    self.visible.clear();
    self.running = 0;
    for (i, r) in self.rows.iter().enumerate() {
      if (self.filter == 0 || r.group() == self.filter) && r.matches(&q) {
        self.visible.push(i);
        self.running += usize::from(matches!(r.state, State::Enabled | State::Managed))
      }
    }
    self
      .visible
      .sort_by_cached_key(|&i| self.rows[i].text(self.sort).to_lowercase());
    if self.desc {
      self.visible.reverse()
    }
    self.selected = self.selected.filter(|i| self.visible.contains(i));
    self.first = self
      .first
      .min(self.visible.len().saturating_sub(Self::slots(l)))
  }
  pub fn selection(&self) -> Option<&Entry> {
    self.selected.and_then(|i| self.rows.get(i))
  }
  pub fn choose(&mut self, pos: usize, l: Layout) {
    self.hints_dirty = true;
    if let Some(&n) = self.visible.get(pos) {
      self.selected = Some(n);

      self.first = self
        .first
        .clamp((pos + 1).saturating_sub(Self::slots(l)), pos);
    }
  }
  pub fn navigate(&mut self, key: u16, l: Layout) {
    let n = self.visible.len();
    if n == 0 {
      return;
    }
    let current = self.visible.iter().position(|&i| Some(i) == self.selected);
    let i = current.unwrap_or_default();
    let page = Self::slots(l);
    let pos = match key {
      VK_HOME => 0,
      VK_END => n - 1,
      VK_UP => i.saturating_sub(1),
      VK_DOWN => current.map_or(0, |v| v + 1),
      VK_PRIOR => i.saturating_sub(page),
      VK_NEXT => i + page,

      _ => return,
    };
    self.choose(pos.min(n - 1), l);
  }
  pub fn enabled(&self, id: usize) -> bool {
    match id {
      2 | 9 | 20..=24 | 37 => true,
      _ => self.selection().is_some_and(|r| match id {
        1 => r.path.is_absolute() && !r.missing,
        3 => !self.working && r.editable(),
        14 => !self.working && r.editable() && r.group() != 3,
        7 => !r.command.is_empty(),
        _ => false,
      }),
    }
  }
  pub unsafe fn menu(&self, hwnd: HWND, kind: usize) -> usize {
    let m = CreatePopupMenu();
    let add = |menu, id, title: &str, checked: bool| {
      let flags =
        if self.enabled(id) { 0 } else { MF_GRAYED } | if checked { MF_CHECKED } else { 0 };
      AppendMenuW(menu, flags, id, info::wide(title).as_ptr());
    };

    if kind == 1 {
      for (i, name) in [
        "All",
        "Registry",
        "Startup folder",
        "App package",
        "Scheduled task",
      ]
      .iter()
      .enumerate()
      {
        add(m, 20 + i, name, self.filter == i)
      }
    } else {
      add(
        m,
        3,
        if self.selection().is_some_and(|r| r.state == State::Enabled) {
          "Disable…"
        } else {
          "Enable…"
        },
        false,
      );
      add(m, 1, "Open file location\tEnter", false);
      add(m, 7, "Copy command\tCtrl+C", false);
      add(m, 9, "Refresh\tF5", false);
      add(m, 37, "Clear filters", false);
      if self.selection().is_some_and(|r| r.group() != 3) {
        add(m, 14, "Remove…\tDel", false)
      }
    }
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let id = TrackPopupMenu(
      m,
      TPM_RETURNCMD | TPM_RIGHTBUTTON,
      pt.x,
      pt.y,
      0,
      hwnd,
      null(),
    ) as usize;
    DestroyMenu(m);
    id
  }
}

impl Window {
  pub(super) unsafe fn startup_action(&mut self, hwnd: HWND, id: usize) {
    let page = self.startup.as_mut().unwrap();
    if !page.enabled(id) {
      return;
    }
    match id {
      2 => {
        let cmd = page.menu(hwnd, 0);
        self.startup_action(hwnd, cmd);
        return;
      }
      9 => {
        page.next = None;
        self.tick();
        return;
      }
      20..=24 | 37 => {
        page.filter = if id == 37 { 0 } else { id - 20 };
        if id == 37 {
          page.query.clear();
          SetWindowTextW(self.edit, w!(""));
        }
        page.first = 0;
        page.rebuild(self.layout)
      }
      _ => {
        let Some(r) = page.selection() else { return };
        match id {
          1 => {
            if let Some(root) = std::env::var_os("SystemRoot") {
              let _ = std::process::Command::new(PathBuf::from(root).join("explorer.exe"))
                .arg(format!("/select,{}", r.path.display()))
                .spawn();
            }
          }
          7 => {
            tools::clipboard(hwnd, &r.command);
          }
          3 | 14 => {
            if self.busy {
              page.notice = "Refreshing startup items. Try again shortly.".into()
            } else {
              let verb = if id == 14 {
                "Remove"
              } else if r.state == State::Enabled {
                "Disable"
              } else {
                "Enable"
              };
              let extra = if id != 14 {
                ""
              } else {
                match r.source {
                  Source::Folder(..) => {
                    "\n\nThis permanently deletes the item in the Startup folder."
                  }
                  Source::Task(..) => {
                    "\n\nThis deletes the entire scheduled task, including its other triggers."
                  }
                  _ => "\n\nThis deletes the Run value.",
                }
              };
              let msg = format!(
                "{verb} {}?\n\n{}\n{}\n{}{extra}",
                r.name, r.location, r.raw, r.command
              );
              if MessageBoxW(
                hwnd,
                info::wide(&msg).as_ptr(),
                w!("TrayPulse Toolkit — Startup"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
              ) == IDYES
              {
                self.busy = self
                  .request
                  .try_send(Request::Startup(Some(Box::new(Job(r.clone(), id == 14)))))
                  .is_ok();
                page.working = self.busy;
                page.notice = "Updating startup item…".into();
              }
            }
          }
          _ => {}
        }
      }
    }
    self.update(hwnd);
  }
  pub(super) unsafe fn startup_click(
    &mut self,
    hwnd: HWND,
    x: i32,
    y: i32,
    right: bool,
    double: bool,
  ) {
    let l = self.layout;
    let page = self.startup.as_mut().unwrap();
    let edges = page.edges(l);
    let mut id = 0;
    if (TITLE_BAR..STRIP).contains(&y) {
      id = BUTTONS
        .iter()
        .position(|(r, _, _)| (x - l.width + r).abs() <= 16)
        .map_or(0, |i| i + 1);
    } else if (STRIP..LIST).contains(&y) {
      if right {
        id = page.menu(hwnd, 1);
      } else if let Some(i) = (1..5).find(|&i| (x - edges[i]).abs() < 4) {
        if double {
          page.widths[i - 1] = 0;
          page.save();
        } else {
          page.drag = Some((i - 1, x, edges[i] - edges[i - 1]));
          SetCapture(hwnd);
        }
      } else if (edges[4] - 28..edges[4]).contains(&x) {
        id = page.menu(hwnd, 1);
      } else if let Some(i) = (0..5).find(|&i| x >= edges[i] && x < edges[i + 1]) {
        page.desc = page.sort == i && !page.desc;
        page.sort = i;
        page.first = 0;
        page.rebuild(l);
      }
    } else if (LIST..l.height - FOOT - SUMMARY).contains(&y) {
      let pos = page.first + ((y - LIST) / ROW) as usize;
      if pos < page.visible.len() {
        page.choose(pos, l);
        if double {
          id = 1;
        } else if !right && (edges[2] + 6..edges[2] + 42).contains(&x) {
          id = 3;
        }
      } else {
        page.selected = None;
      }
      if right {
        id = page.menu(hwnd, 0);
      }
    } else if y >= l.height - FOOT - SUMMARY && y < l.height - FOOT && page.filter != 0 {
      id = 20;
    }
    self.update(hwnd);
    if id != 0 {
      self.startup_action(hwnd, id);
    }
  }
  pub(super) unsafe fn startup_scroll(&mut self, hwnd: HWND, code: i32, delta: isize) {
    let p = self.startup.as_mut().unwrap();
    p.hints_dirty = true;
    let slots = Page::slots(self.layout);
    p.first = match code {
      SB_TOP => 0,
      SB_BOTTOM => p.visible.len(),
      SB_LINEUP => p.first.saturating_sub(1),
      SB_LINEDOWN => p.first + 1,
      SB_PAGEUP => p.first.saturating_sub(slots),
      SB_PAGEDOWN => p.first + slots,
      _ => p.first.saturating_add_signed(delta),
    };
    self.update(hwnd);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn quoted_and_unquoted_targets_preserve_spaces() {
    let exe = r"C:\Program Files\Example App.exe";
    for s in [
      exe.to_owned(),
      command(exe, "--flag"),
      format!("{exe} --flag"),
    ] {
      assert_eq!(target(&s, ""), Path::new(exe))
    }
  }
  #[test]
  fn filtering_never_retargets_a_selection() {
    let l = Layout::new(1100, 700, false);
    let entry = |source, state| {
      Entry::new(
        source,
        "original",
        "location",
        state,
        PathBuf::new(),
        "app.exe --argument".into(),
      )
    };
    let mut p = Page {
      rows: vec![
        entry(Source::Run(false, "Run"), State::Enabled),
        entry(Source::Run(true, "Run32"), State::Enabled),
        entry(Source::Package("family".into(), false), State::Disabled),
        entry(Source::Task("owner".into()), State::Blocked),
      ],
      ..Default::default()
    };
    assert!(!p.rows[0].same(&p.rows[1]));
    p.rebuild(l);
    p.choose(0, l);
    assert!(p.enabled(14));
    p.filter = 3;
    p.rebuild(l);
    assert!(!p.enabled(14));
    assert!(p.selection().is_none());
    p.choose(0, l);
    assert!(!p.enabled(14));
    assert!(p.enabled(3));
    p.filter = 4;
    p.rebuild(l);
    p.choose(0, l);
    assert!(!p.enabled(3));
    assert!(!p.enabled(14));
    p.query = "--ARGUMENT".into();
    p.rebuild(l);
    assert_eq!(p.visible.len(), 1);
  }
  #[test]
  #[ignore = "changes this user's startup entries, and in a package its startup task"]
  fn switch_follows_how_this_copy_starts() {
    let exe = std::env::current_exe().unwrap();
    let packaged = apart(|| store_task().is_some()).unwrap();
    let find = || apart(|| own(&exe).unwrap()).unwrap();
    let before = find().len();
    let was = starts(&exe);
    let clock = Instant::now();
    starts(&exe);
    println!(
      "packaged={packaged} entries={before} on={was} read={:?}",
      clock.elapsed()
    );
    for on in [!was, was, !was, was] {
      set_starts(&exe, on).unwrap();
      assert_eq!(starts(&exe), on);
    }
    // An existing shortcut or task is reused; only a copy without one gets a Run value.
    let rows = find();
    assert_eq!(rows.len(), if packaged { 0 } else { before.max(1) });
    if before == 0 {
      for r in &rows {
        classic::apply(r, true).unwrap();
      }
      assert!(find().is_empty());
    }
  }
  #[test]
  #[ignore = "read-only local inventory benchmark"]
  fn inventory() {
    let mut reader = Reader::new();
    for _ in 0..2 {
      let start = Instant::now();
      let result = reader.inventory();
      println!(
        "groups={:?} elapsed={:?} partial={}",
        [1, 2, 3, 4].map(|g| result.rows.iter().filter(|r| r.group() == g).count()),
        start.elapsed(),
        !result.notice.is_empty()
      );
    }
  }
}
