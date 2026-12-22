use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

pub const MIB: u64 = 1 << 20;
const MAX: usize = 256 * 1024;
const HOUR: i64 = 3600;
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
fn checksum(bytes: &[u8]) -> u32 {
  bytes
    .iter()
    .fold(2166136261u32, |v, &b| (v ^ b as u32).wrapping_mul(16777619))
}
fn write_str(b: &mut Vec<u8>, s: &str) {
  let s = &s[..s.floor_char_boundary(1024)];
  b.extend((s.len() as u16).to_le_bytes());
  b.extend(s.as_bytes());
}
pub(super) fn packet(f: &Frame) -> io::Result<Vec<u8>> {
  let mut b = Vec::with_capacity(4096);
  b.extend(*b"TPH3");
  b.extend([0; 8]);
  b.extend(f.at.to_le_bytes());
  b.push(f.seconds);
  b.push(f.flags);
  for v in f.core.iter().chain(&f.peaks) {
    b.extend(v.to_le_bytes())
  }
  b.extend((f.extra.len() as u16).to_le_bytes());
  for (name, v) in &f.extra {
    write_str(&mut b, name);
    b.extend(v.to_le_bytes())
  }
  b.extend((f.rows.len() as u16).to_le_bytes());
  for r in &f.rows {
    write_str(&mut b, &r.name);
    b.extend(r.key.0.to_le_bytes());
    b.extend(r.key.1.to_le_bytes());
    b.extend(r.peak.to_le_bytes());
    b.push(r.seconds);
    for v in r.values {
      b.extend(v.to_le_bytes())
    }
  }
  let n = b.len() - 12;
  if n > MAX {
    return Err(io::Error::from(ErrorKind::InvalidData));
  }
  let hash = checksum(&b[12..]);
  b[4..8].copy_from_slice(&(n as u32).to_le_bytes());
  b[8..12].copy_from_slice(&hash.to_le_bytes());
  Ok(b)
}
struct Input<'a>(&'a [u8]);
impl Input<'_> {
  fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
    self.0.split_off(..N)?.try_into().ok()
  }
  fn count(&mut self) -> Option<usize> {
    Some(u16::from_le_bytes(self.take()?) as usize)
  }
  fn text(&mut self) -> Option<String> {
    let n = self.count()?;
    if n > 1024 {
      return None;
    }
    Some(
      std::str::from_utf8(self.0.split_off(..n)?)
        .ok()?
        .to_string(),
    )
  }
  fn number(&mut self) -> Option<f32> {
    Some(f32::from_le_bytes(self.take()?))
  }
}
pub(super) fn decode(data: &[u8], version: u8) -> Option<Frame> {
  let mut b = Input(data);
  let at = i64::from_le_bytes(b.take()?);
  let [seconds, flags] = b.take()?;
  if !(1..=60).contains(&seconds) || !(0..=32_503_680_000).contains(&at) {
    return None;
  }
  let mut f = Frame::new(at);
  f.seconds = seconds;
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
    f.extra.push((b.text()?, b.number()?))
  }
  let n = b.count()?;
  if n > 512 {
    return None;
  }
  for _ in 0..n {
    let name = b.text()?;
    let key = (u32::from_le_bytes(b.take()?), i64::from_le_bytes(b.take()?));
    let peak = if version == b'3' {
      Some(b.number()?)
    } else {
      None
    };
    let duration = if version == b'3' {
      b.take::<1>()?[0]
    } else {
      seconds
    };
    if duration == 0 || duration > seconds {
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
      seconds: duration,
    })
  }
  b.0.is_empty().then_some(f)
}
pub(super) fn scan(mut input: impl Read, mut visit: impl FnMut(Frame)) -> io::Result<bool> {
  let mut bad = false;
  let mut payload = Vec::new();
  loop {
    let mut header = [0u8; 12];
    if input.read(&mut header[..1])? == 0 {
      break;
    }
    if input.read_exact(&mut header[1..]).is_err() {
      return Ok(true);
    }
    let n = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    if &header[..3] != b"TPH" || n > MAX {
      return Ok(true);
    }
    payload.resize(n, 0);
    if input.read_exact(&mut payload).is_err() {
      return Ok(true);
    }
    if !matches!(header[3], b'1' | b'2' | b'3')
      || checksum(&payload) != u32::from_le_bytes(header[8..].try_into().unwrap())
    {
      bad = true;
      continue;
    }
    if let Some(f) = decode(&payload, header[3]) {
      visit(f)
    } else {
      bad = true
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
      let Ok(hour) = start.parse::<i64>() else {
        continue;
      };
      if !(0..=32_503_680_000).contains(&hour) || hour % HOUR != 0 {
        continue;
      }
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
      if f.hour + HOUR <= at - 86400 * if f.watch { days.min(7) } else { days } {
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
  pub fn append(&mut self, f: &Frame, watch: bool) -> io::Result<()> {
    let bytes = packet(f)?;
    let n = bytes.len() as u64;
    self.prune(f.at, n, watch)?;
    let slot = watch as usize;
    let hour = f.at / HOUR * HOUR;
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
        "{}-{hour}-{}.tph",
        if watch { "watch" } else { "system" },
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
  pub fn read(&self, start: i64, end: i64, watch: bool, mut visit: impl FnMut(Frame)) -> bool {
    let mut bad = false;
    for f in &self.files {
      if f.watch != watch || f.hour > end || f.hour + HOUR <= start {
        continue;
      }
      let Ok(file) = File::open(&f.path) else {
        bad = true;
        continue;
      };
      bad |= scan(BufReader::with_capacity(65536, file), |frame| {
        if frame.at >= start && frame.at <= end {
          visit(frame)
        }
      })
      .unwrap_or(true)
    }
    bad
  }
  pub fn compact(&mut self, now: i64) -> io::Result<()> {
    let cutoff = now - 86400 * self.config.precision;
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
    let bad = scan(BufReader::new(File::open(&seg.path)?), |f| {
      if !batch.is_empty()
        && (batch.len() >= 60
          || batch
            .first()
            .is_some_and(|b: &Frame| f.at / 60 != b.at / 60)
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
      bytes.extend(packet(&f)?)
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
      seg.hour,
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
