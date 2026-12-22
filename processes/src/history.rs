//! Opt-in recording and bounded queries for the native companion.
use super::*;
use std::{
  collections::{HashMap, HashSet},
  path::PathBuf,
  sync::Arc,
  time::{Duration, Instant},
};
pub(super) mod controls;
mod engine;
mod storage;
pub use engine::Engine;
use storage::{Settings, MIB};
type Key = browser::Key;
/// History counts time in ticks: this many per second, with one reading each.
pub const TICK: i64 = 2;
const MINUTE: i64 = 60 * TICK;
pub const DAY: i64 = 1440 * MINUTE;
/// Windows' clock starts this many seconds before the Unix one.
const EPOCH: i64 = 11644473600;
pub const CORE: usize = 9;
const FIELDS: usize = 16;
pub const GAP: u8 = 1;
const PARTIAL: u8 = 2;
const CLOCK: u8 = 4;
/// Why the readings before a frame are missing.
const REASONS: [(u8, &str); 4] = [
  (OFF, "Recording was off"),
  (CLOSED, "TrayPulse was closed"),
  (ASLEEP, "PC was asleep"),
  (SHUT, "PC was off"),
];
const OFF: u8 = 8;
const CLOSED: u8 = 16;
const ASLEEP: u8 = 32;
const SHUT: u8 = 64;
pub fn reason(flags: u8) -> Option<&'static str> {
  REASONS.iter().find(|r| flags & r.0 != 0).map(|r| r.1)
}
pub const NAMES: [&str; CORE] = [
  "CPU utilization",
  "Memory",
  "Disk",
  "Network",
  "GPU",
  "Battery",
  "Processes",
  "Threads",
  "Handles",
];
pub const UNITS: [&str; CORE] = ["%", "bytes", "B/s", "B/s", "%", "%", "", "", ""];
/// Shown for network speeds in bits. Recordings always hold bytes.
const NET: &str = "net";
pub const COLUMNS: [&str; FIELDS] = [
  "CPU",
  "Memory",
  "Disk",
  "Network",
  "GPU",
  "Power impact",
  "Threads",
  "Handles",
  "I/O",
  "Read",
  "Write",
  "GPU memory",
  "Commit",
  "Working set",
  "Received",
  "Sent",
];
pub const NA: f32 = f32::NAN;
pub fn now() -> i64 {
  info::now() / (10_000_000 / TICK) - EPOCH * TICK
}
pub fn stamp(t: i64, long: bool) -> String {
  use windows_sys::Win32::System::Time::*;
  let v = (t + EPOCH * TICK) * (10_000_000 / TICK);
  let ft = FILETIME {
    dwLowDateTime: v as u32,
    dwHighDateTime: (v >> 32) as u32,
  };
  unsafe {
    let mut utc: SYSTEMTIME = zeroed();
    let mut local = zeroed();
    if FileTimeToSystemTime(&ft, &mut utc) == 0
      || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
    {
      return "—".into();
    }
    let mut clock = super::settings::clock(&local);
    if !long {
      return clock;
    }
    if utc.wMilliseconds != 0 {
      let seconds = clock.rfind(':').map_or(clock.len(), |i| i + 3);
      clock.insert_str(seconds, &format!(".{}", utc.wMilliseconds / 100));
    }
    let mut converted = zeroed();
    SystemTimeToFileTime(&local, &mut converted);
    let offset = (((converted.dwHighDateTime as i64) << 32) + converted.dwLowDateTime as i64 - v)
      / 600_000_000;
    format!(
      "{} {clock} {:+03}:{:02}",
      super::settings::date(&local),
      offset / 60,
      offset.abs() % 60
    )
  }
}
pub fn value(v: f32, unit: &str) -> String {
  if !v.is_finite() {
    return "—".into();
  }
  match unit {
    "bytes" => bytes(v as f64),
    "B/s" => metric(2, Some(v as f64)),
    NET => metric(3, Some(v as f64)),
    "%" => format!("{v:.1}%"),
    "" => format!("{v:.0}"),
    _ => format!("{v:.1} {unit}"),
  }
}
pub fn task_unit(i: usize) -> &'static str {
  match i {
    0 | 4 | 5 | 16 => "%",
    1 | 11..=13 => "bytes",
    6 | 7 => "",
    17 => "s",
    _ => "B/s",
  }
}
#[derive(Clone)]
pub struct Task {
  pub peak: f32,
  pub ticks: u8,
  pub name: Arc<str>,
  pub key: Key,
  pub values: [f32; FIELDS],
}
#[derive(Clone)]
pub struct Frame {
  pub at: i64,
  pub ticks: u8,
  pub flags: u8,
  pub core: [f32; CORE],
  pub peaks: [f32; CORE],
  pub extra: Vec<(Arc<str>, f32)>,
  pub rows: Vec<Task>,
}
impl Frame {
  fn new(at: i64) -> Self {
    Self {
      at,
      ticks: 1,
      flags: 0,
      core: [NA; CORE],
      peaks: [NA; CORE],
      extra: vec![],
      rows: vec![],
    }
  }
  pub fn get(&self, name: &str) -> f32 {
    if let Some(n) = NAMES.iter().position(|v| *v == name) {
      return self.core[n];
    }
    self
      .extra
      .iter()
      .find(|(k, _)| **k == *name)
      .map_or(NA, |(_, v)| *v)
  }
  fn observe(&mut self, key: Option<Key>) {
    let Some(r) = self.rows.iter().find(|r| key.is_none_or(|k| r.key == k)) else {
      self.core.fill(NA);
      self.peaks.fill(NA);
      return;
    };
    self.core = [
      r.values[0],
      r.values[1],
      r.values[2],
      r.values[3],
      r.values[4],
      NA,
      self.rows.len() as f32,
      r.values[6],
      r.values[7],
    ];
    self.peaks = self.core;
    self.peaks[0] = r.peak;
    for (i, &v) in r.values.iter().enumerate() {
      self.extra.push((
        format!("Process · {} [{}]", COLUMNS[i], task_unit(i)).into(),
        v,
      ))
    }
  }
}
fn rank(rows: &mut Vec<Task>, limit: usize) {
  if rows.len() <= limit {
    return;
  }
  if limit == 0 {
    rows.clear();
    return;
  }
  let mut indices: Vec<_> = (0..rows.len()).collect();
  let mut selected = HashSet::new();
  for field in [0, 1, 2, 3, 4, 8] {
    indices.sort_unstable_by(|&a, &b| {
      rows[b].values[field]
        .max(0.)
        .total_cmp(&rows[a].values[field].max(0.))
    });
    for &i in indices.iter().take(limit / 6) {
      if rows[i].values[field] > 0. {
        selected.insert(i);
      }
    }
  }
  indices.sort_unstable_by(|&a, &b| rows[b].values[0].total_cmp(&rows[a].values[0]));
  for i in indices {
    if selected.len() >= limit {
      break;
    }
    selected.insert(i);
  }
  let mut i = 0;
  rows.retain(|_| {
    let take = selected.contains(&i);
    i += 1;
    take
  });
  rows.shrink_to_fit();
}
#[derive(Clone)]
pub struct Summary {
  pub task: Task,
  pub peak: f32,
  pub ticks: u32,
  pub first: i64,
  pub last: i64,
  pub points: u32,
  pub trend: [f32; 32],
  weights: [u32; FIELDS],
}
impl Summary {
  fn new(r: &Task, at: i64) -> Self {
    Self {
      task: r.clone(),
      peak: NA,
      ticks: 0,
      first: at,
      last: at,
      points: 0,
      trend: [NA; 32],
      weights: [0; FIELDS],
    }
  }
  fn add(&mut self, r: &Task, f: &Frame, bucket: usize, range: bool, field: usize) {
    self.points += 1;
    self.last = f.at;
    self.ticks += r.ticks as u32;
    self.peak = self.peak.max(r.peak);
    self.trend[bucket] = self.trend[bucket].max(r.values[field]);
    for (i, &n) in r.values.iter().enumerate() {
      if !n.is_finite() {
        continue;
      }
      let w = r.ticks as u32;
      let old = self.weights[i];
      let v = &mut self.task.values[i];
      *v = if range && matches!(i, 2 | 3 | 8..=10 | 14 | 15) {
        (if old == 0 { 0. } else { *v }) + n * w as f32 / TICK as f32
      } else if range && matches!(i, 1 | 6 | 7 | 11..=13) {
        v.max(n)
      } else if old == 0 {
        n
      } else {
        *v + (n - *v) * w as f32 / (w + old) as f32
      };
      self.weights[i] += w;
    }
  }
}
fn combine(batch: &[Frame], limit: usize) -> Frame {
  let mut out = Frame::new(batch.last().unwrap().at);
  out.ticks = 0;
  let mut sums = [0.; CORE];
  let mut weights = [0.; CORE];
  let mut extra = HashMap::new();
  let mut tasks = HashMap::new();
  for f in batch {
    out.flags |= f.flags;
    out.ticks = out.ticks.saturating_add(f.ticks).min(MINUTE as u8);
    let w = f.ticks as f32;
    for (i, &v) in f.core.iter().enumerate() {
      if v.is_finite() {
        sums[i] += v * w;
        weights[i] += w;
        out.peaks[i] = out.peaks[i].max(f.peaks[i]);
      }
    }
    for (k, v) in &f.extra {
      let pair = extra.entry(k).or_insert((0., 0.));
      if v.is_finite() {
        pair.0 += *v * w;
        pair.1 += w
      }
    }
    for r in &f.rows {
      tasks
        .entry(r.key)
        .or_insert_with(|| Summary::new(r, f.at))
        .add(r, f, 0, false, 0)
    }
  }
  for i in 0..CORE {
    out.core[i] = sums[i] / weights[i]
  }
  out.extra = extra
    .into_iter()
    .take(256)
    .map(|(k, (v, n))| (k.clone(), v / n))
    .collect();
  out.rows = tasks
    .into_values()
    .map(|mut s| {
      s.task.peak = s.peak;
      s.task.ticks = s.ticks.min(MINUTE as u32) as u8;
      s.task
    })
    .collect();
  rank(&mut out.rows, limit);
  out
}
#[derive(Clone, Default, PartialEq)]
pub struct Query {
  pub span: i64,
  pub end: i64,
  pub from: i64,
  pub to: i64,
  pub range: bool,
  pub watch: bool,
  pub run: Option<Key>,
  pub curve: Option<Key>,
  pub field: usize,
  pub extras: Vec<String>,
}
#[derive(Default, Clone)]
pub struct ChartData {
  pub points: Vec<Frame>,
  pub rows: Vec<Summary>,
  pub events: Vec<(i64, String)>,
  pub metrics: Vec<String>,
  pub earliest: i64,
  pub start: i64,
  pub end: i64,
  pub bad: bool,
  pub partial: bool,
  pub gaps: usize,
  pub covered: u64,
}
#[derive(Clone, Default)]
pub struct Watch {
  pub path: String,
  pub name: String,
  pub key: Key,
  pub on: bool,
}
pub enum Action {
  Record,
  Watch(Watch),
  ToggleWatch,
  Clear(bool),
  Settings(Settings),
  Refresh,
}
pub struct Request {
  pub query: Query,
  pub action: Option<Action>,
}
#[derive(Default)]
pub struct ResultSet {
  pub data: ChartData,
  pub recording: bool,
  pub watch: Watch,
  pub settings: Settings,
  pub size: u64,
  pub message: String,
  pub status: String,
}

pub const TOP_Y: i32 = STRIP + 40;
pub const LEFT: i32 = 70;
/// Room under the charts for the time axis, the slider and the divider.
pub const UNDER: i32 = 84;
/// Inside the table: the title line and the first row.
pub const LINE: i32 = 46;
pub const ROWS: i32 = 76;
pub const TICKS: i32 = 6;
/// Percent of the window above the table before the divider is moved.
pub const SPLIT: i32 = 69;
pub const SPANS: [(i64, &str); 11] = [
  (5 * MINUTE, "5 minutes"),
  (15 * MINUTE, "15 minutes"),
  (60 * MINUTE, "1 hour"),
  (180 * MINUTE, "3 hours"),
  (360 * MINUTE, "6 hours"),
  (DAY, "1 day"),
  (3 * DAY, "3 days"),
  (7 * DAY, "7 days"),
  (30 * DAY, "30 days"),
  (0, "All"),
  (-1, "Custom…"),
];
pub struct Lane {
  pub name: String,
  pub overlay: Option<String>,
  pub weight: i32,
}
impl Lane {
  fn new(name: &str) -> Self {
    Self {
      name: name.into(),
      overlay: None,
      weight: 100,
    }
  }
}
pub enum Drag {
  Select(i64),
  Pill(usize),
  Lane(usize),
  Size(usize, i32),
  Split,
  Nav(i64, i64),
}
pub struct Page {
  pub result: ResultSet,
  pub q: Query,
  pub search: String,
  pub lanes: Vec<Lane>,
  pub lane: usize,
  pub offset: usize,
  pub first: usize,
  pub selected: Option<Key>,
  pub visible: Vec<usize>,
  pub sort: usize,
  pub desc: bool,
  pub columns: [u32; 2],
  pub shift: usize,
  pub hover: Option<i64>,
  pub drag: Option<Drag>,
  pub split: i32,
  pub prompt: usize,
  pub action: Option<Action>,
  pub pending: bool,
  pub notice: String,
  pub expand: HashSet<String>,
  pub groups: HashMap<String, Vec<usize>>,
  pub peaks: bool,
}
impl Default for Page {
  fn default() -> Self {
    let mut columns = [63, 63 | (1 << 16) | (1 << 17)];
    if let Ok(s) =
      std::fs::read_to_string(storage::default_root().with_file_name("history-columns.txt"))
    {
      for (v, w) in columns.iter_mut().zip(s.split_whitespace()) {
        *v = w.parse().unwrap_or(*v)
      }
    }
    Self {
      result: ResultSet::default(),
      q: Query {
        span: 5 * MINUTE,
        ..Default::default()
      },
      search: String::new(),
      lanes: vec![Lane::new(NAMES[0])],
      lane: 0,
      offset: 0,
      first: 0,
      selected: None,
      visible: vec![],
      sort: 0,
      desc: true,
      columns,
      shift: 0,
      hover: None,
      drag: None,
      split: 0,
      prompt: 0,
      action: None,
      pending: true,
      notice: String::new(),
      expand: HashSet::new(),
      groups: HashMap::new(),
      peaks: true,
    }
  }
}
impl Page {
  pub fn table(&self, l: Layout) -> i32 {
    let low = TOP_Y + UNDER + 90;
    (l.height * SPLIT / 100 + self.split).clamp(low, (l.height - FOOT - 140).max(low))
  }
  pub fn slots(&self, l: Layout) -> usize {
    ((l.height - FOOT - self.table(l) - ROWS - services::SUMMARY) / ROW).max(1) as usize
  }
  pub fn bands(&self, l: Layout) -> Vec<(usize, i32, i32)> {
    let height = self.table(l) - TOP_Y - UNDER;
    let count = (height / 90).max(1) as usize;
    let end = (self.offset + count).min(self.lanes.len());
    let mut sum = self.lanes[self.offset..end]
      .iter()
      .map(|b| b.weight)
      .sum::<i32>();
    let mut y = TOP_Y;
    (self.offset..end)
      .map(|i| {
        let w = self.lanes[i].weight;
        let h = (height + TOP_Y - y) * w / sum;
        let start = y;
        y += h;
        sum -= w;
        (i, start, h)
      })
      .collect()
  }
  pub fn at(&self, l: Layout, x: i32) -> i64 {
    let d = &self.result.data;
    let w = (l.width - 2 * LEFT).max(1);
    d.start + (x - LEFT).clamp(0, w) as i64 * (d.end - d.start) / w as i64
  }
  pub fn x(&self, l: Layout, at: i64) -> i32 {
    let d = &self.result.data;
    LEFT
      + ((at - d.start) * (l.width - 2 * LEFT) as i64 / (d.end - d.start).max(1))
        .clamp(0, l.width as i64) as i32
  }
  /// The time under the pointer, else the selected or latest one.
  fn moment(&self) -> i64 {
    let to = self.q.to;
    let end = self.result.data.end;
    self.hover.unwrap_or(if to > 0 { to } else { end })
  }
  /// Why there is no reading at the current time.
  pub fn missing(&self) -> Option<&'static str> {
    let t = self.moment();
    let after = self.result.data.points.iter().find(|p| p.at > t)?;
    reason(after.flags)
  }
  pub fn current(&self) -> Option<&Frame> {
    let d = &self.result.data;
    let t = self.moment();
    let i = d.points.partition_point(|p| p.at <= t);
    d.points
      .get(i.checked_sub(1)?)
      .filter(|f| t - f.at <= ((d.end - d.start) / 1000).max(5 * TICK))
  }
  pub fn fields(&self) -> Vec<usize> {
    if self.q.watch {
      return vec![18, 19, 20, 21, 17];
    }
    let mask = self.columns[self.q.range as usize];
    (0..18)
      .filter(|i| mask & (1 << i) != 0)
      .skip(self.shift)
      .collect()
  }
  pub fn cell(&self, r: &Summary, i: usize) -> String {
    match i {
      18 => r.task.key.0.to_string(),
      19 => stamp(r.first, true),
      20 => r.points.to_string(),
      21 => if !self.result.watch.on {
        "Stopped"
      } else if now() - r.last <= 5 * TICK {
        "Recording"
      } else {
        "Exited"
      }
      .into(),
      _ => value(
        r.number(i),
        if self.q.range && matches!(i, 2 | 3 | 8..=10 | 14 | 15) {
          "bytes"
        } else if matches!(i, 3 | 14 | 15) {
          NET
        } else {
          task_unit(i)
        },
      ),
    }
  }
  pub fn rebuild(&mut self) {
    let rows = &self.result.data.rows;
    self.visible.clear();
    self.groups.clear();
    let term = self.search.trim().to_lowercase();
    let mut ids: Vec<_> = (0..rows.len())
      .filter(|&i| {
        term.is_empty()
          || rows[i].task.name.to_lowercase().contains(&term)
          || rows[i].task.key.0.to_string() == term
      })
      .collect();
    ids.sort_unstable_by(|&i, &j| {
      let a = &rows[i];
      let b = &rows[j];
      let ord = if self.sort == 99 {
        a.task.name.cmp(&b.task.name)
      } else {
        a.number(self.sort)
          .max(-1.)
          .total_cmp(&b.number(self.sort).max(-1.))
      };
      (if self.desc { ord.reverse() } else { ord }).then(a.task.key.cmp(&b.task.key))
    });
    if self.q.watch {
      self.visible = ids;
    } else {
      for &i in &ids {
        self
          .groups
          .entry(rows[i].task.name.to_string())
          .or_default()
          .push(i)
      }
      for i in ids {
        let name = &rows[i].task.name;
        let group = &self.groups[&**name];
        if group[0] == i {
          self.visible.push(i);
          if self.expand.contains(&**name) || !term.is_empty() {
            self.visible.extend_from_slice(&group[1..])
          }
        }
      }
    }
    self.first = self.first.min(self.visible.len().saturating_sub(1));
    if !self
      .visible
      .iter()
      .any(|&i| Some(rows[i].task.key) == self.selected)
    {
      self.selected = None
    }
  }
  pub fn selection(&self) -> Option<&Summary> {
    self
      .result
      .data
      .rows
      .iter()
      .find(|r| Some(r.task.key) == self.selected)
  }
  pub fn request(&mut self) -> Request {
    self.pending = false;
    self.q.extras = self
      .lanes
      .iter()
      .flat_map(|b| std::iter::once(&b.name).chain(b.overlay.iter()))
      .filter(|n| !NAMES.contains(&n.as_str()))
      .cloned()
      .collect();
    self.q.field = NAMES
      .iter()
      .position(|n| *n == self.lanes[0].name)
      .unwrap_or(0)
      .min(4);
    Request {
      query: self.q.clone(),
      action: self.action.take(),
    }
  }
  pub fn refresh(&mut self, result: ResultSet) {
    self.result = result;
    if self.q.watch
      && (self.q.run.is_none()
        || self.q.end == 0
          && self.result.watch.on
          && !self
            .result
            .data
            .rows
            .iter()
            .any(|r| Some(r.task.key) == self.q.run && self.result.data.end - r.last <= 5 * TICK))
    {
      let latest = self
        .result
        .data
        .rows
        .iter()
        .max_by_key(|r| (r.last, r.task.key.1))
        .map(|r| r.task.key);
      if latest != self.q.run {
        self.q.run = latest;
        self.pending = true;
      }
    }
    self.rebuild()
  }
  pub fn export(&self) -> String {
    let mut s = String::from("Time");
    for l in &self.lanes {
      s.push_str(&format!("\t{}", l.name));
      if let Some(k) = &l.overlay {
        s.push_str(&format!("\t{k}"))
      }
    }
    for p in &self.result.data.points {
      s.push_str(&format!("\r\n{}", stamp(p.at, true)));
      for l in &self.lanes {
        for name in std::iter::once(&l.name).chain(l.overlay.iter()) {
          let n = p.get(name);
          if n.is_finite() {
            s.push_str(&format!("\t{n}"))
          } else {
            s.push_str("\t—")
          }
        }
      }
    }
    s
  }
}
impl Summary {
  pub fn number(&self, i: usize) -> f32 {
    match i {
      16 => self.peak,
      17 => self.ticks as f32 / TICK as f32,
      18 => self.task.key.0 as f32,
      19 | 21 => self.last as f32,
      20 => self.points as f32,
      _ => self.task.values[i],
    }
  }
}
/// Whether a metric is a network speed: the total, a process or an adapter.
fn network(name: &str) -> bool {
  let Some((label, "B/s]")) = name.rsplit_once(" [") else {
    return name == NAMES[3];
  };
  match label.rsplit_once(" · ") {
    Some((_, "Network" | "Received" | "Sent" | "Receive" | "Send")) => true,
    Some((device, "Throughput")) => !device.starts_with("Disk ") && !device.starts_with("Volume "),
    _ => false,
  }
}
pub fn unit(name: &str) -> &str {
  if super::draw::in_bits() && network(name) {
    return NET;
  }
  NAMES
    .iter()
    .position(|k| *k == name)
    .map(|i| UNITS[i])
    .unwrap_or_else(|| {
      name
        .rsplit_once('[')
        .map_or("", |(_, u)| u.trim_end_matches(']'))
    })
}
