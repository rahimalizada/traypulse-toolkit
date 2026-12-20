//! Services page state and commands for the native window.
use super::*;
use std::{path::PathBuf, sync::Arc};
use windows_sys::Win32::System::Services::*;
mod scm;
pub use scm::Reader;

pub const LIST: i32 = STRIP + 31;
pub const SUMMARY: i32 = 26;
pub const COLUMNS: [&str; 6] = [
  "Service",
  "Name",
  "PID",
  "Status",
  "Startup type",
  "Description",
];
pub const BUTTONS: [(i32, &str, &str); 5] = [
  (165, "\u{e768}", "Start"),
  (134, "\u{e71a}", "Stop"),
  (103, "\u{e72c}", "Restart"),
  (56, "\u{e81d}", "Go to process"),
  (25, "\u{e712}", "More service actions"),
];
pub const STARTS: [(u32, bool, &str); 4] = [
  (SERVICE_AUTO_START, false, "Automatic"),
  (SERVICE_AUTO_START, true, "Automatic (Delayed Start)"),
  (SERVICE_DEMAND_START, false, "Manual"),
  (SERVICE_DISABLED, false, "Disabled"),
];

#[derive(Default, PartialEq, Clone)]
struct Meta {
  start: u32,
  delayed: Option<u32>,
  protected: Option<u32>,
  account: String,
  path: String,
  dependencies: Vec<String>,
  description: String,
  packaged: bool,
}
#[derive(Clone, Default)]
pub struct Service {
  pub name: String,
  pub display: String,
  meta: Arc<Meta>,
  pub state: u32,
  pub pid: u32,
  stop: bool,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Action {
  Start,
  Stop,
  Restart,
  Startup(u32, bool),
  Delete,
}
impl Action {
  fn from_id(id: usize) -> Option<Self> {
    Some(match id {
      1 => Self::Start,
      2 => Self::Stop,
      3 => Self::Restart,
      10..=13 => {
        let (v, delay, _) = STARTS[id - 10];
        Self::Startup(v, delay)
      }
      14 => Self::Delete,
      _ => return None,
    })
  }
}
impl Service {
  pub fn status(&self) -> &'static str {
    match self.state {
      SERVICE_RUNNING => "Running",
      SERVICE_STOPPED => "Stopped",
      SERVICE_START_PENDING => "Starting",
      SERVICE_STOP_PENDING => "Stopping",
      SERVICE_CONTINUE_PENDING => "Resuming",
      SERVICE_PAUSE_PENDING => "Pausing",
      SERVICE_PAUSED => "Paused",
      _ => "Unknown",
    }
  }
  pub fn startup(&self) -> &'static str {
    if self.meta.path.is_empty() {
      return "—";
    }
    match self.meta.start {
      SERVICE_BOOT_START => "Boot",
      SERVICE_SYSTEM_START => "System",
      SERVICE_AUTO_START if self.meta.delayed.is_none() => "Automatic (?)",
      n => STARTS
        .iter()
        .find(|(v, d, _)| {
          *v == n && *d == (n == SERVICE_AUTO_START && self.meta.delayed == Some(1))
        })
        .map_or("—", |s| s.2),
    }
  }
  pub fn text(&self, col: usize) -> &str {
    match col {
      0 => &self.display,
      1 => &self.name,
      3 => self.status(),
      4 => self.startup(),
      5 => &self.meta.description,
      _ => "",
    }
  }
  pub fn pid_text(&self) -> String {
    if self.pid == 0 {
      String::new()
    } else {
      self.pid.to_string()
    }
  }
  pub fn packaged(&self) -> bool {
    self.meta.packaged
  }
  pub fn protected(&self) -> bool {
    self.meta.protected.is_some_and(|n| n != 0)
  }
  fn allowed(&self, action: Action) -> bool {
    if self.meta.protected != Some(0)
      || self.meta.path.is_empty()
      || !matches!(
        self.state,
        SERVICE_STOPPED | SERVICE_RUNNING | SERVICE_PAUSED
      )
    {
      return false;
    }
    let enabled = self.meta.start != SERVICE_DISABLED;
    let can_stop = self.state != SERVICE_STOPPED && self.stop;
    match action {
      Action::Start => self.state == SERVICE_STOPPED && enabled,
      Action::Stop => can_stop,
      Action::Restart => can_stop && enabled,
      Action::Startup(value, delay) => {
        self.meta.start != value
          || (value == SERVICE_AUTO_START && self.meta.delayed != Some(delay as u32))
      }
      Action::Delete => true,
    }
  }
  fn matches(&self, needle: &str, column: Option<usize>) -> bool {
    needle.is_empty()
      || (0..6).any(|i| {
        column.is_none_or(|c| i == c)
          && if i == 2 {
            self.pid_text().contains(needle)
          } else {
            self.text(i).to_lowercase().contains(needle)
          }
      })
      || (column.is_none()
        && ((self.packaged() && needle == "packaged")
          || (self.protected() && needle == "protected")))
  }
  fn line(&self) -> String {
    format!(
      "{}\t{}\t{}\t{}\t{}\t{}",
      self.display,
      self.name,
      self.pid_text(),
      self.status(),
      self.startup(),
      self.meta.description
    )
  }
  fn details(&self) -> String {
    let mut text = format!(
      "{} ({})\n{}    {}    PID {}\n\n{}",
      self.display,
      self.name,
      self.status(),
      self.startup(),
      self.pid_text(),
      self.meta.description
    );
    if self.packaged() {
      text.push_str("\nPackaged app service");
    }
    if self.protected() {
      text.push_str("\nWindows launch protection enabled");
    }
    if self.meta.protected.is_none() {
      text.push_str("\nProtection status unavailable. Controls are disabled.");
    }
    if !self.meta.dependencies.is_empty() {
      text += &format!("\n\nDepends on {}", self.meta.dependencies.join(", "));
    }
    text
  }
  fn confirm(&self, hwnd: HWND, id: usize) -> bool {
    let verb = match id {
      1 => "Start",
      2 => "Stop",
      3 => "Restart",
      14 => "Delete",
      _ => "Change startup type for",
    };
    let mut text = format!("{verb} {} ({})?", self.display, self.name);
    if (10..=13).contains(&id) {
      text += &format!("\n\n{} → {}", self.startup(), STARTS[id - 10].2);
    }
    if self.packaged() {
      text.push_str("\n\nThis service belongs to a packaged app. Windows may restrict changes.");
    }
    if matches!(id, 2 | 3 | 13 | 14) {
      text.push_str("\n\nApplications using this service may stop working.");
    }
    if id == 14 {
      text.push_str(
        "\n\nThis permanently removes the service configuration. Its executable stays on disk.",
      );
      if self.state != SERVICE_STOPPED {
        text.push_str("\nThe service is active. Deletion will remain pending until it stops.");
      }
      let path = self.meta.path.to_lowercase();
      if path.contains("%systemroot%")
        || path.contains("\\windows\\")
        || std::env::var("SystemRoot").is_ok_and(|root| path.contains(&root.to_lowercase()))
      {
        text.push_str("\nWarning: this may be a Windows system service.");
      }
    }
    unsafe {
      MessageBoxW(
        hwnd,
        info::wide(&text).as_ptr(),
        w!("Confirm service change"),
        MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2,
      ) == IDYES
    }
  }
}
pub struct Job(pub Service, pub Action);
pub struct ResultSet {
  pub rows: Result<Vec<Service>, u32>,
  pub outcome: Option<String>,
  status: String,
}
pub(super) fn system_status() -> String {
  use windows_sys::Win32::System::{ProcessStatus::*, SystemInformation::GetTickCount64};
  unsafe {
    let mut p: PERFORMANCE_INFORMATION = zeroed();
    if K32GetPerformanceInfo(&mut p, size_of_val(&p) as u32) == 0 {
      return String::new();
    }
    let up = GetTickCount64() / 60000;
    format!(
      "Threads  {}     Handles  {}     Cached  {}     Paged pool  {}     Up time  {}d {}h",
      p.ThreadCount,
      p.HandleCount,
      bytes((p.SystemCache * p.PageSize) as f64),
      bytes((p.KernelPaged * p.PageSize) as f64),
      up / 1440,
      up / 60 % 24
    )
  }
}
fn failure(code: u32) -> String {
  match code {
    ERROR_ACCESS_DENIED => {
      "Access denied. Check administrator rights or service protection.".into()
    }
    ERROR_SERVICE_DOES_NOT_EXIST => "The service no longer exists.".into(),
    ERROR_SERVICE_MARKED_FOR_DELETE => "Windows has marked the service for deletion.".into(),
    ERROR_DEPENDENT_SERVICES_RUNNING => {
      "Stop dependent services first. No dependents were stopped.".into()
    }
    ERROR_SERVICE_DEPENDENCY_FAIL => "A required service could not start.".into(),
    ERROR_SERVICE_DISABLED => "The service is disabled.".into(),
    ERROR_SERVICE_CANNOT_ACCEPT_CTRL => "The service cannot accept commands right now.".into(),
    ERROR_TIMEOUT => {
      "Restart timed out waiting for the service to stop. Check its current state.".into()
    }
    ERROR_RETRY => "Service state or configuration changed. Review the refreshed row.".into(),
    ERROR_PARTIAL_COPY => "Startup type changed only partially. Review the current setting.".into(),
    _ => format!(
      "Windows error {code}. {}",
      std::io::Error::from_raw_os_error(code as i32)
    ),
  }
}
impl Reader {
  pub fn collect(&mut self, job: Option<Job>, force: bool) -> ResultSet {
    let outcome = job.map(|Job(row, action)| {
      let result = scm::execute(&row, action)
        .map(String::from)
        .unwrap_or_else(failure);
      format!("{} — {result}", row.name)
    });
    let rows = self.read(force || outcome.is_some());
    ResultSet {
      rows,
      outcome,
      status: system_status(),
    }
  }
}

#[derive(Default)]
pub struct Page {
  pub rows: Vec<Service>,
  pub visible: Vec<usize>,
  pub first: usize,
  pub selected: String,
  pub sort: usize,
  pub desc: bool,
  pub filter: usize,
  pub column: Option<usize>,
  pub query: String,
  pub notice: String,
  pub loading: bool,
  pub working: bool,
  pub status: String,
  pub hints_dirty: bool,
  pub force: bool,
  pub widths: [i32; 5],
  pub drag: Option<(usize, i32, i32)>,
  pub running: usize,
}
fn width_path() -> Option<PathBuf> {
  Some(
    PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
      .join("TrayPulse Toolkit")
      .join("service-widths.txt"),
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
  pub fn edges(&self, l: Layout) -> [i32; 7] {
    let mut edges = [MARGIN; 7];
    let end = l.width - MARGIN - BAR;
    let width = end - MARGIN;
    let mut sizes = [width * 20 / 100, width * 11 / 100, 58, 91, 172];
    let mins = [100, 70, 52, 75, 104];
    for i in 0..5 {
      if self.widths[i] != 0 {
        sizes[i] = self.widths[i].max(mins[i]);
      }
    }
    let mut excess = (sizes.iter().sum::<i32>() + 150 - width).max(0);
    for i in [0, 1, 4, 3, 2] {
      let reduce = (sizes[i] - mins[i]).min(excess);
      sizes[i] -= reduce;
      excess -= reduce;
    }
    for i in 0..5 {
      edges[i + 1] = edges[i] + sizes[i];
    }
    edges[6] = end;
    edges
  }
  pub fn refresh(&mut self, result: ResultSet, l: Layout) {
    self.status = result.status;
    self.loading = false;
    self.working = false;
    if let Some(text) = result.outcome {
      self.notice = text;
    }
    match result.rows {
      Ok(rows) => {
        if rows.len() == self.rows.len()
          && rows.iter().zip(&self.rows).all(|(a, b)| {
            a.state == b.state
              && a.pid == b.pid
              && a.stop == b.stop
              && a.name == b.name
              && a.display == b.display
              && Arc::ptr_eq(&a.meta, &b.meta)
          })
        {
          return;
        }
        self.rows = rows;
        if !self.rows.iter().any(|r| r.name == self.selected) {
          self.selected.clear();
        }
      }
      Err(c) => {
        self.rows.clear();
        self.notice = failure(c);
      }
    }
    self.rebuild(l);
  }
  pub fn rebuild(&mut self, l: Layout) {
    self.hints_dirty = true;
    let needle = self.query.trim().to_lowercase();
    self.visible.clear();
    self.running = 0;
    for (i, r) in self.rows.iter().enumerate() {
      if ((self.filter == 0)
        || (self.filter == 1 && r.state == SERVICE_RUNNING)
        || (self.filter == 2 && r.state == SERVICE_STOPPED))
        && r.matches(&needle, self.column)
      {
        self.visible.push(i);
        self.running += usize::from(r.state == SERVICE_RUNNING);
      }
    }
    let col = self.sort;
    let keys: Vec<_> = if col == 2 {
      vec![]
    } else {
      self
        .rows
        .iter()
        .map(|row| row.text(col).to_lowercase())
        .collect()
    };
    self.visible.sort_unstable_by(|&a, &b| {
      let order = if col == 2 {
        self.rows[a].pid.cmp(&self.rows[b].pid)
      } else {
        keys[a].cmp(&keys[b])
      };
      (if self.desc { order.reverse() } else { order })
        .then_with(|| self.rows[a].name.cmp(&self.rows[b].name))
    });
    self.first = self
      .first
      .min(self.visible.len().saturating_sub(Self::slots(l)));
  }
  pub fn selection(&self) -> Option<&Service> {
    self
      .visible
      .iter()
      .map(|&i| &self.rows[i])
      .find(|s| s.name == self.selected)
  }
  pub fn choose(&mut self, pos: usize, l: Layout) {
    self.hints_dirty = true;
    if let Some(&n) = self.visible.get(pos) {
      self.selected = self.rows[n].name.clone();
      self.notice.clear();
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
    let current = self
      .visible
      .iter()
      .position(|&i| self.rows[i].name == self.selected);
    let i = current.unwrap_or_default();
    let page = Self::slots(l);
    let pos = match key {
      VK_HOME => 0,
      VK_END => n - 1,
      VK_UP => i.saturating_sub(1),
      VK_DOWN => current.map_or(0, |v| v + 1),
      VK_PRIOR => i.saturating_sub(page),
      VK_NEXT => i + page,
      VK_A..=VK_Z | VK_0..=VK_9 => {
        let start = current.map_or(0, |v| v + 1);
        let Some(pos) = (0..n).map(|j| (j + start) % n).find(|&j| {
          self.rows[self.visible[j]]
            .display
            .as_bytes()
            .first()
            .is_some_and(|c| c.to_ascii_uppercase() == key as u8)
        }) else {
          return;
        };
        pos
      }
      _ => return,
    };
    self.choose(pos.min(n - 1), l);
  }
  pub fn enabled(&self, id: usize) -> bool {
    if self.working {
      return false;
    }
    if matches!(id, 5 | 8 | 9 | 20..=40) {
      return true;
    }
    self.selection().is_some_and(|s| match id {
      4 => s.pid != 0 && matches!(s.state, SERVICE_RUNNING | SERVICE_PAUSED),
      6 | 7 | 15 => true,
      _ => Action::from_id(id).is_some_and(|a| s.allowed(a)),
    })
  }
  pub unsafe fn menu(&self, hwnd: HWND, kind: usize) -> usize {
    let m = CreatePopupMenu();
    let add = |menu, id, title: &str, checked: bool| {
      let flags =
        if self.enabled(id) { 0 } else { MF_GRAYED } | if checked { MF_CHECKED } else { 0 };
      AppendMenuW(menu, flags, id, info::wide(title).as_ptr());
    };
    match kind {
      1 => {
        for (i, label) in ["All", "Running", "Stopped"].iter().enumerate() {
          add(m, 20 + i, label, self.filter == i);
        }
      }
      2 => {
        add(m, 30, "Search all columns", self.column.is_none());
        for (i, label) in COLUMNS.iter().enumerate() {
          add(m, 31 + i, label, self.column == Some(i));
        }
        add(m, 37, "Clear all filters", false);
      }
      _ => {
        for (id, label) in [(1, "Start"), (2, "Stop"), (3, "Restart")] {
          add(m, id, label, false);
        }
        let sub = CreatePopupMenu();
        for (i, (_, _, label)) in STARTS.iter().enumerate() {
          add(
            sub,
            10 + i,
            label,
            self.selection().is_some_and(|s| s.startup() == *label),
          );
        }
        AppendMenuW(m, MF_POPUP, sub as usize, w!("Startup type"));
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        for (id, label) in [
          (4, "Go to process\tEnter"),
          (15, "Service details"),
          (6, "Copy service name"),
          (7, "Copy row\tCtrl+C"),
          (8, "Open Windows Services"),
          (9, "Refresh\tF5"),
          (37, "Clear all filters"),
          (14, "Delete…\tDel"),
        ] {
          add(m, id, label, false);
        }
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
  pub(super) unsafe fn service_bar(&mut self) {
    let p = self.services.as_mut().unwrap();
    let slots = Page::slots(self.layout);
    p.first = p.first.min(p.visible.len().saturating_sub(slots));
    let si = SCROLLINFO {
      cbSize: size_of::<SCROLLINFO>() as u32,
      fMask: SIF_PAGE | SIF_RANGE | SIF_POS | SIF_DISABLENOSCROLL,
      nMax: p.visible.len().saturating_sub(1) as i32,
      nPage: slots as u32,
      nPos: p.first as i32,
      ..zeroed()
    };
    SendMessageW(self.bar, SBM_SETSCROLLINFO, 1, &si as *const _ as isize);
  }
  pub(super) unsafe fn service_action(&mut self, hwnd: HWND, mut id: usize) {
    let page = self.services.as_mut().unwrap();
    if id == 5 {
      id = page.menu(hwnd, 0);
    }
    if id == 0 || !page.enabled(id) {
      return;
    }
    match id {
      8 => {
        let ok = std::env::var_os("SystemRoot").is_some_and(|root| {
          let sys = PathBuf::from(root).join("System32");
          std::process::Command::new(sys.join("mmc.exe"))
            .arg(sys.join("services.msc"))
            .spawn()
            .is_ok()
        });
        if !ok {
          page.notice = "Windows could not open the Services console.".into();
        }
      }
      9 => {
        page.force = true;
        page.notice.clear();
        self.tick();
      }
      20..=22 => {
        page.filter = id - 20;
        page.first = 0;
        page.rebuild(self.layout);
      }
      30..=37 => {
        page.column = (31..=36).contains(&id).then(|| id - 31);
        page.first = 0;
        if id == 37 {
          page.query.clear();
          page.filter = 0;
          SetWindowTextW(self.edit, w!(""));
          SetFocus(hwnd);
        } else {
          focus_search(self.edit);
          SendMessageW(self.edit, EM_SETSEL, 0, -1);
        }
        page.rebuild(self.layout);
      }
      _ => {
        let Some(item) = page.selection() else {
          return;
        };
        match id {
          4 => {
            self.service_target = Some((item.pid, item.name.clone()));
            self.switch_page(hwnd, "Processes");
            self.tick();
          }
          6 | 7 => {
            tools::clipboard(
              hwnd,
              &if id == 6 {
                item.name.clone()
              } else {
                item.line()
              },
            );
            page.notice = if id == 6 {
              "Service name copied"
            } else {
              "Row copied"
            }
            .into();
          }
          15 => {
            MessageBoxW(
              hwnd,
              info::wide(&item.details()).as_ptr(),
              w!("Service details"),
              MB_OK,
            );
          }
          _ => {
            let Some(action) = Action::from_id(id) else {
              return;
            };
            if self.busy {
              page.notice = "Refreshing services. Try again shortly.".into();
            } else if item.confirm(hwnd, id) {
              let job = Job(item.clone(), action);
              if self
                .request
                .try_send(Request::Services(Some(job), true))
                .is_ok()
              {
                self.busy = true;
                page.notice = format!("Waiting for Windows — {}", item.name);
                page.working = true;
              } else {
                page.notice = "Could not send the request. Refresh and try again.".into();
              }
            }
          }
        }
      }
    }
    self.update(hwnd);
  }
  pub(super) unsafe fn service_click(
    &mut self,
    hwnd: HWND,
    x: i32,
    y: i32,
    right: bool,
    double: bool,
  ) {
    let l = self.layout;
    let page = self.services.as_mut().unwrap();
    let edges = page.edges(l);
    let mut id = 0;
    if (36..STRIP).contains(&y) {
      id = BUTTONS
        .iter()
        .position(|(r, _, _)| (x - l.width + r).abs() <= 14)
        .map_or(0, |i| i + 1);
    } else if (STRIP..LIST).contains(&y) {
      if right {
        id = page.menu(hwnd, 2);
      } else if let Some(i) = (1..6).find(|&i| (x - edges[i]).abs() < 4) {
        if double {
          page.widths[i - 1] = 0;
          page.save();
        } else {
          page.drag = Some((i - 1, x, edges[i] - edges[i - 1]));
          SetCapture(hwnd);
        }
      } else if (edges[4] - 26..edges[4]).contains(&x) {
        id = page.menu(hwnd, 1);
      } else if let Some(i) = (0..6).find(|&i| x >= edges[i] && x < edges[i + 1]) {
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
          id = if page.enabled(4) { 4 } else { 15 };
        }
      } else {
        page.selected.clear();
      }
      if right {
        id = page.menu(hwnd, 0);
      }
    } else if y >= l.height - FOOT - SUMMARY && y < l.height - FOOT && page.filter != 0 {
      id = 20;
    } else if y >= l.height - FOOT && l.width - x < 200 {
      self.perf_action(hwnd, 6);
      return;
    }
    self.update(hwnd);
    if id != 0 {
      self.service_action(hwnd, id);
    }
  }
  pub(super) unsafe fn service_scroll(&mut self, hwnd: HWND, code: i32, delta: isize) {
    let p = self.services.as_mut().unwrap();
    p.hints_dirty = true;
    let slots = Page::slots(self.layout);
    p.first = match code {
      SB_TOP => 0,
      SB_BOTTOM => p.visible.len(),
      SB_LINEUP => p.first.saturating_sub(1),
      SB_LINEDOWN => p.first + 1,
      SB_PAGEUP => p.first.saturating_sub(slots),
      SB_PAGEDOWN => p.first + slots,
      SB_THUMBPOSITION | SB_THUMBTRACK => {
        let mut info = SCROLLINFO {
          cbSize: size_of::<SCROLLINFO>() as u32,
          fMask: SIF_TRACKPOS,
          ..zeroed()
        };
        SendMessageW(self.bar, SBM_GETSCROLLINFO, 0, &mut info as *mut _ as isize);
        info.nTrackPos.max(0) as usize
      }
      _ => p.first.saturating_add_signed(delta),
    };
    self.update(hwnd);
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  fn service(name: &str, state: u32) -> Service {
    Service {
      name: name.into(),
      display: name.into(),
      state,
      stop: true,
      meta: Arc::new(Meta {
        path: "example".into(),
        protected: Some(0),
        start: SERVICE_DEMAND_START,
        ..Default::default()
      }),
      ..Default::default()
    }
  }
  #[test]
  fn pending_protected_and_unreadable_are_read_only() {
    for mut s in [
      service("a", SERVICE_START_PENDING),
      service("b", SERVICE_RUNNING),
      service("c", SERVICE_STOPPED),
    ] {
      if s.name == "b" {
        Arc::make_mut(&mut s.meta).protected = Some(1);
      }
      if s.name == "c" {
        Arc::make_mut(&mut s.meta).protected = None;
      }
      for id in [1, 2, 3, 10, 11, 12, 13, 14] {
        assert!(!s.allowed(Action::from_id(id).unwrap()));
      }
    }
  }
  #[test]
  fn filters_retain_identity_and_disable_hidden_actions() {
    let l = Layout::new(920, 600, false);
    let mut p = Page {
      rows: vec![
        service("Alpha", SERVICE_RUNNING),
        service("Able", SERVICE_STOPPED),
      ],
      ..Default::default()
    };
    p.rebuild(l);
    p.navigate(VK_A, l);
    assert_eq!(p.selected, "Able");
    p.navigate(VK_A, l);
    assert!(p.enabled(2));
    p.filter = 2;
    p.rebuild(l);
    assert!(!p.enabled(2));
    assert!(p.selection().is_none());
    p.filter = 0;
    p.rebuild(l);
    assert_eq!(p.selection().unwrap().name, "Alpha");
    p.navigate(VK_A, l);
    assert_eq!(p.selected, "Able");
    p.query = "manual".into();
    p.column = Some(4);
    p.rebuild(l);
    assert_eq!(p.visible.len(), 2);
    p.column = Some(1);
    p.rebuild(l);
    assert!(p.visible.is_empty());
  }
  #[test]
  fn disabled_service_cannot_restart() {
    let mut s = service("test", SERVICE_RUNNING);
    Arc::make_mut(&mut s.meta).start = SERVICE_DISABLED;
    assert!(s.allowed(Action::Stop));
    assert!(!s.allowed(Action::Restart));
    assert!(!s.allowed(Action::Startup(SERVICE_DISABLED, false)));
    assert!(s.allowed(Action::Startup(SERVICE_AUTO_START, true)));
    assert_ne!(
      failure(ERROR_ACCESS_DENIED),
      failure(ERROR_DEPENDENT_SERVICES_RUNNING)
    );
  }
  #[test]
  fn local_service_enumeration_is_read_only() {
    match Reader::default().read(true) {
      Ok(rows) => assert!(rows.iter().all(|s| !s.name.is_empty())),
      Err(code) => assert_eq!(code, ERROR_ACCESS_DENIED),
    }
  }
}
