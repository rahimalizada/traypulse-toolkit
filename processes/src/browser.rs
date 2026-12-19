use super::*;
use std::collections::{HashMap, HashSet};
pub const LABELS: [&str; 66] = [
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
];
pub type Key = (u32, i64);
pub const MODES: [&str; 4] = ["Apps", "Tree", "List", "Users"];
impl Process {
  pub fn key(&self) -> Key {
    (self.pid, self.started)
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
      51 => self.started as f64,
      64 => self.read + self.write + self.stats[22],
      61 | 62 => self.video[col - 61].unwrap_or(-1.),
      _ => 0.,
    }
  }
  pub fn text(&self, col: usize) -> &str {
    match col {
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
  Item(usize, usize, bool),
  Window(usize, usize),
}
impl Row {
  pub fn index(self) -> Option<usize> {
    match self {
      Self::Item(i, ..) | Self::Window(i, _) => Some(i),
      _ => None,
    }
  }
}
#[derive(Default)]
pub struct Group {
  pub label: String,
  pub id: String,
  pub members: Vec<usize>,
  pub sum: [f64; 7],
}
#[derive(Default)]
pub struct Browser {
  pub warnings: HashMap<Key, Trend>,
  pub ignored: HashSet<String>,
  pub panel: i32,
  pub widths: HashMap<usize, i32>,
  pub mode: usize,
  pub groups: Vec<Group>,
  pub folded: HashSet<String>,
  pub closed: HashSet<Key>,
  pub windows: HashSet<Key>,
  pub filtered: Vec<usize>,
  pub marks: HashSet<Key>,
  pub anchor: Option<Key>,
  pub hold: HashMap<Key, usize>,
  pub focus: HashSet<String>,
  pub only_focus: bool,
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
      &[1, 2, 3, 4, 5, 6][..]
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
  pub fn freeze(&mut self, sample: &Sample, rows: &[Row]) {
    if self.hold.is_empty() {
      for (n, row) in rows.iter().enumerate() {
        if let Row::Item(i, ..) = row {
          self.hold.insert(sample.rows[*i].key(), n);
        }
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
    let mut ids = Vec::with_capacity(ps.len());
    let live: HashSet<_> = ps.iter().map(Process::key).collect();
    b.marks.retain(|k| live.contains(k));
    b.closed.retain(|k| live.contains(k));
    b.windows.retain(|k| live.contains(k));
    for (i, p) in ps.iter().enumerate() {
      if (b.hide_system && p.kind() == 2)
        || (b.only_focus && !b.focus.contains(&p.name.to_ascii_lowercase()))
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
        0 | 47..=50 | 52..=60 | 63 | 65 => a
          .text(self.sort)
          .bytes()
          .map(|c| c.to_ascii_lowercase())
          .cmp(d.text(self.sort).bytes().map(|c| c.to_ascii_lowercase())),
        n => a.number(n).total_cmp(&d.number(n)),
      };
      (if self.desc { cmp.reverse() } else { cmp }).then(a.pid.cmp(&d.pid))
    });
    b.filtered.clone_from(&ids);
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
      for root in roots.into_iter().chain(ids) {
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
        .extend(ids.into_iter().map(|i| Row::Item(i, 0, false)));
    } else {
      let mut groups = HashMap::new();
      let apps: HashSet<_> = ids
        .iter()
        .filter(|&&i| ps[i].app)
        .map(|&i| (&*ps[i].image, ps[i].session))
        .collect();
      for i in ids {
        let p = &ps[i];
        let mut identity = "";
        let label = if b.mode == 3 {
          format!("{} · session {}", p.user, p.session)
        } else if !p.image.is_empty() && apps.contains(&(&*p.image, p.session)) {
          identity = &p.image;
          format!(
            "{} (session {})",
            p.name.trim_end_matches(".exe"),
            p.session
          )
        } else {
          SECTIONS[p.kind()].to_string()
        };
        let idx = *groups.entry((identity, label.clone())).or_insert_with(|| {
          b.groups.push(Group {
            id: format!("{identity}|{label}"),
            label,
            ..Default::default()
          });
          b.groups.len() - 1
        });
        let g = &mut b.groups[idx];
        g.members.push(i);
        for (s, n) in g.sum.iter_mut().zip(values(p)) {
          *s += n;
        }
      }
      if b.mode == 0 {
        b.groups.sort_by_key(|g| match g.label.as_str() {
          "System" => 2,
          "Background" => 1,
          _ => 0,
        });
      }
      for (i, g) in b.groups.iter().enumerate() {
        self.rows.push(Row::Group(i));
        if !b.folded.contains(&g.id) {
          self
            .rows
            .extend(g.members.iter().map(|&n| Row::Item(n, 0, false)));
        }
      }
    }
    if !b.windows.is_empty() {
      for n in (0..self.rows.len()).rev() {
        if let Row::Item(i, ..) = self.rows[n] {
          if b.windows.contains(&ps[i].key()) {
            self.rows.splice(
              n + 1..n + 1,
              (0..ps[i].windows.len()).map(|j| Row::Window(i, j)),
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
