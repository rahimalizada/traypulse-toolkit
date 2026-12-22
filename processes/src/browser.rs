use super::*;
use std::collections::{BTreeSet, HashMap, HashSet};
pub const DEFAULT_COLUMNS: &[usize] = &[1, 2, 3, 66, 67, 74, 6];
pub const LABELS: [&str; 80] = [
  "Name",
  "PID",
  "CPU",
  "Memory",
  "I/O read",
  "I/O write",
  "GPU",
  "Parent PID",
  "Session",
  "Threads",
  "Handles",
  "Children",
  "Priority",
  "Peak threads",
  "CPU time",
  "User time",
  "Kernel time",
  "User CPU",
  "Kernel CPU",
  "Private WS",
  "Shared WS",
  "Peak WS",
  "Commit",
  "Peak commit",
  "Virtual",
  "Peak virtual",
  "Paged pool",
  "Nonpaged pool",
  "Faults",
  "Faults/s",
  "Hard faults",
  "Hard faults/s",
  "Switches",
  "Switches/s",
  "I/O other",
  "Read bytes",
  "Write bytes",
  "Other bytes",
  "Reads/s",
  "Writes/s",
  "Other/s",
  "Reads",
  "Writes",
  "Other ops",
  "Uptime",
  "Suspended",
  "Type",
  "Image path",
  "User",
  "Window",
  "Services",
  "Started",
  "Architecture",
  "Elevated",
  "Efficiency",
  "Mem priority",
  "GPU engine",
  "Description",
  "Company",
  "Version",
  "Command line",
  "Dedicated GPU",
  "Shared GPU",
  "I/O priority",
  "Total I/O",
  "Browser role",
  "Disk read",
  "Disk write",
  "Disk reads/s",
  "Disk writes/s",
  "Disk read bytes",
  "Disk write bytes",
  "Disk reads",
  "Disk writes",
  "Network",
  "Received",
  "Sent",
  "Power impact",
  "Power trend",
  "Image name",
];
pub type Key = (u32, i64);
pub const MODES: [&str; 4] = ["Apps", "Tree", "List", "Users"];
impl Process {
  pub fn key(&self) -> Key {
    (self.pid, self.started)
  }
  pub fn friendly(&self) -> &str {
    if !self.extra.version[0].is_empty() {
      &self.extra.version[0]
    } else {
      self.name.strip_suffix(".exe").unwrap_or(&self.name)
    }
  }
  pub fn kind(&self) -> usize {
    if self.app {
      0
    } else if self.session == 0 || self.pid <= 4 {
      2
    } else {
      1
    }
  }
  pub fn number(&self, col: usize) -> f64 {
    match col {
      1..=6 => values(self)[col],
      7 => self.parent as f64,
      8 => self.session as f64,
      9 => self.threads as f64,
      10 => self.handles as f64,
      11 => self.children as f64,
      12..=43 => self.stats[col - 12],
      44 => self.runtime,
      45 => self.suspended as u8 as f64,
      46 => self.kind() as f64,
      66..=78 => self.activity[col - 66].unwrap_or(-1.),
      51 => self.started as f64,
      64 => self.read + self.write + self.stats[22],
      61 | 62 => self.video[col - 61].unwrap_or(-1.),
      _ => 0.,
    }
  }
  pub fn text(&self, col: usize) -> &str {
    match col {
      0 => self.friendly(),
      47 => &self.image,
      48 => &self.user,
      49 => self.windows.first().map_or("", |w| &w.1),
      50 => &self.services,
      52 => &self.extra.arch,
      53 => &self.extra.elevated,
      54 => &self.extra.efficiency,
      55 => &self.extra.priority,
      56 => &self.engine,
      57..=59 => &self.extra.version[col - 57],
      60 => &self.extra.command,
      63 => &self.extra.io,
      65 => self.extra.role,
      _ => &self.name,
    }
  }
  pub fn field(&self, col: usize) -> String {
    let n = self.number(col);
    match col {
      66..=78 if n < 0. => "—".into(),
      66 | 67 => draw::metric(2, Some(n)),
      74..=76 => draw::metric(3, Some(n)),
      68 | 69 => format!("{n:.1}/s"),
      70 | 71 => draw::bytes(n),
      72 | 73 => format!("{n:.0}"),
      77 | 78 => match n {
        x if x < 0.1 => "Very low",
        x if x < 1. => "Low",
        x if x < 5. => "Moderate",
        x if x < 15. => "High",
        _ => "Very high",
      }
      .into(),
      2 | 17 | 18 => format!("{n:.1}%"),
      3 | 19..=27 | 35..=37 => draw::bytes(n),
      4 | 5 | 34 | 64 => draw::metric(2, Some(n)),
      61 | 62 => self.video[col - 61].map_or_else(|| "—".into(), draw::bytes),
      6 => draw::metric(4, self.gpu),
      14..=16 | 44 => {
        let t = n as u64;
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
      }
      29 | 31 | 33 | 38..=40 => format!("{n:.1}/s"),
      45 => if self.suspended { "Yes" } else { "No" }.into(),
      46 => SECTIONS[self.kind()].into(),
      51 => unsafe {
        let t = FILETIME {
          dwLowDateTime: self.started as u32,
          dwHighDateTime: (self.started >> 32) as u32,
        };
        let mut local = zeroed();
        let mut time: SYSTEMTIME = zeroed();
        use windows_sys::Win32::{
          Storage::FileSystem::FileTimeToLocalFileTime, System::Time::FileTimeToSystemTime,
        };
        if FileTimeToLocalFileTime(&t, &mut local) != 0
          && FileTimeToSystemTime(&local, &mut time) != 0
        {
          format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
          )
        } else {
          "—".into()
        }
      },
      0 | 47.. => {
        let s = self.text(col);
        if s.is_empty() {
          "—".into()
        } else {
          s.into()
        }
      }
      _ => format!("{n:.0}"),
    }
  }
}
pub const SECTIONS: [&str; 3] = ["Apps", "Background", "System"];
#[derive(Clone, Copy)]
pub enum Row {
  Group(usize),
  App(usize),
  Item(usize, usize, bool),
  Window(usize, usize),
  Service(usize, usize),
}
impl Row {
  pub fn index(self) -> Option<usize> {
    match self {
      Self::Item(i, ..) | Self::Window(i, _) | Self::Service(i, _) => Some(i),
      _ => None,
    }
  }
}
#[derive(Default)]
pub struct Group {
  pub label: String,
  pub id: String,
  pub members: Vec<usize>,
  pub apps: usize,
  pub sum: [f64; 7],
}
impl Group {
  fn add(&mut self, i: usize, p: &Process) {
    self.members.push(i);
    for (sum, val) in self.sum.iter_mut().zip(values(p)) {
      *sum += val;
    }
  }
}
#[derive(Default)]
pub struct Browser {
  pub warnings: HashMap<Key, Trend>,
  pub ignored: HashSet<String>,
  pub panel: i32,
  pub widths: HashMap<usize, i32>,
  pub mode: usize,
  pub limited: bool,
  pub groups: Vec<Group>,
  pub expanded: HashSet<String>,
  pub folded: HashSet<String>,
  pub closed: HashSet<Key>,
  pub windows: HashSet<Key>,
  pub filtered: Vec<usize>,
  pub marks: HashSet<Key>,
  pub anchor: Option<Key>,
  pub hold: HashMap<Key, usize>,
  pub focus: HashSet<String>,
  pub only_focus: bool,
  /// Programs left out of the list, by file name in lower case.
  pub hidden: BTreeSet<String>,
  /// A process of a hidden program that is shown because something jumped to it.
  pub reveal: Option<Key>,
  pub hide_system: bool,
  pub paused: bool,
  pub offset: usize,
  pub columns: Vec<usize>,
  pub saved_scroll: i32,
  pub interval: usize,
}
impl Browser {
  pub fn fields(&self) -> impl Iterator<Item = usize> + '_ {
    (if self.columns.is_empty() {
      if self.limited {
        &[1, 2, 3, 4, 5, 74, 6]
      } else {
        DEFAULT_COLUMNS
      }
    } else {
      self.columns.as_slice()
    })
    .iter()
    .copied()
  }
  pub fn visible(&self, slot: usize) -> Option<usize> {
    if slot == 0 {
      Some(0)
    } else {
      self.fields().nth(self.offset + slot - 1)
    }
  }
  pub fn freeze(&mut self, sample: &Sample) {
    if self.hold.is_empty() {
      for (n, &i) in self.filtered.iter().enumerate() {
        self.hold.insert(sample.rows[i].key(), n);
      }
    } else {
      self.hold.clear();
    }
  }
}
fn matches(p: &Process, terms: &[&str]) -> bool {
  terms.is_empty()
    || terms.iter().any(|t| {
      (t.bytes().all(|b| b.is_ascii_digit()) && p.pid.to_string().starts_with(t))
        || [
          &*p.name,
          &*p.image,
          &*p.user,
          &*p.services,
          p.extra.role,
          &p.extra.version[0],
        ]
        .into_iter()
        .chain(p.windows.iter().map(|w| w.1.as_str()))
        .any(|s| s.to_lowercase().contains(t))
    })
}
impl View {
  pub fn rebuild(&mut self) {
    let b = &mut self.browser;
    self.rows.clear();
    b.groups.clear();
    self.sums = [[0.; 7]; 3];
    self.counts = [0; 3];
    let ps = &self.sample.rows;
    let query = self.query.to_lowercase();
    let terms = query
      .strip_prefix("columns:")
      .map_or(query.as_str(), |_| "")
      .split('|')
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .collect::<Vec<_>>();
    let mut ids = std::mem::take(&mut b.filtered);
    ids.clear();
    let live: HashSet<_> = ps.iter().map(Process::key).collect();
    b.marks.retain(|k| live.contains(k));
    b.closed.retain(|k| live.contains(k));
    b.windows.retain(|k| live.contains(k));
    for (i, p) in ps.iter().enumerate() {
      if (b.hide_system && p.kind() == 2)
        || (b.only_focus && !b.focus.contains(&p.name.to_ascii_lowercase()))
        || (terms.is_empty()
          && !b.hidden.is_empty()
          && b.reveal != Some(p.key())
          && b.hidden.contains(&p.name.to_ascii_lowercase()))
        || !matches(p, &terms)
      {
        b.marks.remove(&p.key());
        continue;
      }
      ids.push(i);
      self.counts[p.kind()] += 1;
      for (s, n) in self.sums[p.kind()].iter_mut().zip(values(p)) {
        *s += n;
      }
    }
    if self.selected.is_some_and(|k| !b.marks.contains(&k)) {
      self.selected = b.marks.iter().next().copied();
      self.side_offset = 0;
    }
    ids.sort_unstable_by(|&a, &d| {
      let (a, d) = (&ps[a], &ps[d]);
      if !b.hold.is_empty() {
        return b
          .hold
          .get(&a.key())
          .unwrap_or(&usize::MAX)
          .cmp(b.hold.get(&d.key()).unwrap_or(&usize::MAX))
          .then(a.pid.cmp(&d.pid));
      }
      let cmp = match self.sort {
        0 | 47..=50 | 52..=60 | 63 | 65 | 79 => a
          .text(self.sort)
          .bytes()
          .map(|c| c.to_ascii_lowercase())
          .cmp(d.text(self.sort).bytes().map(|c| c.to_ascii_lowercase())),
        n => a.number(n).total_cmp(&d.number(n)),
      };
      (if self.desc { cmp.reverse() } else { cmp }).then(a.pid.cmp(&d.pid))
    });

    if b.mode == 1 {
      let by_pid: HashMap<_, _> = ids.iter().map(|&i| (ps[i].pid, i)).collect();
      let mut children = HashMap::new();
      let mut roots = Vec::new();
      for &i in &ids {
        let p = &ps[i];
        if let Some(&parent) = by_pid
          .get(&p.parent)
          .filter(|&&j| j != i && ps[j].started <= p.started)
        {
          children.entry(parent).or_insert_with(Vec::new).push(i);
        } else {
          roots.push(i)
        }
      }
      let mut seen = HashSet::new();
      for root in roots.into_iter().chain(ids.iter().copied()) {
        let mut stack = vec![(root, 0, false)];
        while let Some((i, depth, hidden)) = stack.pop() {
          if !seen.insert(i) {
            continue;
          }
          let p = &ps[i];
          let child = children.get(&i);
          if !hidden {
            self.rows.push(Row::Item(i, depth, child.is_some()));
          }
          if let Some(child) = child {
            for &j in child.iter().rev() {
              stack.push((j, depth + 1, hidden || b.closed.contains(&p.key())))
            }
          }
        }
      }
    } else if b.mode == 2 {
      self
        .rows
        .extend(ids.iter().map(|&i| Row::Item(i, 0, false)));
    } else {
      let mut groups = HashMap::new();
      let apps: HashSet<_> = ps
        .iter()
        .filter(|p| p.app && !p.image.is_empty())
        .map(|p| (&*p.image, p.session))
        .collect();
      for &i in &ids {
        let p = &ps[i];
        let label = if b.mode == 3 {
          format!("{} · session {}", p.user, p.session)
        } else if apps.contains(&(&*p.image, p.session)) {
          SECTIONS[0].to_string()
        } else {
          SECTIONS[p.kind()].to_string()
        };
        let idx = *groups.entry(label.clone()).or_insert_with(|| {
          b.groups.push(Group {
            id: label.clone(),
            label,
            ..Default::default()
          });
          b.groups.len() - 1
        });
        b.groups[idx].add(i, p);
      }
      if b.mode == 0 {
        b.groups
          .sort_by_key(|g| SECTIONS.iter().position(|&s| s == g.label));
      }
      let mut active = HashSet::new();
      for i in 0..b.groups.len() {
        self.rows.push(Row::Group(i));
        let g = &b.groups[i];
        if b.folded.contains(&g.id) && g.label != "Apps" {
          continue;
        }
        if g.label != "Apps" {
          self
            .rows
            .extend(g.members.iter().map(|&n| Row::Item(n, 0, false)));
          continue;
        }
        let mut by_image = HashMap::new();
        let first = b.groups.len();
        for n in g.members.clone() {
          let p = &ps[n];
          let id = if p.image.is_empty() {
            format!("pid:{}", p.pid)
          } else {
            format!("{}:{}", p.session, p.image)
          };
          let idx = *by_image.entry(id.clone()).or_insert_with(|| {
            b.groups.push(Group {
              id,
              label: p.friendly().into(),
              ..Default::default()
            });
            b.groups.len() - 1
          });
          b.groups[idx].add(n, p);
        }
        b.groups[i].apps = b.groups.len() - first;
        if b.folded.contains(&b.groups[i].id) {
          continue;
        }
        for (idx, app) in b.groups.iter().enumerate().skip(first) {
          if app.members.len() == 1 {
            self.rows.push(Row::Item(app.members[0], 0, false));
            continue;
          }
          active.insert(app.id.clone());
          self.rows.push(Row::App(idx));
          if b.expanded.contains(&app.id) {
            self
              .rows
              .extend(app.members.iter().map(|&n| Row::Item(n, 1, false)));
          }
        }
      }
      if b.mode == 0 && self.query.is_empty() && b.folded.is_empty() {
        b.expanded.retain(|id| active.contains(id));
      }
    }
    b.filtered = ids;
    if !b.windows.is_empty() {
      for n in (0..self.rows.len()).rev() {
        if let Row::Item(i, ..) = self.rows[n] {
          if b.windows.contains(&ps[i].key()) {
            self.rows.splice(
              n + 1..n + 1,
              (0..ps[i].windows.len()).map(|j| Row::Window(i, j)).chain(
                ps[i]
                  .services
                  .lines()
                  .enumerate()
                  .map(|(j, _)| Row::Service(i, j)),
              ),
            );
          }
        }
      }
    }
  }
  pub fn select(&mut self, index: usize, ctrl: bool, shift: bool) {
    let Some(i) = self.rows.get(index).and_then(|r| r.index()) else {
      return;
    };
    let b = &mut self.browser;
    let key = self.sample.rows[i].key();
    if !ctrl {
      b.marks.clear();
    }
    if shift {
      let start = self
        .rows
        .iter()
        .position(|r| {
          r.index()
            .is_some_and(|n| Some(self.sample.rows[n].key()) == b.anchor)
        })
        .unwrap_or(index);
      for r in &self.rows[start.min(index)..=index.max(start)] {
        if let Row::App(g) = *r {
          b.marks.extend(
            b.groups[g]
              .members
              .iter()
              .map(|&i| self.sample.rows[i].key()),
          );
        }
        if let Some(n) = r.index() {
          b.marks.insert(self.sample.rows[n].key());
        }
      }
    } else {
      b.anchor = Some(key);
      if ctrl && b.marks.remove(&key) {
      } else if ctrl || self.selected != Some(key) {
        b.marks.insert(key);
      }
    }
    self.selected = if b.marks.contains(&key) {
      Some(key)
    } else {
      b.marks.iter().next().copied()
    };
    self.side_offset = 0;
    self.hidden = false;
  }
  /// The row the arrow keys are on. An app counts when all its processes are selected.
  pub fn cursor(&self) -> Option<usize> {
    let marks = &self.browser.marks;
    let key = |&i: &usize| self.sample.rows[i].key();
    self.rows.iter().position(|r| match *r {
      Row::App(g) => {
        let members = &self.browser.groups[g].members;
        members.len() == marks.len() && members.iter().all(|i| marks.contains(&key(i)))
      }
      Row::Item(i, ..) => Some(key(&i)) == self.selected,
      _ => false,
    })
  }
  /// Moves to the next or previous process or app.
  pub fn step(&mut self, down: bool, ctrl: bool, shift: bool) {
    let stop = |r: &Row| matches!(r, Row::Item(..)) || !shift && matches!(r, Row::App(_));
    let pos = self.cursor();
    let next = if down {
      let start = pos.map_or(0, |n| n + 1);
      (start..self.rows.len()).find(|&n| stop(&self.rows[n]))
    } else {
      let end = pos.unwrap_or(self.rows.len());
      (0..end).rev().find(|&n| stop(&self.rows[n]))
    };
    if let Some(n) = next {
      self.go(n, ctrl, shift);
    }
  }
  fn go(&mut self, n: usize, ctrl: bool, shift: bool) {
    if !ctrl {
      // A click on a selected row clears it. A key never should.
      self.browser.marks.clear();
      self.selected = None;
    }
    self.activate(n, false, ctrl, shift);
  }
  /// Opens or closes the current row. When there is nothing to do, goes in or out one level.
  pub fn fold(&mut self, open: bool) {
    let Some(n) = self.cursor() else { return };
    let level = |r: &Row| match *r {
      Row::App(_) => Some(0),
      Row::Item(_, depth, _) => Some(depth),
      _ => None,
    };
    let b = &self.browser;
    let (can, is) = match self.rows[n] {
      Row::App(g) => (true, b.expanded.contains(&b.groups[g].id)),
      Row::Item(i, _, true) => (true, !b.closed.contains(&self.sample.rows[i].key())),
      Row::Item(i, ..) => {
        let p = &self.sample.rows[i];
        let inner = !p.windows.is_empty() || !p.services.is_empty();
        (inner, b.windows.contains(&p.key()))
      }
      _ => return,
    };
    let depth = level(&self.rows[n]);
    if can && is != open {
      self.activate(n, true, false, false);
    } else if !open {
      if let Some(parent) = (0..n)
        .rev()
        .find(|&k| level(&self.rows[k]).is_some_and(|d| Some(d) < depth))
      {
        self.go(parent, false, false);
      }
    } else if self.rows.get(n + 1).is_some_and(|r| level(r) > depth) {
      self.step(true, false, false);
    }
  }
}

#[derive(Default)]
pub struct Trend {
  idle_since: Option<std::time::Instant>,
  last: [u32; 2],
  consecutive: [u8; 2],
  pub alert: Option<&'static str>,
}
impl Trend {
  fn observe(&mut self, values: [u32; 2]) {
    for (i, value) in values.iter().enumerate() {
      self.consecutive[i] = if *value > self.last[i] && self.last[i] != 0 {
        self.consecutive[i].saturating_add(1)
      } else {
        0
      };
    }
    self.last = values;
    self.alert = if self.consecutive[0] >= 10 && values[0] > 1024 {
      Some("Handles growing")
    } else if self.consecutive[1] >= 10 && values[1] > 20 {
      Some("Children growing")
    } else {
      None
    };
  }
}
impl Browser {
  pub fn observe(&mut self, sample: &Sample) {
    let mut next = HashMap::with_capacity(sample.rows.len());
    let parents: HashMap<_, _> = sample.rows.iter().map(|p| (p.pid, p.started)).collect();
    for p in &sample.rows {
      if self.ignored.contains(&p.name) {
        continue;
      }
      let mut trend = self.warnings.remove(&p.key()).unwrap_or_default();
      trend.observe([p.handles, p.children]);
      if !p.app
        && p.session != 0
        && p.parent != 0
        && p.cpu == 0.
        && p.read == 0.
        && p.write == 0.
        && parents.get(&p.parent).is_none_or(|t| *t > p.started)
      {
        if trend
          .idle_since
          .get_or_insert_with(std::time::Instant::now)
          .elapsed()
          .as_secs()
          >= 300
          && trend.alert.is_none()
        {
          trend.alert = Some("Idle 5 min · parent absent");
        }
      } else {
        trend.idle_since = None;
      }
      next.insert(p.key(), trend);
    }
    self.warnings = next;
  }
}
#[cfg(test)]
mod tests {
  use super::*;
  fn fixture() -> View {
    let mut v = View::default();
    for (pid, parent, started) in [
      (1, 0, 1),
      (2, 1, 3),
      (3, 2, 2),
      (4, 5, 4),
      (5, 4, 4),
      (6, 20, 8),
    ] {
      v.sample.rows.push(Process {
        pid,
        parent,
        started,
        name: format!("job{pid}"),
        ..Default::default()
      });
    }
    v.browser.mode = 1;
    v.rebuild();
    v
  }
  #[test]
  fn compact_apps_keep_children_and_total_memory() {
    let mut v = fixture();
    v.browser.mode = 0;
    for row in &mut v.sample.rows[..2] {
      row.image = "C:\\app.exe".into();
      row.memory = 10.;
    }
    v.sample.rows[0].app = true;
    v.rebuild();
    let idx = v
      .rows
      .iter()
      .find_map(|r| if let Row::App(i) = r { Some(*i) } else { None })
      .unwrap();
    assert_eq!(v.browser.groups[idx].sum[3], 20.);
    v.browser.expanded.insert(v.browser.groups[idx].id.clone());
    v.rebuild();
    assert_eq!(
      v.rows
        .iter()
        .filter_map(|r| r.index())
        .collect::<HashSet<_>>()
        .len(),
      6
    );
    assert_eq!(v.browser.filtered.len(), 6);
  }
  #[test]
  fn arrow_keys_reach_apps_and_open_them() {
    let mut v = fixture();
    v.browser.mode = 0;
    for row in &mut v.sample.rows[..2] {
      row.image = "C:\\app.exe".into();
    }
    v.sample.rows[0].app = true;
    v.rebuild();
    let rows = v.rows.len();
    v.step(true, false, false);
    assert!(matches!(v.rows[v.cursor().unwrap()], Row::App(_)));
    assert_eq!(v.browser.marks.len(), 2);
    v.fold(true);
    assert_eq!(v.rows.len(), rows + 2);
    v.fold(true);
    assert_eq!(v.browser.marks.len(), 1);
    v.fold(false);
    assert_eq!(v.browser.marks.len(), 2);
    v.fold(false);
    assert_eq!(v.rows.len(), rows);
    v.browser.mode = 1;
    v.rebuild();
    v.browser.marks.clear();
    v.selected = None;
    v.step(true, false, false);
    let open = v.rows.len();
    v.fold(false);
    assert!(v.rows.len() < open);
    v.fold(true);
    assert_eq!(v.rows.len(), open);
  }
  #[test]
  fn service_children_follow_their_host_without_inflating_counts() {
    let mut v = fixture();
    v.browser.mode = 2;
    v.sample.rows[0].services = "wuauserv · Update\nother · Other".into();
    v.browser.windows.insert(v.sample.rows[0].key());
    v.query = "update".into();
    v.rebuild();
    assert_eq!(v.rows.len(), 3);
    assert_eq!(v.browser.filtered.len(), 1);
    assert!(v.rows.iter().all(|r| r.index() == Some(0)));
  }
  #[test]
  fn every_column_has_a_value_or_unavailable_marker() {
    let p = Process {
      name: "demo.exe".into(),
      ..Default::default()
    };
    for col in 0..LABELS.len() {
      assert!(!p.field(col).is_empty());
    }
    assert_eq!(p.field(79), "demo.exe");
    for col in 66..=78 {
      assert_eq!(p.field(col), "—");
    }
  }
  #[test]
  fn tree_survives_orphans_reuse_cycles_and_collapse() {
    let mut v = fixture();
    assert_eq!(
      v.rows
        .iter()
        .filter_map(|r| r.index())
        .collect::<HashSet<_>>()
        .len(),
      6
    );
    assert!(v.rows.iter().any(|r| matches!(r, Row::Item(2, 0, _))));
    v.browser.closed.insert((1, 1));
    v.rebuild();
    assert_eq!(v.rows.len(), 5);
    v.query = "JOB2 | 6".into();
    v.rebuild();
    assert_eq!(v.rows.len(), 2);
  }
  #[test]
  fn hidden_programs_are_found_by_search_and_by_jumping() {
    let mut v = fixture();
    v.browser.hidden.insert("job2".into());
    v.rebuild();
    assert_eq!(v.browser.filtered.len(), 5);
    v.query = "job2".into();
    v.rebuild();
    assert_eq!(v.browser.filtered.len(), 1);
    let key = v.sample.rows[1].key();
    tools::jump(&mut v, key);
    assert_eq!(v.selected, Some(key));
    assert_eq!(v.browser.filtered.len(), 6);
  }
  #[test]
  fn range_and_toggle_track_identity() {
    let mut v = fixture();
    v.select(0, false, false);
    v.select(2, false, true);
    assert_eq!(v.browser.marks.len(), 3);
    v.select(1, true, false);
    assert_eq!(v.browser.marks.len(), 2);
  }
  #[test]
  fn filtering_discards_hidden_action_targets() {
    let mut v = fixture();
    v.select(0, false, false);
    v.select(2, false, true);
    v.query = "job1".into();
    v.rebuild();
    assert_eq!(v.browser.marks, HashSet::from([(1, 1)]));
    assert_eq!(v.selected, Some((1, 1)));
    v.sample.rows[0].started += 1;
    v.rebuild();
    assert!(v.browser.marks.is_empty() && v.selected.is_none());
  }
  #[test]
  fn role_and_io_are_searchable_or_sortable() {
    let mut v = fixture();
    let p = &mut v.sample.rows[0];
    p.extra = info::Extra {
      role: info::role("browser.exe --type=renderer"),
      ..Default::default()
    }
    .into();
    p.read = 4.;
    p.write = 5.;
    p.stats[22] = 6.;
    assert_eq!(p.number(64), 15.);
    v.query = "renderer".into();
    v.rebuild();
    assert_eq!(v.rows.len(), 1);
  }
  #[test]
  fn isolated_spike_does_not_trigger_growth_warning() {
    let mut trend = Trend::default();
    trend.observe([60, 1]);
    trend.observe([5000, 1]);
    trend.observe([60, 1]);
    assert!(trend.alert.is_none());
    for n in 0..12 {
      trend.observe([1200 + n, 1]);
    }
    assert!(trend.alert.is_some());
    trend.observe([200, 1]);
    assert!(trend.alert.is_none());
  }
}
