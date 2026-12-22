use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};

pub const MIB: u64 = 1 << 20;
/// Largest block: ten frames with every process in them.
const MAX: usize = 1024 * 1024;
pub const HOUR: i64 = 60 * MINUTE;
/// Readings written together. They share one list of names, which saves most of the space.
pub const BLOCK: usize = 10;
/// Last time a file may hold, in seconds.
const LATEST: i64 = 32_503_680_000;
pub fn default_root() -> PathBuf {
  PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
    .join("TrayPulse Toolkit")
    .join("History")
}
#[derive(Clone)]
pub struct Settings {
  pub root: PathBuf,
  pub days: i64,
  pub quota: u64,
  pub limit: usize,
  pub precision: i64,
  pub devices: bool,
  pub activity: bool,
}
impl Default for Settings {
  fn default() -> Self {
    Self {
      root: default_root(),
      days: 30,
      quota: 2048 * MIB,
      limit: 20,
      precision: 7,
      devices: true,
      activity: true,
    }
  }
}
impl Settings {
  fn file() -> PathBuf {
    default_root().with_file_name("history-settings.txt")
  }
  pub fn load() -> Self {
    let mut s = Self::default();
    if let Ok(txt) = fs::read_to_string(Self::file()) {
      let mut lines = txt.lines();
      if let Some(path) = lines.next().filter(|p| Path::new(p).is_absolute()) {
        s.root = path.into()
      }
      let nums = lines
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|v| v.parse::<i64>().ok())
        .collect::<Vec<_>>();
      if let [days, quota, limit, precision, devices, activity] = nums[..] {
        s.days = days.clamp(1, 365);
        s.quota = quota.clamp(32, 4096) as u64 * MIB;
        s.limit = limit.clamp(0, 512) as usize;
        s.precision = precision.clamp(0, 365);
        s.devices = devices != 0;
        s.activity = activity != 0;
      }
    }
    s
  }
  pub fn save(&self) -> io::Result<()> {
    if !self.root.is_absolute() {
      return Err(io::Error::from(ErrorKind::InvalidInput));
    }
    fs::create_dir_all(&self.root)?;
    fs::create_dir_all(Self::file().parent().unwrap())?;
    fs::write(
      Self::file(),
      format!(
        "{}\n{} {} {} {} {} {}\n",
        self.root.display(),
        self.days,
        self.quota / MIB,
        self.limit,
        self.precision,
        self.devices as u8,
        self.activity as u8
      ),
    )
  }
}
pub(super) fn checksum(bytes: &[u8]) -> u32 {
  bytes
    .iter()
    .fold(2166136261u32, |v, &b| (v ^ b as u32).wrapping_mul(16777619))
}
fn write_str(b: &mut Vec<u8>, s: &str) {
  let s = &s[..s.floor_char_boundary(1024)];
  b.extend((s.len() as u16).to_le_bytes());
  b.extend(s.as_bytes());
}
fn seal(out: &mut Vec<u8>, version: u8, body: &[u8]) -> io::Result<()> {
  if body.len() > MAX {
    return Err(io::Error::from(ErrorKind::InvalidData));
  }
  out.extend([b'T', b'P', b'H', version]);
  out.extend((body.len() as u32).to_le_bytes());
  out.extend(checksum(body).to_le_bytes());
  out.extend(body);
  Ok(())
}
/// A block of readings: their names and summary, then the readings themselves. Wide views
/// read only the summary. A single frame is its own summary.
pub(super) fn packet(frames: &[Frame], limit: usize) -> io::Result<Vec<u8>> {
  let mut names: Vec<&str> = vec![];
  let mut ids = HashMap::new();
  let mut readings = vec![];
  let mut summary = vec![];
  let combined;
  let whole = if let [single] = frames {
    single
  } else {
    combined = combine(frames, limit);
    &combined
  };
  let mut write = |b: &mut Vec<u8>, f| write_frame(b, f, &mut names, &mut ids);
  if frames.len() > 1 {
    for f in frames {
      write(&mut readings, f)
    }
  }
  write(&mut summary, whole);
  let mut head = Vec::with_capacity(8192);
  head.push(u8::from(frames.len() > 1));
  head.extend((names.len() as u16).to_le_bytes());
  for name in names {
    write_str(&mut head, name)
  }
  head.extend(summary);
  let mut out = Vec::with_capacity(head.len() + readings.len() + 24);
  seal(&mut out, b'4', &head)?;
  if !readings.is_empty() {
    seal(&mut out, b'5', &readings)?
  }
  Ok(out)
}
fn write_frame<'a>(
  b: &mut Vec<u8>,
  f: &'a Frame,
  names: &mut Vec<&'a str>,
  ids: &mut HashMap<&'a str, u16>,
) {
  let mut id = |name| {
    *ids.entry(name).or_insert_with(|| {
      names.push(name);
      names.len() as u16 - 1
    })
  };
  b.extend(f.at.to_le_bytes());
  b.extend([f.ticks, f.flags]);
  for v in f.core.iter().chain(&f.peaks) {
    b.extend(v.to_le_bytes())
  }
  b.extend((f.extra.len() as u16).to_le_bytes());
  for (name, v) in &f.extra {
    b.extend(id(name).to_le_bytes());
    b.extend(v.to_le_bytes())
  }
  b.extend((f.rows.len() as u16).to_le_bytes());
  for r in &f.rows {
    b.extend(id(&r.name).to_le_bytes());
    b.extend(r.key.0.to_le_bytes());
    b.extend(r.key.1.to_le_bytes());
    b.extend(r.peak.to_le_bytes());
    b.push(r.ticks);
    for v in r.values {
      b.extend(v.to_le_bytes())
    }
  }
}
struct Input<'a>(&'a [u8]);
impl Input<'_> {
  fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
    self.0.split_off(..N)?.try_into().ok()
  }
  fn count(&mut self) -> Option<usize> {
    Some(u16::from_le_bytes(self.take()?) as usize)
  }
  fn text(&mut self) -> Option<Arc<str>> {
    let n = self.count()?;
    if n > 1024 {
      return None;
    }
    Some(std::str::from_utf8(self.0.split_off(..n)?).ok()?.into())
  }
  fn number(&mut self) -> Option<f32> {
    Some(f32::from_le_bytes(self.take()?))
  }
}
/// The frames in a packet, and whether readings with more detail follow it.
/// Versions 1 to 3 hold one frame, timed in seconds. Version 4 holds a block's names and
/// summary, version 5 its readings, which use those `names`.
pub(super) fn decode(
  data: &[u8],
  version: u8,
  names: &mut Vec<Arc<str>>,
) -> Option<(Vec<Frame>, bool)> {
  let mut b = Input(data);
  let mut more = false;
  if version < b'5' {
    names.clear();
  }
  if version == b'4' {
    more = b.take::<1>()? != [0];
    for _ in 0..b.count()? {
      names.push(b.text()?)
    }
  }
  let mut frames = vec![];
  while !b.0.is_empty() {
    frames.push(frame(&mut b, version, names)?)
  }
  Some((frames, more))
}
fn frame(b: &mut Input, version: u8, names: &[Arc<str>]) -> Option<Frame> {
  let scale = if version >= b'4' { 1 } else { TICK };
  let name = |b: &mut Input| {
    if version >= b'4' {
      names.get(b.count()?).cloned()
    } else {
      b.text()
    }
  };
  let at = i64::from_le_bytes(b.take()?);
  let [ticks, flags] = b.take()?;
  let longest = MINUTE / scale;
  if !(1..=longest).contains(&(ticks as i64)) || !(0..=LATEST * TICK / scale).contains(&at) {
    return None;
  }
  let mut f = Frame::new(at * scale);
  f.ticks = ticks * scale as u8;
  f.flags = flags;
  for v in &mut f.core {
    *v = b.number()?
  }
  if version >= b'2' {
    for v in &mut f.peaks {
      *v = b.number()?
    }
  } else {
    f.peaks = f.core;
    f.flags |= PARTIAL
  }
  let n = b.count()?;
  if n > 256 {
    return None;
  }
  for _ in 0..n {
    f.extra.push((name(b)?, b.number()?))
  }
  let n = b.count()?;
  if n > 512 {
    return None;
  }
  f.rows.reserve_exact(n);
  for _ in 0..n {
    let name = name(b)?;
    let key = (u32::from_le_bytes(b.take()?), i64::from_le_bytes(b.take()?));
    let (peak, duration) = if version >= b'3' {
      (Some(b.number()?), b.take::<1>()?[0])
    } else {
      (None, ticks)
    };
    if duration == 0 || duration > ticks {
      return None;
    }
    let mut values = [0.; FIELDS];
    for v in &mut values {
      *v = b.number()?
    }
    f.rows.push(Task {
      name,
      key,
      values,
      peak: peak.unwrap_or(values[0]),
      ticks: duration * scale as u8,
    })
  }
  Some(f)
}
/// Visit every reading, or only the summary of each block when `coarse`.
pub(super) fn scan(
  mut input: impl Read + Seek,
  coarse: bool,
  mut visit: impl FnMut(Frame),
) -> io::Result<bool> {
  let mut bad = false;
  let mut payload = Vec::new();
  let mut names = Vec::new();
  loop {
    let mut header = [0u8; 12];
    if input.read(&mut header[..1])? == 0 {
      break;
    }
    if input.read_exact(&mut header[1..]).is_err() {
      return Ok(true);
    }
    let n = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    let version = header[3];
    if &header[..3] != b"TPH" || n > MAX {
      return Ok(true);
    }
    if coarse && version == b'5' {
      input.seek_relative(n as i64)?;
      continue;
    }
    payload.resize(n, 0);
    if input.read_exact(&mut payload).is_err() {
      return Ok(true);
    }
    if !matches!(version, b'1'..=b'5')
      || checksum(&payload) != u32::from_le_bytes(header[8..].try_into().unwrap())
    {
      // Readings must not take the names of an earlier block.
      names.clear();
      bad = true;
      continue;
    }
    match decode(&payload, version, &mut names) {
      Some((frames, more)) if coarse || !more => frames.into_iter().for_each(&mut visit),
      Some(_) => {}
      None => bad = true,
    }
  }
  Ok(bad)
}
#[derive(Clone)]
pub struct Segment {
  pub hour: i64,
  pub watch: bool,
  path: PathBuf,
  size: u64,
}
pub struct Archive {
  pub config: Settings,
  pub files: Vec<Segment>,
  pub size: u64,
  active: [Option<PathBuf>; 2],
}
impl Archive {
  pub fn empty(config: Settings) -> Self {
    Self {
      config,
      files: vec![],
      size: 0,
      active: [None, None],
    }
  }
  pub fn open(config: Settings) -> io::Result<Self> {
    let mut a = Self {
      config,
      files: vec![],
      size: 0,
      active: [None, None],
    };
    let entries = match fs::read_dir(&a.config.root) {
      Ok(e) => e,
      Err(e) if e.kind() == ErrorKind::NotFound => return Ok(a),
      Err(e) => return Err(e),
    };
    for entry in entries {
      let entry = entry?;
      let path = entry.path();
      let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".tph"))
      else {
        continue;
      };
      let parts = name.split('-').collect::<Vec<_>>();
      let [kind, start, serial] = parts[..] else {
        continue;
      };
      if !matches!(kind, "system" | "watch")
        || serial.parse::<u64>().is_err()
        || !entry.file_type()?.is_file()
      {
        continue;
      }
      // File names give the hour in seconds.
      let Ok(hour) = start.parse::<i64>() else {
        continue;
      };
      if !(0..=LATEST).contains(&hour) || hour % 3600 != 0 {
        continue;
      }
      let hour = hour * TICK;
      let size = entry.metadata()?.len();
      a.size += size;
      a.files.push(Segment {
        hour,
        watch: kind == "watch",
        path,
        size,
      });
    }
    a.files
      .sort_by(|a, b| (a.hour, &a.path).cmp(&(b.hour, &b.path)));
    Ok(a)
  }
  fn remove(&mut self, i: usize) -> io::Result<()> {
    let f = &self.files[i];
    fs::remove_file(&f.path)?;
    for a in &mut self.active {
      if a.as_ref() == Some(&f.path) {
        *a = None
      }
    }
    self.size -= f.size;
    self.files.remove(i);
    Ok(())
  }
  pub fn clear(&mut self, watch_only: bool) -> io::Result<()> {
    for i in (0..self.files.len()).rev() {
      if !watch_only || self.files[i].watch {
        self.remove(i)?
      }
    }
    Ok(())
  }
  pub fn prune(&mut self, at: i64, bytes: u64, watch: bool) -> io::Result<()> {
    let days = self.config.days;
    for i in (0..self.files.len()).rev() {
      let f = &self.files[i];
      if f.hour + HOUR <= at - DAY * if f.watch { days.min(7) } else { days } {
        self.remove(i)?
      }
    }
    if watch {
      let mut total: u64 = self.files.iter().filter(|f| f.watch).map(|f| f.size).sum();
      while total + bytes > 32 * MIB {
        let Some(i) = self.files.iter().position(|f| f.watch) else {
          break;
        };
        total -= self.files[i].size;
        self.remove(i)?
      }
    }
    while self.size + bytes > self.config.quota && !self.files.is_empty() {
      self.remove(0)?
    }
    if self.size + bytes > self.config.quota {
      return Err(io::Error::from(ErrorKind::StorageFull));
    }
    Ok(())
  }
  /// Add readings from one hour.
  pub fn append(&mut self, frames: &[Frame], watch: bool) -> io::Result<()> {
    let at = frames[0].at;
    let bytes = packet(frames, if watch { 512 } else { self.config.limit })?;
    let n = bytes.len() as u64;
    self.prune(at, n, watch)?;
    let slot = watch as usize;
    let hour = at / HOUR * HOUR;
    let idx = self.files.iter().rposition(|v| {
      v.hour == hour && self.active[slot].as_ref() == Some(&v.path) && v.size + n <= 4 * MIB
    });
    let (mut file, i) = if let Some(i) = idx {
      (
        OpenOptions::new().append(true).open(&self.files[i].path)?,
        i,
      )
    } else {
      fs::create_dir_all(&self.config.root)?;
      let path = self.config.root.join(format!(
        "{}-{}-{}.tph",
        if watch { "watch" } else { "system" },
        hour / TICK,
        info::now()
      ));
      let file = File::create_new(&path)?;
      self.active[slot] = Some(path.clone());
      let i = self.files.partition_point(|v| v.hour <= hour);
      self.files.insert(
        i,
        Segment {
          hour,
          watch,
          path,
          size: 0,
        },
      );
      (file, i)
    };
    if let Err(err) = file.write_all(&bytes) {
      self.active[slot] = None;
      let _ = file.set_len(self.files[i].size);
      return Err(err);
    }
    self.files[i].size += n;
    self.size += n;
    Ok(())
  }
  /// When the last saved reading was taken.
  pub fn latest(&self, watch: bool) -> Option<i64> {
    let hour = self.files.iter().rfind(|f| f.watch == watch)?.hour;
    let mut last = None;
    self.read(hour, hour + HOUR - 1, watch, true, |f| {
      last = last.max(Some(f.at))
    });
    last
  }
  pub fn read(
    &self,
    start: i64,
    end: i64,
    watch: bool,
    coarse: bool,
    mut visit: impl FnMut(Frame),
  ) -> bool {
    let mut bad = false;
    for f in &self.files {
      if f.watch != watch || f.hour > end || f.hour + HOUR <= start {
        continue;
      }
      let Ok(file) = File::open(&f.path) else {
        bad = true;
        continue;
      };
      bad |= scan(BufReader::with_capacity(65536, file), coarse, |frame| {
        if frame.at >= start && frame.at <= end {
          visit(frame)
        }
      })
      .unwrap_or(true)
    }
    bad
  }
  pub fn compact(&mut self, now: i64) -> io::Result<()> {
    let cutoff = now - DAY * self.config.precision;
    let Some(seg) = self
      .files
      .iter()
      .find(|s| {
        !s.watch
          && s.hour + HOUR <= cutoff
          && s.size > 0
          && !s
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .rsplit('-')
            .next()
            .is_some_and(|n| n.starts_with('0'))
      })
      .cloned()
    else {
      return Ok(());
    };
    let path = seg.path.with_extension("compacting");
    if path.exists() {
      return Ok(());
    }
    let mut batch = Vec::new();
    let mut out = Vec::new();
    let bad = scan(BufReader::new(File::open(&seg.path)?), true, |f| {
      if !batch.is_empty()
        && (batch.len() as i64 >= MINUTE
          || batch
            .first()
            .is_some_and(|b: &Frame| f.at / MINUTE != b.at / MINUTE)
          || f.flags & GAP != 0)
      {
        out.push(combine(&batch, self.config.limit));
        batch.clear()
      }
      batch.push(f)
    })?;
    if bad {
      return Ok(());
    }
    if !batch.is_empty() {
      out.push(combine(&batch, self.config.limit))
    }
    let mut bytes = Vec::new();
    for f in out {
      bytes.extend(packet(&[f], 0)?)
    }
    if self.size + bytes.len() as u64 > self.config.quota {
      return Ok(());
    }
    let mut file = File::create_new(&path)?;
    if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
      drop(file);
      let _ = fs::remove_file(path);
      return Err(e);
    }
    drop(file);
    fs::rename(&path, &seg.path)?;
    let dest = seg.path.with_file_name(format!(
      "system-{}-0{}.tph",
      seg.hour / TICK,
      seg
        .path
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .rsplit('-')
        .next()
        .unwrap()
    ));
    fs::rename(&seg.path, dest)?;
    *self = Self::open(self.config.clone())?;
    Ok(())
  }
}
