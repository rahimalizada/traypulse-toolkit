use super::*;
use std::{fs, io};
use storage::{Archive, BLOCK, HOUR};
fn val(n: Option<f64>) -> f32 {
  n.map_or(NA, |v| v as f32)
}
fn task(p: &Process) -> Task {
  let a = &p.activity;
  Task {
    name: p.name.as_str().into(),
    peak: p.cpu as f32,
    ticks: 1,
    key: p.key(),
    values: [
      p.cpu as f32,
      p.stats[7] as f32,
      val(a[0].zip(a[1]).map(|(a, b)| a + b)),
      val(a[8]),
      val(p.gpu),
      val(a[11]),
      p.threads as f32,
      p.handles as f32,
      (p.read + p.write + p.stats[22]) as f32,
      val(a[0]),
      val(a[1]),
      val(p.video[0]),
      p.stats[10] as f32,
      p.memory as f32,
      val(a[9]),
      val(a[10]),
    ],
  }
}
fn system(at: i64, s: &Sample, perf: Option<&performance::Frame>, limit: usize) -> Frame {
  let mut f = Frame::new(at);
  for (i, v) in s.values.iter().enumerate() {
    f.core[i] = val(*v)
  }
  f.core[6] = s.rows.len() as f32;
  f.core[7] = s.rows.iter().map(|p| p.threads as f32).sum();
  f.core[8] = s.rows.iter().map(|p| p.handles as f32).sum();
  if let Some(perf) = perf {
    for d in &perf.devices {
      if d.id == "battery" {
        f.core[5] = val(d.charts.first().and_then(|c| c.value))
      }
      let take = if d.id == "cpu" || d.color == performance::GPU {
        3
      } else {
        12
      };
      for c in d.charts.iter().take(take) {
        if f.extra.len() == 128 {
          break;
        }
        f.extra.push((
          format!("{} · {} [{}]", d.name, c.name, c.unit).into(),
          val(c.value),
        ));
      }
    }
  }
  f.peaks = f.core;
  if limit != 0 {
    f.rows = s.rows.iter().map(task).collect();
    rank(&mut f.rows, limit)
  }
  f
}
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[derive(Default)]
struct Stream {
  recent: VecDeque<Frame>,
  batch: Vec<Frame>,
  bytes: usize,
  /// How long the PC had slept in total at the last reading.
  slept: i64,
  /// Turned off since the last reading.
  off: bool,
}
/// Since Windows started: how long ago that was, and how much of it the PC slept.
fn uptime() -> (i64, i64) {
  use windows_sys::Win32::System::{
    SystemInformation::GetTickCount64, WindowsProgramming::QueryUnbiasedInterruptTime,
  };
  let mut awake = 0;
  let total = unsafe {
    QueryUnbiasedInterruptTime(&mut awake);
    GetTickCount64() as i64
  };
  let tick = 1000 / TICK;
  (total / tick, (total - awake as i64 / 10_000) / tick)
}
fn started() -> i64 {
  let mut t: [FILETIME; 4] = unsafe { zeroed() };
  let [born, exit, kernel, user] = &mut t;
  unsafe {
    let me = windows_sys::Win32::System::Threading::GetCurrentProcess();
    windows_sys::Win32::System::Threading::GetProcessTimes(me, born, exit, kernel, user);
  }
  info::ticks(t[0]) / (10_000_000 / TICK) - EPOCH * TICK
}
/// Which event since the `last` saved reading explains why recording starts anew.
fn cause(last: i64, boot: i64, start: i64) -> u8 {
  if last < boot {
    SHUT
  } else if last < start {
    CLOSED
  } else {
    OFF
  }
}
impl Stream {
  /// Notes on a frame that follows a gap why there was one.
  fn explain(&mut self, f: &mut Frame, a: &Archive, watch: bool) {
    let (up, slept) = uptime();
    f.flags |= match self.recent.back() {
      Some(last) if f.at - last.at <= 2 * TICK => 0,
      Some(_) if self.off => OFF,
      Some(_) if slept - self.slept >= TICK => ASLEEP,
      Some(_) => 0,
      None => a
        .latest(watch)
        .map_or(0, |last| cause(last, f.at - up, started())),
    };
    self.slept = slept;
    self.off = false;
  }
  fn flush(&mut self, a: &mut Archive, watch: bool) -> io::Result<()> {
    if self.batch.is_empty() {
      return Ok(());
    }
    let saved = a.append(&self.batch, watch);
    self.batch.clear();
    saved
  }
  fn push(&mut self, mut f: Frame, a: &mut Archive, watch: bool) -> io::Result<()> {
    if let Some(last) = self.recent.back().map(|f| f.at) {
      if f.at <= last || f.at - last > 2 * TICK {
        self.flush(a, watch)?;
        f.flags |= GAP;
        if f.at <= last {
          self.recent.clear();
          self.bytes = 0;
          f.flags |= CLOCK
        }
      }
    } else {
      f.flags |= GAP
    }
    // Device names rarely change, so readings share them.
    if let Some(last) = self.recent.back() {
      for (new, old) in f.extra.iter_mut().zip(&last.extra) {
        if new.0 == old.0 {
          new.0 = old.0.clone()
        }
      }
    }
    // A file holds one hour, so a batch must not cross into the next one.
    if self
      .batch
      .first()
      .is_some_and(|b| b.at / HOUR != f.at / HOUR)
    {
      self.flush(a, watch)?
    }
    self.batch.push(f.clone());
    let cost = |p: &Frame| {
      size_of::<Frame>()
        + p.extra.len() * size_of::<(Arc<str>, f32)>()
        + p
          .rows
          .iter()
          .map(|r| r.name.len() + size_of::<Task>())
          .sum::<usize>()
    };
    self.bytes += cost(&f);
    self.recent.push_back(f);
    while self.recent.len() as i64 > 10 * MINUTE || self.bytes > 6 * 1024 * 1024 {
      self.bytes -= cost(&self.recent.pop_front().unwrap())
    }
    if self.batch.len() == BLOCK {
      self.flush(a, watch)?
    }
    Ok(())
  }
}
pub struct Engine {
  archive: Archive,
  streams: [Stream; 2],
  recording: bool,
  watch: Watch,
  pub(crate) monitor: Option<Monitor>,
  pub(crate) perf: Option<performance::Sampler>,
  next: Instant,
  message: String,
  cache: Option<(Query, ChartData)>,
  maintenance: i64,
}
impl Drop for Engine {
  fn drop(&mut self) {
    let _ = self.flush();
  }
}
impl Engine {
  pub fn new() -> Self {
    let config = Settings::load();
    let mut message = String::new();
    let archive = Archive::open(config.clone()).unwrap_or_else(|_| {
      message = "History folder unavailable".into();
      Archive::empty(config)
    });
    Self::from_archive(archive, message)
  }
  fn from_archive(archive: Archive, message: String) -> Self {
    let mut e = Self {
      archive,
      streams: Default::default(),
      recording: false,
      watch: Watch::default(),
      monitor: None,
      perf: None,
      next: Instant::now(),
      message,
      cache: None,
      maintenance: 0,
    };
    e.load_watch();
    e
  }
  fn load_watch(&mut self) {
    self.watch = Watch::default();
    if let Ok(s) = fs::read_to_string(self.archive.config.root.join("observation.txt")) {
      let mut lines = s.lines();
      if let (Some(name), Some(path), Some(pid), Some(start)) =
        (lines.next(), lines.next(), lines.next(), lines.next())
      {
        self.watch = Watch {
          name: name.into(),
          path: path.into(),
          key: (
            pid.parse().unwrap_or_default(),
            start.parse().unwrap_or_default(),
          ),
          on: false,
        };
        self.message = if lines.next() == Some("1") {
          "Observation interrupted · Resume to continue"
        } else {
          "Observation stopped"
        }
        .into()
      } else {
        self.message = "Damaged watch information · Delete recording to reset".into()
      }
    }
  }
  fn save_watch(&self) -> io::Result<()> {
    let w = &self.watch;
    fs::create_dir_all(&self.archive.config.root)?;
    fs::write(
      self.archive.config.root.join("observation.txt"),
      format!(
        "{}\n{}\n{}\n{}\n{}\n",
        w.name, w.path, w.key.0, w.key.1, w.on as u8
      ),
    )
  }
  pub fn active(&self) -> bool {
    self.recording || self.watch.on
  }
  pub fn wait(&self) -> Duration {
    self.next.saturating_duration_since(Instant::now())
  }
  pub fn release_view(&mut self) {
    self.cache = None;
    if !self.active() {
      self.streams = Default::default()
    }
  }
  fn flush(&mut self) -> io::Result<()> {
    for (i, s) in self.streams.iter_mut().enumerate() {
      s.flush(&mut self.archive, i == 1)?
    }
    Ok(())
  }
  fn fail(&mut self, e: io::Error) {
    self.message = format!("Recording stopped · Storage error {e}");
    self.recording = false;
    self.watch.on = false;
    self.monitor = None;
    self.perf = None;
  }
  pub fn mask(&self) -> u128 {
    (1u128 << 61)
      | (1 << 77)
      | if self.archive.config.activity {
        1 << 66
      } else {
        0
      }
  }
  pub fn poll(&mut self, reply: Option<&Reply>) {
    if !self.active() || !self.wait().is_zero() {
      return;
    }
    // Timestamp the scheduled sample before opening any slow hardware counters.
    let at = now();
    self.next = Instant::now() + Duration::from_millis(1000 / TICK as u64);
    let mask = self.mask();
    let own;
    let sample = if let Some(Reply::Processes(Some(s))) = reply {
      s
    } else {
      own = self.monitor.get_or_insert_with(Monitor::new).sample(mask);
      let Some(s) = &own else {
        self.message = "Sample unavailable".into();
        return;
      };
      s
    };
    if self.recording {
      let own_perf;
      let perf = if !self.archive.config.devices {
        None
      } else if let Some(Reply::Performance(p)) = reply {
        Some(p)
      } else {
        own_perf = self
          .perf
          .get_or_insert_with(performance::Sampler::new)
          .read();
        Some(&own_perf)
      };
      let mut f = system(at, sample, perf, self.archive.config.limit);
      self.streams[0].explain(&mut f, &self.archive, false);
      if let Err(e) = self.streams[0].push(f, &mut self.archive, false) {
        self.fail(e);
        return;
      }
    }
    if self.watch.on {
      let mut f = Frame::new(at);
      for p in &sample.rows {
        if self.watch.matches(p) {
          if f.rows.len() == 512 {
            f.flags |= PARTIAL;
            break;
          }
          f.rows.push(task(p))
        }
      }
      f.rows.sort_by_key(|p| std::cmp::Reverse(p.key.1));
      self.streams[1].explain(&mut f, &self.archive, true);
      if let Err(e) = self.streams[1].push(f, &mut self.archive, true) {
        self.fail(e);
        return;
      }
    }
    if at >= self.maintenance {
      self.maintenance = at + MINUTE;
      if let Err(err) = self.archive.compact(at) {
        self.message = format!("Compaction failed · {err}")
      }
    }
  }
  fn action(&mut self, action: Action) -> io::Result<()> {
    self.cache = None;
    self.message.clear();
    match action {
      Action::Record => {
        self.flush()?;
        self.recording = !self.recording;
        self.streams[0].off = true;
        if !self.recording {
          self.perf = None
        }
      }
      Action::Watch(w) => {
        if !self.watch.name.is_empty() || self.archive.files.iter().any(|s| s.watch) {
          self.message = "An observation already exists. Delete it before starting another.".into();
          return Ok(());
        }
        self.watch = w;
        self.save_watch()?;
      }
      Action::ToggleWatch => {
        self.flush()?;
        if !self.watch.name.is_empty() {
          self.watch.on = !self.watch.on;
          self.streams[1].off = true;
          self.save_watch()?
        }
      }
      Action::Clear(watch_only) => {
        self.watch = Watch::default();
        self.streams[1] = Stream::default();
        if !watch_only {
          self.recording = false;
          self.streams[0] = Stream::default();
          self.perf = None
        }
        self.archive.clear(watch_only)?;
        if let Err(e) = fs::remove_file(self.archive.config.root.join("observation.txt")) {
          if e.kind() != io::ErrorKind::NotFound {
            return Err(e);
          }
        }
      }
      Action::Settings(c) => {
        self.flush()?;
        if c.root != self.archive.config.root {
          if self.active() {
            self.message = "Stop recording before changing folders.".into();
            return Ok(());
          }
          let archive = Archive::open(c.clone())?;
          c.save()?;
          self.archive = archive;
          self.streams = Default::default();
          self.load_watch()
        } else {
          c.save()?;
          self.archive.config = c;
          self.archive.prune(now(), 0, false)?;
          if !self.archive.config.devices {
            self.perf = None
          }
        }
      }
      Action::Refresh => {
        self.flush()?;
        self.archive = Archive::open(self.archive.config.clone())?
      }
    }
    if !self.active() {
      self.monitor = None;
      self.perf = None
    }
    Ok(())
  }
  pub fn request(&mut self, r: Request) -> ResultSet {
    if let Some(a) = r.action {
      if let Err(e) = self.action(a) {
        self.fail(e)
      }
    }
    self.poll(None);
    let q = r.query;
    let end = if q.end == 0 { now() } else { q.end };
    let span = if q.span == 0 { 365 * DAY } else { q.span };
    let cached = self.cache.as_ref().filter(|(old, d)| {
      old == &q
        && (q.end != 0
          || (!self.active() && d.end == end)
          // New readings are invisible until they fill about one pixel.
          || end >= d.end && end - d.end < (span / 900).min(5 * MINUTE))
    });
    let data = if let Some((_, d)) = cached {
      d.clone()
    } else {
      let d = explore(&self.archive, &self.streams[q.watch as usize], &q, end);
      if span > 5 * MINUTE || q.end != 0 {
        self.cache = Some((q, d.clone()))
      } else {
        self.cache = None
      }
      d
    };
    ResultSet {
      data,
      recording: self.recording,
      watch: self.watch.clone(),
      settings: self.archive.config.clone(),
      size: self.archive.size,
      message: self.message.clone(),
      status: services::system_status(),
    }
  }
}
impl Watch {
  fn matches(&self, p: &Process) -> bool {
    if self.path.is_empty() {
      self.key == p.key()
    } else {
      self.path.eq_ignore_ascii_case(&p.image)
    }
  }
}

fn explore(archive: &Archive, stream: &Stream, q: &Query, end: i64) -> ChartData {
  let earliest = archive
    .files
    .iter()
    .find(|s| s.watch == q.watch)
    .map(|s| s.hour)
    .or_else(|| stream.recent.front().map(|f| f.at))
    .unwrap_or(end);
  let start = if q.span == 0 {
    earliest.min(end - MINUTE)
  } else {
    end - q.span
  };
  let mut d = ChartData {
    earliest,
    start,
    end,
    ..Default::default()
  };
  let bucket = ((end - start) / 1100 + 1).max(1);
  let (a, b) = if q.from != 0 && (!q.range || q.to > q.from) {
    (q.from, q.to)
  } else {
    (start, end)
  };
  let mut rows = HashMap::new();
  let mut metrics = HashSet::new();
  let mut prev = 0;
  let mut peaks = [(0, NA); 6];
  let mut moment = 0;
  let mut trends: HashMap<Key, [f32; 32]> = HashMap::new();
  let mut visit = |mut f: Frame| {
    if f.at < start || f.at > end {
      return;
    }
    if q.watch {
      f.observe(q.run)
    }
    if let Some(key) = q.curve {
      let v = f
        .rows
        .iter()
        .find(|r| r.key == key)
        .map_or(NA, |r| r.values[q.field]);
      f.extra.push(("Process curve".into(), v))
    }
    if prev != 0 && (f.flags & GAP != 0 || f.at - prev > f.ticks as i64 + 2 * TICK || f.at <= prev)
    {
      d.gaps += 1;
      if d.events.len() < 64 {
        d.events.push((
          f.at,
          if f.at <= prev || f.flags & CLOCK != 0 {
            "Clock changed".into()
          } else if let Some(why) = reason(f.flags) {
            format!("Gap · {why}")
          } else {
            "Recording gap".into()
          },
        ))
      }
      f.flags |= GAP
    }
    d.partial |= f.flags & PARTIAL != 0;
    prev = f.at;
    d.covered += f.ticks as u64;
    for (i, peak) in peaks.iter_mut().enumerate() {
      if f.peaks[i].is_finite() && (!peak.1.is_finite() || peak.1 < f.peaks[i]) {
        *peak = (f.at, f.peaks[i])
      }
    }
    for (k, _) in &f.extra {
      if metrics.len() < 256 && !metrics.contains(&**k) {
        metrics.insert(k.to_string());
      }
    }
    f.extra
      .retain(|(k, _)| q.extras.iter().any(|e| **e == **k) || &**k == "Process curve");
    let moment_hit = !q.range && !q.watch && f.at <= b;
    if moment_hit {
      rows.clear();
      moment = f.at;
    }
    if q.watch || moment_hit || (q.range && f.at >= a && f.at <= b) {
      let bin = (((f.at - start) * 32) / (end - start).max(1)).clamp(0, 31) as usize;
      for r in &f.rows {
        if moment_hit && trends.len() < 2048 {
          let t = trends.entry(r.key).or_insert([NA; 32]);
          t[bin] = t[bin].max(r.values[q.field]);
        }
        if rows.len() >= 2048 && !rows.contains_key(&r.key) {
          d.partial = true;
          continue;
        }
        rows
          .entry(r.key)
          .or_insert_with(|| Summary::new(r, f.at))
          .add(r, &f, bin, q.range && !q.watch, q.field)
      }
    }
    f.rows = Vec::new();
    f.extra.shrink_to_fit();
    if let Some(last) = d
      .points
      .last_mut()
      .filter(|p| (p.at - start) / bucket == (f.at - start) / bucket)
    {
      for i in 0..CORE {
        f.peaks[i] = f.peaks[i].max(last.peaks[i])
      }
      f.flags |= last.flags;
      *last = f;
    } else if d.points.len() < 1250 {
      d.points.push(f)
    } else {
      d.partial = true
    }
  };
  let cutoff = stream.recent.front().map_or(end, |p| p.at - 1).min(end);
  let bad = if cutoff >= start {
    archive.read(start, cutoff, q.watch, bucket >= BLOCK as i64, &mut visit)
  } else {
    false
  };
  for f in &stream.recent {
    if f.at >= start && f.at <= end {
      visit(f.clone())
    }
  }
  d.bad = bad;
  if !q.range && !q.watch && b - moment > 5 * TICK {
    rows.clear()
  }
  d.rows = rows
    .into_values()
    .map(|mut row| {
      if let Some(t) = trends.remove(&row.task.key) {
        row.trend = t;
      }
      row
    })
    .collect();
  d.points.sort_by_key(|p| p.at);
  if let Some(first) = d.points.first() {
    if start <= earliest {
      d.earliest = first.at;
    }
  }
  d.metrics = metrics.into_iter().collect();
  d.metrics.sort();
  for (i, (at, v)) in peaks.into_iter().enumerate() {
    if at != 0 {
      d.events.push((
        at,
        format!("{} peak · {}", NAMES[i], value(v, unit(NAMES[i]))),
      ))
    }
  }
  d.events.sort_by_key(|p| p.0);
  d
}
