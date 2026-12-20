use super::*;
use services::{LIST, SUMMARY};
use std::{
  collections::{HashMap, HashSet},
  net::SocketAddr,
  path::PathBuf,
  sync::Arc,
};
mod net;
#[cfg(test)]
mod tests;
pub use net::Reader;
pub const COLUMNS: [&str; 8] = [
  "Process",
  "PID",
  "Protocol",
  "Local address",
  "Local port",
  "Remote address",
  "Remote port",
  "Status",
];
const PROTOCOLS: [&str; 5] = ["All", "TCP", "TCPv6", "UDP", "UDPv6"];
const STATES: [&str; 3] = ["All", "Listening", "Connected"];
pub const BUTTONS: [(i32, &str, &str); 5] = [
  (160, "\u{eca5}", "Group by app"),
  (130, "\u{e8fd}", "List"),
  (96, "\u{ed1a}", "Hide system and unowned entries"),
  (56, "\u{e81d}", "Go to process"),
  (25, "\u{e712}", "More connection actions"),
];
const UNSUPPORTED: &str =
  "Only established IPv4 TCP connections with a verified, non-system owner can be closed.";

#[derive(Default)]
struct Owner {
  app: Arc<App>,
  started: i64,
  session: u32,
}
#[derive(Default)]
pub struct App {
  pub name: String,
  pub label: String,
  group: String,
  pub icon: Option<Arc<sample::Icon>>,
}
impl App {
  fn placeholder(name: &str) -> Arc<Self> {
    Arc::new(Self {
      name: name.into(),
      label: name.into(),
      group: name.into(),
      icon: None,
    })
  }
}
#[derive(Clone, Copy, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Endpoint {
  pub local: SocketAddr,
  pub remote: Option<SocketAddr>,
  pub state: u32,
  pub pid: u32,
  created: i64,
}
impl Endpoint {
  fn protocol(self) -> usize {
    1 + usize::from(self.local.is_ipv6()) + 2 * usize::from(self.state == 0)
  }
  fn supported(self) -> bool {
    self.protocol() == 1
      && self.state == 5
      && self.remote.is_some()
      && self.pid > 4
      && self.created > 0
  }
  fn status(self) -> &'static str {
    [
      "",
      "Closed",
      "Listening",
      "Syn sent",
      "Syn received",
      "Established",
      "Fin wait 1",
      "Fin wait 2",
      "Close wait",
      "Closing",
      "Last ack",
      "Time wait",
      "Delete TCB",
    ]
    .get(self.state as usize)
    .copied()
    .unwrap_or("Unknown")
  }
}
type Identity = (Endpoint, i64);
pub enum Job {
  Close(Identity),
  End(browser::Key, u32),
}
pub struct Snapshot {
  rows: Vec<RowData>,
  notice: String,
  status: String,
}
pub struct RowData {
  pub e: Endpoint,
  started: i64,
  session: u32,
  pub app: Arc<App>,
  local: String,
  remote: String,
}
fn address(a: SocketAddr) -> String {
  match a {
    SocketAddr::V6(v) if v.scope_id() != 0 => format!("{}%{}", v.ip(), v.scope_id()),
    _ => a.ip().to_string(),
  }
}
impl RowData {
  fn new(e: Endpoint, started: i64, session: u32, app: Arc<App>) -> Self {
    Self {
      e,
      started,
      session,
      app,
      local: address(e.local),
      remote: e.remote.map(address).unwrap_or_default(),
    }
  }
  fn id(&self) -> Identity {
    (self.e, self.started)
  }
  fn key(&self) -> browser::Key {
    (self.e.pid, self.started)
  }
  fn actionable(&self) -> bool {
    self.started > 0 && self.session != 0 && self.e.pid > 4
  }
  pub fn text(&self, col: usize) -> String {
    match col {
      0 => self.app.label.clone(),
      1 => self.e.pid.to_string(),
      2 => PROTOCOLS[self.e.protocol()].into(),
      3 => self.local.clone(),
      4 => self.e.local.port().to_string(),
      5 => self.remote.clone(),
      6 => self
        .e
        .remote
        .map(|a| a.port().to_string())
        .unwrap_or_default(),
      _ => self.e.status().into(),
    }
  }
  fn matches(&self, q: &str) -> bool {
    if let Ok(n) = q.parse::<u32>() {
      return self.e.pid == n
        || self.e.local.port() as u32 == n
        || self.e.remote.is_some_and(|a| a.port() as u32 == n);
    }
    self.local.contains(q)
      || self.remote.contains(q)
      || self.app.label.to_lowercase().contains(q)
      || self.app.name.to_lowercase().contains(q)
  }
}
#[derive(Clone, Copy)]
pub struct Line {
  pub index: usize,
  pub count: usize,
  pub open: bool,
  pub child: bool,
  pub single_owner: bool,
}
impl Line {
  fn row(index: usize) -> Self {
    Self {
      index,
      count: 1,
      open: false,
      child: false,
      single_owner: true,
    }
  }
}
#[derive(Default)]
pub struct Page {
  pub rows: Vec<RowData>,
  pub visible: Vec<Line>,
  pub first: usize,
  pub selected: Option<usize>,
  pub sort: usize,
  pub desc: bool,
  pub protocol: usize,
  pub state: usize,
  pub query: String,
  pub notice: String,
  pub loading: bool,
  pub editing: Option<Identity>,
  pub working: bool,
  pub status: String,
  pub hints_dirty: bool,
  pub widths: [i32; 7],
  pub drag: Option<(usize, i32, i32)>,
  pub counts: [usize; 3],
  pub grouped: bool,
  pub hide: bool,
  expanded: HashSet<String>,
  pins: HashSet<Identity>,
  notes: HashMap<Identity, String>,
}
fn settings() -> Option<PathBuf> {
  Some(
    PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
      .join("TrayPulse Toolkit")
      .join("connections.txt"),
  )
}
impl Page {
  pub fn new() -> Self {
    let mut p = Self {
      loading: true,
      sort: 4,
      ..Default::default()
    };
    if let Some(s) = settings().and_then(|f| std::fs::read_to_string(f).ok()) {
      let mut lines = s.lines();
      let mut values = lines.next().unwrap_or_default().split_whitespace();
      p.grouped = values.next() == Some("1");
      p.hide = values.next() == Some("1");
      for (w, n) in p.widths.iter_mut().zip(values) {
        *w = n.parse::<i32>().unwrap_or_default().clamp(0, 900)
      }
      p.expanded.extend(lines.map(str::to_owned));
    }
    p
  }
  pub fn save(&self) {
    if let Some(f) = settings() {
      let _ = std::fs::create_dir_all(f.parent().unwrap());
      let mut s = format!(
        "{} {} {}\n",
        self.grouped as u8,
        self.hide as u8,
        self.widths.map(|n| n.to_string()).join(" ")
      );
      for name in &self.expanded {
        s.push_str(name);
        s.push('\n')
      }
      let _ = std::fs::write(f, s);
    }
  }
  pub fn slots(l: Layout) -> usize {
    services::Page::slots(l)
  }
  pub fn edges(&self, l: Layout) -> [i32; 9] {
    let mut edges = [MARGIN; 9];
    let width = l.width - 2 * MARGIN - BAR;
    let mut sizes = [
      width * 21 / 100,
      64,
      90,
      width * 18 / 100,
      78,
      width * 18 / 100,
      90,
    ];
    let mins = [96, 48, 76, 76, 62, 76, 64];
    for i in 0..7 {
      if self.widths[i] != 0 {
        sizes[i] = self.widths[i].max(mins[i])
      }
    }
    let mut excess = (sizes.iter().sum::<i32>() + 114 - width).max(0);
    for i in [5, 3, 0, 6, 4, 1, 2] {
      let n = excess.min(sizes[i] - mins[i]);
      sizes[i] -= n;
      excess -= n
    }
    for i in 0..7 {
      edges[i + 1] = edges[i] + sizes[i]
    }
    edges[8] = MARGIN + width;
    edges
  }
  pub fn refresh(&mut self, result: Snapshot, l: Layout) {
    self.working = false;
    self.loading = false;
    self.status = result.status;
    if !result.notice.is_empty() || self.notice == "Updating…" {
      self.notice = result.notice
    }
    if self.rows.len() == result.rows.len()
      && self
        .rows
        .iter()
        .zip(&result.rows)
        .all(|(a, b)| a.id() == b.id() && a.session == b.session && a.app.group == b.app.group)
    {
      return;
    }
    let selected = self.selection().map(|r| r.id());
    let group = self.group_key();
    self.rows = result.rows;
    if !self.pins.is_empty() || !self.notes.is_empty() {
      let live: HashSet<_> = self.rows.iter().map(RowData::id).collect();
      self.pins.retain(|id| live.contains(id));
      self.notes.retain(|id, _| live.contains(id));
    }
    self.selected = None;
    self.rebuild(l);
    self.selected = self.visible.iter().position(|line| {
      let r = &self.rows[line.index];
      if line.count > 1 {
        group.as_ref() == Some(&r.app.group)
      } else {
        group.is_none() && selected == Some(r.id())
      }
    });
  }
  pub fn selection(&self) -> Option<&RowData> {
    self
      .selected
      .and_then(|i| self.visible.get(i))
      .map(|line| &self.rows[line.index])
  }
  fn group_key(&self) -> Option<String> {
    self
      .selected
      .and_then(|i| self.visible.get(i))
      .filter(|line| line.count > 1)
      .map(|line| self.rows[line.index].app.group.clone())
  }
  pub fn pinned(&self, r: &RowData) -> bool {
    self.pins.contains(&r.id())
  }
  pub fn note(&self, r: &RowData) -> &str {
    self.notes.get(&r.id()).map_or("", String::as_str)
  }
  pub fn rebuild(&mut self, l: Layout) {
    self.hints_dirty = true;
    self.selected = None;
    let text = self.query.to_lowercase();
    let terms: Vec<_> = text
      .split('|')
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .collect();
    let mut indices = Vec::new();
    self.counts = [0; 3];
    for (i, r) in self.rows.iter().enumerate() {
      if self.hide && (r.e.pid == 0 || r.session == 0)
        || self.protocol != 0 && self.protocol != r.e.protocol()
        || self.state == 1 && r.e.state != 2
        || self.state == 2 && r.e.state != 5
      {
        continue;
      }
      if !terms.is_empty()
        && !terms
          .iter()
          .any(|q| r.matches(q) || self.note(r).to_lowercase().contains(q))
      {
        continue;
      }
      match r.e.state {
        2 => self.counts[0] += 1,
        5 => self.counts[1] += 1,
        0 => self.counts[2] += 1,
        _ => {}
      }
      indices.push(i);
    }
    indices.sort_unstable_by(|&i, &j| {
      let a = &self.rows[i];
      let b = &self.rows[j];
      let order = match self.sort {
        0 => a.app.label.cmp(&b.app.label),
        1 => a.e.pid.cmp(&b.e.pid),
        2 => a.e.protocol().cmp(&b.e.protocol()),
        3 => a.e.local.ip().cmp(&b.e.local.ip()),
        4 => a.e.local.port().cmp(&b.e.local.port()),
        5 => a.e.remote.map(|v| v.ip()).cmp(&b.e.remote.map(|v| v.ip())),
        6 => a
          .e
          .remote
          .map(|v| v.port())
          .cmp(&b.e.remote.map(|v| v.port())),
        _ => a.e.status().cmp(b.e.status()),
      };
      self
        .pinned(b)
        .cmp(&self.pinned(a))
        .then(if self.desc { order.reverse() } else { order })
        .then_with(|| a.e.cmp(&b.e))
    });
    self.visible.clear();
    if !self.grouped {
      self.visible.extend(indices.into_iter().map(Line::row))
    } else {
      let mut groups = Vec::<Vec<usize>>::new();
      let mut map = HashMap::new();
      for i in indices {
        let n = *map.entry(&self.rows[i].app.group).or_insert_with(|| {
          groups.push(Vec::new());
          groups.len() - 1
        });
        groups[n].push(i)
      }
      for g in groups {
        let i = g[0];
        let r = &self.rows[i];
        let open = g.len() > 1 && (!terms.is_empty() || self.expanded.contains(&r.app.group));
        self.visible.push(Line {
          index: i,
          count: g.len(),
          open,
          child: false,
          single_owner: g.iter().all(|&j| self.rows[j].key() == r.key()),
        });
        if open {
          self.visible.extend(g.into_iter().map(|i| Line {
            child: true,
            ..Line::row(i)
          }))
        }
      }
    }
    self.first = self
      .first
      .min(self.visible.len().saturating_sub(Self::slots(l)));
  }
  pub fn choose(&mut self, pos: usize, l: Layout) {
    self.hints_dirty = true;
    if pos < self.visible.len() {
      self.selected = Some(pos);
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
    let current = self.selected;
    let i = current.unwrap_or_default();
    let page = Self::slots(l);
    let pos = match key {
      VK_LEFT | VK_RIGHT => {
        if current.is_some() && self.visible[i].open == (key == VK_LEFT) {
          self.toggle(l);
        }
        return;
      }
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

  pub fn toggle(&mut self, l: Layout) {
    let Some(group) = self.group_key() else {
      return;
    };
    let pos = self.selected;
    if !self.expanded.remove(&group) {
      self.expanded.insert(group);
    }
    self.save();
    self.rebuild(l);
    self.selected = pos;
  }
  pub fn enabled(&self, id: usize) -> bool {
    if matches!(id, 1..=3 | 5 | 9 | 20..=24 | 30..=32 | 37) {
      return true;
    }
    let Some(line) = self.selected.and_then(|i| self.visible.get(i)) else {
      return false;
    };
    let r = &self.rows[line.index];
    match id {
      4 => line.single_owner && r.started != 0,
      14 => !self.working && line.single_owner && r.actionable() && r.e.pid != std::process::id(),
      6 => line.count == 1 && !self.working && r.actionable() && r.e.supported(),
      8 => line.count == 1 && r.e.remote.is_some(),
      7 | 10..=12 => line.count == 1,
      _ => false,
    }
  }
  pub unsafe fn menu(&self, hwnd: HWND, kind: usize) -> usize {
    let m = CreatePopupMenu();
    let add = |menu, id, title: &str, checked: bool| {
      let flags =
        if self.enabled(id) { 0 } else { MF_GRAYED } | if checked { MF_CHECKED } else { 0 };
      AppendMenuW(menu, flags, id, info::wide(title).as_ptr());
    };

    if kind == 1 || kind == 2 {
      let (labels, offset, selected): (&[&str], _, _) = if kind == 1 {
        (&PROTOCOLS, 20, self.protocol)
      } else {
        (&STATES, 30, self.state)
      };
      for (i, label) in labels.iter().enumerate() {
        add(m, offset + i, label, selected == i)
      }
    } else {
      add(m, 6, "Close this connection…", false);
      let end = self.selection().map_or_else(
        || "End process…".into(),
        |r| format!("End {}…", r.app.name.replace('&', "&&")),
      );
      add(m, 14, &end, false);
      add(m, 4, "Go to process", false);
      AppendMenuW(m, MF_SEPARATOR, 0, null());
      add(m, 7, "Copy local address", false);
      add(m, 8, "Copy remote address", false);
      add(m, 10, "Copy row\tCtrl+C", false);
      add(
        m,
        11,
        "Pin connection",
        self.selection().is_some_and(|r| self.pinned(r)),
      );
      add(m, 12, "Edit note…\tF2", false);
      AppendMenuW(m, MF_SEPARATOR, 0, null());
      add(m, 9, "Refresh\tF5", false);
      add(m, 37, "Clear filters", false);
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
  pub(super) unsafe fn connection_bar(&mut self) {
    let p = self.connection.as_mut().unwrap();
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

  pub(super) unsafe fn connection_action(&mut self, hwnd: HWND, id: usize) {
    let l = self.layout;
    let p = self.connection.as_mut().unwrap();
    if id == 0 {
      return;
    }
    if !p.enabled(id) {
      p.notice = if id == 6 {
        UNSUPPORTED
      } else {
        "Select an available process or endpoint for this action."
      }
      .into();
      self.update(hwnd);
      return;
    }
    match id {
      1..=3 => {
        if id == 3 {
          p.hide = !p.hide
        } else {
          p.grouped = id == 1
        }
        p.save();
        p.first = 0;
        p.rebuild(l)
      }
      5 => {
        let cmd = p.menu(hwnd, 0);
        self.connection_action(hwnd, cmd);
        return;
      }
      9 => {
        p.notice.clear();
        self.tick();
        return;
      }
      20..=24 | 30..=32 | 37 => {
        if id == 37 {
          p.protocol = 0;
          p.state = 0;
          p.query.clear();
          SetWindowTextW(self.edit, w!(""));
        } else if id >= 30 {
          p.state = id - 30
        } else {
          p.protocol = id - 20
        }
        p.first = 0;
        p.rebuild(l);
      }
      _ => {
        let r = p.selection().unwrap();
        match id {
          4 => {
            self.connection_target = Some(r.key());
            self.switch_page(hwnd, "Processes");
            self.tick();
            return;
          }
          6 | 14 => {
            if self.busy {
              p.notice = "Refreshing connections. Try again shortly.".into()
            } else {
              let (msg, job) = if id == 6 {
                (format!("Close this connection for {} (PID {})?\n\n{} → {}\n\nActive transfers may be interrupted.",r.app.name,r.e.pid,r.e.local,r.e.remote.unwrap()),Job::Close(r.id()))
              } else {
                (format!("End {} (PID {})?\n\nAll connections for this process will close. Unsaved work can be lost.",r.app.name,r.e.pid),Job::End(r.key(),r.session))
              };
              if MessageBoxW(
                hwnd,
                info::wide(&msg).as_ptr(),
                w!("TrayPulse — Connections"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
              ) == IDYES
              {
                self.busy = self
                  .request
                  .try_send(Request::Connections(Some(job)))
                  .is_ok();
                p.working = self.busy;
                p.notice = "Updating…".into();
              }
            }
          }
          7 | 8 | 10 => {
            let text = match id {
              7 => r.e.local.to_string(),
              8 => r.e.remote.unwrap().to_string(),
              _ => (0..8).map(|i| r.text(i)).collect::<Vec<_>>().join("\t"),
            };
            tools::clipboard(hwnd, &text);
            p.notice = match id {
              7 => "Local address copied.",
              8 => "Remote address copied.",
              _ => "Row copied.",
            }
            .into();
          }
          11 => {
            let key = r.id();
            if !p.pins.remove(&key) {
              p.pins.insert(key);
            }
            p.rebuild(l);
            if let Some(i) = p
              .visible
              .iter()
              .position(|line| line.count == 1 && p.rows[line.index].id() == key)
            {
              p.choose(i, l)
            }
          }
          12 => {
            let note = info::wide(p.note(r));
            p.editing = Some(r.id());
            p.notice = "Editing note in search box · Enter saves · Esc cancels".into();
            SetWindowTextW(self.edit, note.as_ptr());
            focus_search(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
          }
          _ => {}
        }
      }
    }
    self.update(hwnd);
  }
  pub(super) unsafe fn finish_note(&mut self, hwnd: HWND, save: bool) {
    let p = self.connection.as_mut().unwrap();
    if let Some(id) = p.editing.take() {
      if save {
        let mut buf = [0u16; 513];
        GetWindowTextW(self.edit, buf.as_mut_ptr(), 513);
        let note = info::string(&buf);
        if note.trim().is_empty() {
          p.notes.remove(&id);
        } else {
          p.notes.insert(id, note);
        }
      }
      p.notice.clear();
      SetWindowTextW(self.edit, info::wide(&p.query).as_ptr());
      SetFocus(hwnd);
      p.rebuild(self.layout);
      self.update(hwnd);
    }
  }
  pub(super) unsafe fn connection_click(
    &mut self,
    hwnd: HWND,
    x: i32,
    y: i32,
    right: bool,
    double: bool,
  ) {
    let l = self.layout;
    let page = self.connection.as_mut().unwrap();
    let edges = page.edges(l);
    let mut id = 0;
    if (36..STRIP).contains(&y) {
      id = BUTTONS
        .iter()
        .position(|(r, _, _)| (x - l.width + r).abs() <= 14)
        .map_or(0, |i| i + 1);
    } else if (STRIP..LIST).contains(&y) {
      if right {
        id = page.menu(hwnd, if x < edges[3] { 1 } else { 2 });
      } else if let Some(i) = (1..8).find(|&i| (x - edges[i]).abs() < 4) {
        if double {
          page.widths[i - 1] = 0;
          page.save();
        } else {
          page.drag = Some((i - 1, x, edges[i] - edges[i - 1]));
          SetCapture(hwnd);
        }
      } else if (edges[3] - 26..edges[3]).contains(&x) {
        id = page.menu(hwnd, 1);
      } else if (edges[8] - 26..edges[8]).contains(&x) {
        id = page.menu(hwnd, 2);
      } else if let Some(i) = (0..8).find(|&i| x >= edges[i] && x < edges[i + 1]) {
        page.desc = page.sort == i && !page.desc;
        page.sort = i;
        page.first = 0;
        page.rebuild(l);
      }
    } else if (LIST..l.height - FOOT - SUMMARY).contains(&y) {
      let pos = page.first + ((y - LIST) / ROW) as usize;
      if pos < page.visible.len() {
        page.choose(pos, l);
        if page.visible[pos].count > 1 {
          if !right && (double || x < MARGIN + 23) {
            page.toggle(l)
          }
        } else if double {
          id = 4;
        }
      } else {
        page.selected = None;
      }
      if right {
        id = page.menu(hwnd, 0);
      }
    } else if y >= l.height - FOOT - SUMMARY
      && y < l.height - FOOT
      && (page.protocol != 0 || page.state != 0)
    {
      id = 37;
    } else if y >= l.height - FOOT && l.width - x < 200 {
      self.perf_action(hwnd, 6);
      return;
    }
    self.update(hwnd);
    if id != 0 {
      self.connection_action(hwnd, id);
    }
  }
  pub(super) unsafe fn connection_scroll(&mut self, hwnd: HWND, code: i32, delta: isize) {
    let p = self.connection.as_mut().unwrap();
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
