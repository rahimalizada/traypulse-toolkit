//! Native Performance page, and the thread that records for it.
use super::*;
use std::{
  collections::{BTreeMap, HashMap, HashSet},
  path::PathBuf,
  sync::mpsc::{channel, RecvTimeoutError, Sender},
  time::{Duration, Instant},
};
use windows_sys::Win32::System::{Performance::*, ProcessStatus::*, SystemInformation::*};
mod hardware;
pub mod machines;

pub const RAIL: i32 = 251;
pub const DEVICE: i32 = 74;
pub const START: i32 = STRIP;
pub const PLOT: i32 = 118;
/// Height of the large chart, and of one reading under it.
pub const MAIN: i32 = 200;
pub const FIGURE: i32 = 58;
/// How the ids of other computers begin.
const MACHINE: &str = "machine:";
pub const TABS: [(i32, &str); 2] = [(78, "Overview"), (66, "Details")];
/// A chart on screen, for hit tests.
pub struct Plot {
  pub area: [i32; 4],
  /// The chart with its title and value.
  pub card: [i32; 4],
  pub device: usize,
}
/// How many readings of a device are shown large. A processor's others are per core.
/// None when the device has groups: they hold its readings.
pub fn figures(d: &Reading) -> usize {
  if !d.groups.is_empty() {
    return 1;
  }
  d.charts.len().min(9)
}
/// The hardware facts, one per line. None when the device has groups.
pub fn facts(d: &Reading) -> impl Iterator<Item = &str> {
  let lines = d.details.iter().filter(|_| d.groups.is_empty());
  let parts = lines.flat_map(|s| s.split("    "));
  parts.map(str::trim).filter(|s| !s.is_empty())
}
pub const CPU: u32 = 0x0e8abf;
pub const MEMORY: u32 = 0x6c52e3;
pub const DISK: u32 = 0xc27a05;
pub const NETWORK: u32 = 0x1f9d55;
pub const GPU: u32 = 0xd6336c;
pub const EFFICIENCY: u32 = 0x3b67d6;
pub const LOW_POWER: u32 = 0xa63fbf;

/// Facts under one heading.
pub struct Group {
  pub name: &'static str,
  pub rows: Vec<Fact>,
}
pub struct Fact {
  pub name: &'static str,
  pub value: String,
  /// The color of the charts it is about.
  pub color: Option<u32>,
}
fn fact(name: &'static str, value: String) -> Fact {
  Fact {
    name,
    value,
    color: None,
  }
}
/// Height of a fact, and of a group's heading.
pub const FACT: i32 = 24;
pub const HEADING: i32 = 32;
/// How many groups fit side by side, and the height of a row of them.
pub fn grouping(d: &Reading, w: i32) -> (usize, i32) {
  let most = d.groups.iter().map(|g| g.rows.len()).max().unwrap_or(0);
  let columns = (w / 210).clamp(1, d.groups.len().max(1) as i32);
  (columns as usize, HEADING + most as i32 * FACT + 16)
}

pub struct Reading {
  pub id: String,
  pub name: String,
  pub color: u32,
  pub charts: Vec<Chart>,
  pub details: Vec<String>,
  /// Shown instead of the details.
  pub groups: Vec<Group>,
  /// When it was read, if not with the frame.
  at: Option<Instant>,
}
pub struct Chart {
  pub name: String,
  pub value: Option<f64>,
  pub unit: &'static str,
  pub color: u32,
  /// The most it can be, where that is known.
  pub max: Option<f64>,
}
impl Chart {
  pub fn format(&self, v: Option<f64>) -> String {
    let Some(n) = v else { return "—".into() };
    match self.unit {
      "bytes" => bytes(n),
      "B/s" => metric(if self.color == NETWORK { 3 } else { 2 }, Some(n)),
      "%" => format!("{n:.0}%"),
      "MHz" => format!("{:.2} GHz", n / 1000.),
      "°C" => format!("{n:.0} °C"),
      unit => format!("{n:.1} {unit}"),
    }
  }
}
impl Reading {
  fn new(id: &str, name: &str, color: u32) -> Self {
    Self {
      id: id.into(),
      name: name.into(),
      color,
      charts: vec![],
      details: vec![],
      groups: vec![],
      at: None,
    }
  }
  /// Another computer, not a device of this PC.
  pub fn machine(&self) -> bool {
    self.id.starts_with(MACHINE)
  }
  /// How many charts come before those of the cores. None without cores.
  fn cores(&self) -> Option<usize> {
    (self.id == "cpu" || self.machine()).then_some(3)
  }
  /// The large charts on Overview, and the height of each.
  pub fn large(&self) -> (usize, i32) {
    if self.machine() {
      (2, 130)
    } else {
      (1, MAIN)
    }
  }
  /// From the top of one large chart to the next.
  pub const LARGE: i32 = 32;
  /// Where the readings and facts under the large charts begin.
  pub fn below(&self) -> i32 {
    let (count, height) = self.large();
    count as i32 * (height + Self::LARGE) - Self::LARGE + 82
  }
  fn add(&mut self, name: &str, value: Option<f64>, unit: &'static str) {
    self.charts.push(Chart {
      name: name.into(),
      value: value.filter(|v| v.is_finite()),
      unit,
      color: self.color,
      max: None,
    });
  }
  pub fn summary(&self) -> String {
    let count = if self.machine() { 3 } else { 2 };
    self
      .charts
      .iter()
      .take(count)
      .filter(|c| !self.machine() || c.value.is_some())
      .map(|c| c.format(c.value))
      .collect::<Vec<_>>()
      .join("   ")
  }
}

pub struct Frame {
  at: Instant,
  pub(super) devices: Vec<Reading>,
}
pub struct Sampler {
  query: isize,
  counters: HashMap<&'static str, isize>,
  buf: Vec<u64>,
  hardware: hardware::Hardware,
  previous: Vec<(i64, i64, i64)>,
}
impl Drop for Sampler {
  fn drop(&mut self) {
    if self.query != 0 {
      unsafe {
        PdhCloseQuery(self.query);
      }
    }
  }
}
type Values = BTreeMap<String, f64>;
/// Windows gives each core's base speed, and how fast it runs as a share of that.
/// A parked core runs at 0% and has no speed.
fn speeds(base: Values, share: &Values) -> Values {
  let cores = base.into_iter().filter(|(k, _)| !k.contains("_Total"));
  cores
    .filter_map(|(k, mhz)| {
      let share = share.get(&k).filter(|&&s| s > 0.)?;
      Some((k, mhz * share / 100.))
    })
    .collect()
}
impl Sampler {
  pub fn new() -> Self {
    Self::with_metrics(0)
  }
  pub(super) fn with_metrics(mask: u16) -> Self {
    let mut s = Self {
      query: 0,
      counters: HashMap::new(),
      buf: vec![],
      hardware: if mask == 0 {
        hardware::Hardware::new()
      } else {
        Default::default()
      },
      previous: vec![],
    };
    // Windows' counters now and then reject a reading, which leaves a hole in the chart.
    // The direct one in cpu() never does, but covers at most 64 processors.
    let direct = (1..=64).contains(&s.hardware.classes.len());
    unsafe {
      if PdhOpenQueryW(null(), 0, &mut s.query) == 0 {
        for (object, fields) in [
          (
            "Processor Information(*)",
            &[
              "% Processor Time",
              "% Privileged Time",
              "Processor Frequency",
              "% Processor Performance",
            ][..],
          ),
          (
            "Processor Information(_Total)",
            &["% C1 Time", "% C2 Time", "% C3 Time"][..],
          ),
          (
            "PhysicalDisk(*)",
            &[
              "Disk Read Bytes/sec",
              "Disk Write Bytes/sec",
              "% Idle Time",
              "Avg. Disk sec/Transfer",
              "Disk Transfers/sec",
            ][..],
          ),
          (
            "LogicalDisk(*)",
            &[
              "Disk Read Bytes/sec",
              "Disk Write Bytes/sec",
              "Avg. Disk sec/Transfer",
              "Free Megabytes",
            ][..],
          ),
          ("GPU Engine(*)", &["Utilization Percentage"][..]),
          (
            "GPU Adapter Memory(*)",
            &["Dedicated Usage", "Shared Usage"][..],
          ),
          (
            "Memory",
            &[
              "Standby Cache Core Bytes",
              "Standby Cache Normal Priority Bytes",
              "Standby Cache Reserve Bytes",
              "Compressed Page Size",
              "Modified Page List Bytes",
            ][..],
          ),
        ] {
          for field in fields {
            if direct && matches!(*field, "% Processor Time" | "% Privileged Time") {
              continue;
            }
            if mask != 0 {
              let metric = match (object, *field) {
                ("GPU Engine(*)", _) => 2,
                ("PhysicalDisk(*)", "% Idle Time") => 3,
                ("Processor Information(*)", "Processor Frequency" | "% Processor Performance") => {
                  5
                }
                ("PhysicalDisk(*)", "Disk Read Bytes/sec") => 6,
                ("PhysicalDisk(*)", "Disk Write Bytes/sec") => 7,
                ("GPU Adapter Memory(*)", "Dedicated Usage") => 10,
                _ => continue,
              };
              // Drive temperature needs a counter to learn which drives there are.
              let heat = metric == 3 && mask & (1 << 12) != 0;
              if mask & (1 << metric) == 0 && !heat {
                continue;
              }
            }
            let path = format!("\\{object}\\{field}");
            let mut h = 0;
            if PdhAddEnglishCounterW(s.query, info::wide(&path).as_ptr(), 0, &mut h) == 0 {
              // Logical and physical disks use the same field names.
              let key = match (object, *field) {
                ("LogicalDisk(*)", "Disk Read Bytes/sec") => "Volume read",
                ("LogicalDisk(*)", "Disk Write Bytes/sec") => "Volume write",
                ("LogicalDisk(*)", "Avg. Disk sec/Transfer") => "Volume latency",
                _ => *field,
              };
              s.counters.insert(key, h);
            }
          }
        }
      }
    }
    s
  }
  fn values(&mut self, key: &str) -> Values {
    self
      .counters
      .get(key)
      .and_then(|&h| sample::instances(h, &mut self.buf, false))
      .unwrap_or_default()
      .into_iter()
      .filter(|(_, n)| n.is_finite())
      .collect()
  }
  fn single(&self, name: &str) -> Option<f64> {
    unsafe {
      let mut value: PDH_FMT_COUNTERVALUE = zeroed();
      (PdhGetFormattedCounterValue(
        *self.counters.get(name)?,
        PDH_FMT_DOUBLE,
        null_mut(),
        &mut value,
      ) == 0
        && value.CStatus <= 1)
        .then_some(value.Anonymous.doubleValue)
    }
  }
  fn memory(&mut self) -> Reading {
    let mut d = Reading::new("memory", "Memory", MEMORY);
    unsafe {
      let mut p: PERFORMANCE_INFORMATION = zeroed();
      if K32GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32) != 0
        && p.PhysicalTotal > 0
      {
        let size = |n: usize| Some(n as f64 * p.PageSize as f64);
        let used = p.PhysicalTotal.saturating_sub(p.PhysicalAvailable);
        d.add("In use", size(used), "bytes");
        d.charts[0].max = size(p.PhysicalTotal);
        d.add(
          "Utilization",
          Some(100. * used as f64 / p.PhysicalTotal as f64),
          "%",
        );
        d.add("Available", size(p.PhysicalAvailable), "bytes");
        d.add("Committed", size(p.CommitTotal), "bytes");
        d.add("Cached", size(p.SystemCache), "bytes");
        d.add("Paged pool", size(p.KernelPaged), "bytes");
        d.add("Non-paged pool", size(p.KernelNonpaged), "bytes");
        d.details.push(format!(
          "Usable {}     Commit limit {}     Peak commit {}",
          metric(1, size(p.PhysicalTotal)),
          metric(1, size(p.CommitLimit)),
          metric(1, size(p.CommitPeak))
        ));
      }
      let single = |name: &str| self.single(name);
      d.add(
        "Standby",
        [
          "Standby Cache Core Bytes",
          "Standby Cache Normal Priority Bytes",
          "Standby Cache Reserve Bytes",
        ]
        .into_iter()
        .map(single)
        .sum(),
        "bytes",
      );
      d.add("Modified", single("Modified Page List Bytes"), "bytes");
      d.add("Compressed", single("Compressed Page Size"), "bytes");
    }
    d.details.extend(self.hardware.modules.iter().cloned());
    d
  }
  fn cpu(&mut self) -> Reading {
    let mut d = Reading::new("cpu", "CPU", CPU);
    let mut load = self.values("% Processor Time");
    let kernel = self.values("% Privileged Time");
    let freq = speeds(
      self.values("Processor Frequency"),
      &self.values("% Processor Performance"),
    );
    let average = |values: &Values| {
      let mut total = 0.;
      let mut count = 0;
      for (key, v) in values {
        if !key.contains("_Total") {
          total += v;
          count += 1;
        }
      }
      (count > 0).then(|| total / count as f64)
    };
    let mut privileged = kernel;
    if load.is_empty() && self.hardware.classes.len() <= 64 {
      use windows_sys::{
        Wdk::System::SystemInformation::{
          NtQuerySystemInformation, SystemProcessorPerformanceInformation,
        },
        Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
      };
      let mut cores: [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION; 64] = unsafe { zeroed() };
      let mut len = 0;
      if unsafe {
        NtQuerySystemInformation(
          SystemProcessorPerformanceInformation,
          cores.as_mut_ptr().cast(),
          size_of_val(&cores) as u32,
          &mut len,
        )
      } == 0
      {
        let n = len as usize / size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>();
        self.previous.resize(n, (0, 0, 0));
        for (i, c) in cores.iter().take(n).enumerate() {
          let curr = (c.IdleTime, c.KernelTime, c.UserTime);
          let (idle, k, u) = std::mem::replace(&mut self.previous[i], curr);
          let total = curr.1 - k + curr.2 - u;
          if k > 0 {
            // A sleeping core may count no time at all: that is 0%.
            let pct = |ticks: i64| (100. * ticks as f64 / total.max(1) as f64).clamp(0., 100.);
            load.insert(format!("0,{i}"), pct(total - curr.0 + idle));
            privileged.insert(format!("0,{i}"), pct(curr.1 - k - curr.0 + idle));
          }
        }
      }
    } else {
      self.previous.clear();
    }
    d.add(
      "Utilization",
      load.remove("_Total").or_else(|| average(&load)),
      "%",
    );
    d.add("Speed", average(&freq), "MHz");
    d.add(
      "Kernel",
      privileged
        .get("_Total")
        .copied()
        .or_else(|| average(&privileged)),
      "%",
    );
    d.details.push(self.hardware.cpu.clone());
    let mut cores = BTreeMap::new();
    for name in self
      .hardware
      .classes
      .keys()
      .chain(load.keys())
      .chain(freq.keys())
    {
      if let Some((g, n)) = name
        .split_once(',')
        .and_then(|(g, n)| Some((g.parse::<u16>().ok()?, n.parse::<u16>().ok()?)))
      {
        cores.insert((g, n), name);
      }
    }
    for (i, name) in cores.values().enumerate() {
      let class = self.hardware.classes.get(*name).copied().unwrap_or("CPU");
      d.add(&format!("{class} {i}"), load.get(*name).copied(), "%");
      if class == "E" {
        d.charts.last_mut().unwrap().color = if self.hardware.low_power.contains(*name) {
          LOW_POWER
        } else {
          EFFICIENCY
        };
      }
    }
    let shown = |c: &Chart| c.format(c.value);
    let mut speed = vec![fact("Average", shown(&d.charts[1]))];
    let mut activity = vec![fact("Kernel", shown(&d.charts[2]))];
    for (class, name, color) in [("P", "P-cores", CPU), ("E", "E-cores", EFFICIENCY)] {
      let classes = &self.hardware.classes;
      let speeds = freq.iter().filter(|(k, _)| classes.get(*k) == Some(&class));
      let (n, sum) = speeds.fold((0, 0.), |(n, sum), (_, v)| (n + 1, sum + v));
      if n > 0 {
        speed.push(Fact {
          color: Some(color),
          ..fact(name, format!("{:.2} GHz", sum / n as f64 / 1000.))
        });
      }
    }
    for (name, counter) in [
      ("Idle C1", "% C1 Time"),
      ("Idle C2", "% C2 Time"),
      ("Idle C3", "% C3 Time"),
    ] {
      if let Some(n) = self.single(counter) {
        activity.push(fact(name, format!("{n:.0}%")));
      }
    }
    let fixed = self.hardware.facts.iter();
    let fixed = fixed.map(|(name, value)| fact(name, value.clone()));
    d.groups = [
      ("Speed", speed),
      ("Activity", activity),
      ("Processor", fixed.collect()),
    ]
    .map(|(name, rows)| Group { name, rows })
    .into();
    d
  }
  fn disks(&mut self, physical: bool, details: bool, devices: &mut Vec<Reading>) {
    let (read, write, latency) = if physical {
      (
        "Disk Read Bytes/sec",
        "Disk Write Bytes/sec",
        "Avg. Disk sec/Transfer",
      )
    } else {
      ("Volume read", "Volume write", "Volume latency")
    };
    let r = self.values(read);
    let w = self.values(write);
    let delay = self.values(latency);
    let idle = if physical {
      self.values("% Idle Time")
    } else {
      self.values("Free Megabytes")
    };
    let ops = if physical {
      self.values("Disk Transfers/sec")
    } else {
      Values::new()
    };
    let mut names = r
      .keys()
      .chain(w.keys())
      .chain(idle.keys())
      .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    for name in names {
      if name == "_Total" {
        continue;
      }
      let label = format!("{} {name}", if physical { "Disk" } else { "Volume" });
      let mut d = Reading::new(&label, &label, DISK);
      let get = |m: &Values| m.get(name).copied();
      let mut heat = None;
      d.add(
        "Throughput",
        get(&r).zip(get(&w)).map(|(a, b)| a + b),
        "B/s",
      );
      if physical {
        d.add(
          "Active time",
          get(&idle).map(|v| (100. - v).clamp(0., 100.)),
          "%",
        );
        d.add("Transfers", get(&ops), "IOPS");
        if let Some(index) = name
          .split_whitespace()
          .next()
          .and_then(|v| v.parse::<u32>().ok())
        {
          if details {
            let (lines, value) = self.hardware.disk(index);
            d.details.extend(lines);
            heat = value;
          }
        }
      } else {
        d.add("Free", get(&idle).map(|v| v * 1048576.), "bytes");
      }
      d.add("Read", get(&r), "B/s");
      d.add("Write", get(&w), "B/s");
      d.add("Response time", get(&delay).map(|v| v * 1000.), "ms");
      if heat.is_some() {
        d.add("Temperature", heat, "°C");
      }
      devices.push(d);
    }
  }
  fn graphics(&mut self, devices: &mut Vec<Reading>) {
    let dedicated = self.values("Dedicated Usage");
    let shared = self.values("Shared Usage");
    let mut adapters = BTreeMap::<String, Values>::new();
    for id in dedicated.keys().chain(shared.keys()) {
      adapters.entry(id.clone()).or_default();
    }
    for (name, value) in self.values("Utilization Percentage") {
      let Some((_, id)) = name.split_once("_luid_") else {
        continue;
      };
      let Some((id, engine)) = id.split_once("_eng_") else {
        continue;
      };
      *adapters
        .entry(format!("luid_{id}"))
        .or_default()
        .entry(engine.replace("_engtype_", " · "))
        .or_default() += value;
    }
    let mut counts = [0, 0];
    for (id, engines) in adapters {
      let luid = id.split("_phys_").next().unwrap_or(&id).to_lowercase();
      let adapter = self.hardware.adapters.get(&luid);
      let kind = if adapter.is_some_and(|(name, _)| {
        name.contains("NPU") || name.contains("AI Boost") || name.contains("Neural")
      }) || engines
        .keys()
        .any(|e| e.contains("NPU") || e.contains("Neural") || e.contains("ComputeAccelerator"))
      {
        "NPU"
      } else {
        "GPU"
      };
      let index = &mut counts[usize::from(kind == "NPU")];
      let mut d = Reading::new(&id, &format!("{kind} {index}"), GPU);
      *index += 1;
      d.add(
        "Busiest engine",
        engines
          .values()
          .copied()
          .reduce(f64::max)
          .map(|n| n.min(100.)),
        "%",
      );
      d.add("Dedicated", dedicated.get(&id).copied(), "bytes");
      d.add("Shared", shared.get(&id).copied(), "bytes");
      let mut entries = engines.into_iter().collect::<Vec<_>>();
      entries.sort_by_key(|(name, _)| {
        name
          .split_whitespace()
          .next()
          .and_then(|s| s.parse::<usize>().ok())
          .unwrap_or(usize::MAX)
      });
      for (name, v) in entries {
        let label = if let Some(n) = name.strip_suffix(" · ") {
          format!("Engine {n}")
        } else {
          name
        };
        d.add(&label, Some(v.min(100.)), "%");
      }
      if let Some((name, driver)) = adapter {
        d.details.push(name.clone());
        d.details.extend(driver.iter().cloned());
      } else {
        d.details.push("Adapter name unavailable".into());
      }
      d.details
        .push("Clocks, temperature, power and fan speed require supported drivers".into());
      devices.push(d);
    }
  }
  pub(super) fn compact(&mut self, mask: u16) -> Frame {
    if self.query != 0 {
      unsafe {
        PdhCollectQueryData(self.query);
      }
    }
    let at = Instant::now();
    let mut devices = Vec::new();
    let has = |i: u16| mask & (1 << i) != 0;
    if has(5) {
      devices.push(self.cpu())
    }
    if has(3) || has(6) || has(7) || has(12) {
      self.disks(true, has(12), &mut devices)
    }
    if has(8) || has(9) {
      self.hardware.network(at, &mut devices)
    }
    if has(2) || has(10) {
      self.graphics(&mut devices)
    }
    if has(4) || has(11) {
      self.hardware.battery(&mut devices)
    }
    Frame { at, devices }
  }
  pub fn read(&mut self) -> Frame {
    if self.query != 0 {
      unsafe {
        PdhCollectQueryData(self.query);
      }
    }
    let at = Instant::now();
    let mut devices = vec![self.cpu(), self.memory()];
    self.disks(true, true, &mut devices);
    self.hardware.network(at, &mut devices);
    self.graphics(&mut devices);
    self.hardware.battery(&mut devices);
    self.disks(false, true, &mut devices);
    Frame { at, devices }
  }
}

enum Command {
  Run(Option<u32>),
  Once,
  Machines,
}
/// Reads the devices on its own thread, so the charts go on while another tab is open.
pub struct Recorder {
  commands: Sender<Command>,
  frames: Receiver<Frame>,
  pace: Option<u32>,
}
impl Recorder {
  /// Waits for `run`. Posts FRAME to the window after each reading.
  pub fn start(hwnd: HWND) -> Self {
    let (commands, orders) = channel();
    let (results, frames) = channel();
    let target = hwnd as usize;
    std::thread::spawn(move || {
      let mut sampler = None;
      let mut others = vec![];
      machines::follow(&mut others, machines::saved());
      let mut pace = None;
      let mut next = Instant::now();
      loop {
        let order = if pace.is_some() {
          orders.recv_timeout(next.saturating_duration_since(Instant::now()))
        } else {
          orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match order {
          Ok(Command::Run(new)) => {
            pace = new.map(|ms| Duration::from_millis(u64::from(ms)));
            next = Instant::now();
            continue;
          }
          Ok(Command::Machines) => {
            machines::follow(&mut others, machines::saved());
            continue;
          }
          Err(RecvTimeoutError::Disconnected) => return,
          Ok(Command::Once) | Err(RecvTimeoutError::Timeout) => {}
        }
        next = Instant::now() + pace.unwrap_or_default();
        // Preferences are per thread, and some texts are made here.
        settings::initialize();
        let mut frame = sampler.get_or_insert_with(Sampler::new).read();
        let at = frame.at;
        let others = others.iter_mut().map(|m| m.read(at));
        frame.devices.splice(0..0, others);
        if results.send(frame).is_err() {
          return;
        }
        unsafe {
          PostMessageW(target as HWND, FRAME, 0, 0);
        }
      }
    });
    Self {
      commands,
      frames,
      pace: None,
    }
  }
  /// Reads every `pace` milliseconds, or stops.
  pub fn run(&mut self, pace: Option<u32>) {
    if self.pace != pace {
      self.pace = pace;
      let _ = self.commands.send(Command::Run(pace));
    }
  }
  pub fn once(&self) {
    let _ = self.commands.send(Command::Once);
  }
  /// Follows the saved list of machines after a change.
  pub fn machines(&self) {
    let _ = self.commands.send(Command::Machines);
  }
  pub fn next(&self) -> Option<Frame> {
    self.frames.try_recv().ok()
  }
}

#[derive(Default)]
pub struct Page {
  pub devices: Vec<Reading>,
  pub selected: usize,
  pub first: usize,
  pub offset: usize,
  pub seconds: usize,
  /// The All devices entry is open, not a single device.
  pub combined: bool,
  /// With `combined`: the Machines entry instead, this PC beside the others.
  pub fleet: bool,
  pub auto: bool,
  /// Draws the processor's kernel time as a second, dashed curve.
  pub kernel: bool,
  pub filter: usize,
  /// Names of the devices that open on Details instead of Overview. Not ids: a GPU's
  /// changes when Windows restarts.
  detailed: HashSet<String>,
  /// Left edge of the view tabs, or 0 while there are none.
  pub tabs: std::cell::Cell<i32>,
  pub plots: RefCell<Vec<Plot>>,
  /// The chart and the sample under the pointer.
  pub hover: Option<(usize, usize)>,
  pub traces: HashMap<String, VecDeque<(Instant, Vec<f32>)>>,
  pub search: String,
  hidden: HashSet<String>,
  order: Vec<String>,
  /// The entry to open once its device is there, and for how many readings to wait.
  wanted: Option<(String, usize)>,
}
pub const PERIODS: [u64; 3] = [60, 120, 300];
pub const FILTERS: [&str; 3] = ["All cores", "P-cores", "E-cores"];

/// The names of the first entries in a saved place. No device has them.
const HEADS: [&str; 2] = ["*All devices", "*Machines"];
/// The line for the kernel time option in the saved view. No device has this name.
const KERNEL: &str = "*Kernel time";

fn views_path() -> Option<PathBuf> {
  Some(
    PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
      .join("TrayPulse Toolkit")
      .join("performance-details.txt"),
  )
}

impl Page {
  /// A page that opens each device as it was last left.
  pub fn new() -> Self {
    let text = views_path().and_then(|f| std::fs::read_to_string(f).ok());
    Self::with_views(&text.unwrap_or_default())
  }
  /// Opens at an entry that `place` named.
  pub fn at(mut self, name: &str) -> Self {
    self.wanted = (!name.is_empty()).then(|| (name.into(), 10));
    self
  }
  /// The open entry, by a name that lasts: a GPU's id changes when Windows restarts.
  /// None while there is nothing to come back to.
  pub fn place(&self) -> Option<&str> {
    if self.wanted.is_some() || !self.search.is_empty() {
      return None;
    }
    if self.combined {
      return Some(HEADS[usize::from(self.fleet)]);
    }
    self.selected_device().map(|d| d.name.as_str())
  }
  /// Opens the wanted entry if it is there.
  fn arrive(&mut self, l: Layout) {
    let Some((name, tries)) = self.wanted.take() else {
      return;
    };
    let head = HEADS.iter().position(|&h| h == name);
    if let Some(entry) = head.filter(|&n| n < self.heads()) {
      self.open(entry);
    } else if let Some(i) = self.devices.iter().position(|d| d.name == name) {
      self.select(i);
    } else {
      self.wanted = (tries > 1).then(|| (name, tries - 1));
      return;
    }
    self.reveal(l);
  }
  fn with_views(text: &str) -> Self {
    let mut detailed: HashSet<_> = text.lines().map(String::from).collect();
    Self {
      kernel: detailed.remove(KERNEL),
      detailed,
      ..Default::default()
    }
  }
  /// The devices that open on Details, one on each line, and the kernel time option.
  fn views(&self) -> String {
    let mut names: Vec<_> = self.detailed.iter().map(String::as_str).collect();
    names.extend(self.kernel.then_some(KERNEL));
    names.sort_unstable();
    names.join("\n")
  }
  fn save(&self) {
    if let Some(file) = views_path() {
      if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
      }
      let _ = std::fs::write(file, self.views());
    }
  }
  pub fn refresh(&mut self, frame: Frame, l: Layout) {
    let id = self.devices.get(self.selected).map(|d| d.id.clone());
    let mut devices = frame.devices;
    self
      .traces
      .retain(|id, _| devices.iter().any(|d| d.id == *id));
    for d in &devices {
      let trace = self.traces.entry(d.id.clone()).or_default();
      if self
        .devices
        .iter()
        .find(|old| old.id == d.id)
        .is_some_and(|old| {
          old
            .charts
            .iter()
            .map(|c| &c.name)
            .ne(d.charts.iter().map(|c| &c.name))
        })
      {
        trace.clear();
      }
      while trace.len() >= 601
        || trace
          .front()
          .is_some_and(|(t, _)| frame.at.duration_since(*t).as_secs() > 300)
      {
        trace.pop_front();
      }
      // A machine may have sent nothing new yet.
      let at = d.at.unwrap_or(frame.at);
      if d.at.is_some() && trace.back().is_some_and(|(last, _)| *last >= at) {
        continue;
      }
      trace.push_back((
        at,
        d.charts
          .iter()
          .map(|c| c.value.unwrap_or(f64::NAN) as f32)
          .collect(),
      ));
    }
    if !self.order.is_empty() {
      devices.sort_by_key(|d| {
        self
          .order
          .iter()
          .position(|key| key == &d.id)
          .unwrap_or(usize::MAX)
      });
    }
    self.devices = devices;
    self.selected = self
      .devices
      .iter()
      .position(|d| Some(&d.id) == id.as_ref())
      .or_else(|| self.devices.iter().position(|d| !d.machine()))
      .unwrap_or(0);
    self.arrive(l);
    self.clamp(l);
  }
  pub fn visible(&self) -> impl Iterator<Item = usize> + '_ {
    self
      .devices
      .iter()
      .enumerate()
      .filter(|(_, d)| {
        !self.hidden.contains(&d.id)
          && (self.search.is_empty()
            || d.name.to_lowercase().contains(&self.search)
            || d
              .details
              .iter()
              .any(|line| line.to_lowercase().contains(&self.search)))
      })
      .map(|(i, _)| i)
  }
  pub fn slots(l: Layout) -> usize {
    ((l.height - START - FOOT) / DEVICE).max(1) as usize
  }
  /// The entries before the devices: All devices, and Machines when there are any.
  pub fn heads(&self) -> usize {
    1 + usize::from(self.visible().any(|i| self.devices[i].machine()))
  }
  /// The entries on the left: the heads, then each device.
  pub fn entries(&self) -> usize {
    self.visible().count() + self.heads()
  }
  /// The devices whose charts a head shows.
  pub fn members(&self, fleet: bool) -> Vec<usize> {
    let mut list = self.visible().collect::<Vec<_>>();
    let local = |i: usize| matches!(self.devices[i].id.as_str(), "cpu" | "memory");
    list.retain(|&i| {
      if fleet {
        self.devices[i].machine() || local(i)
      } else {
        !self.devices[i].machine()
      }
    });
    if fleet {
      // This PC first, its processor before its memory.
      list.sort_by_key(|&i| match self.devices[i].id.as_str() {
        "cpu" => 0,
        "memory" => 1,
        _ => 2,
      });
    }
    list
  }
  /// The entry that is open.
  fn entry(&self) -> usize {
    if self.combined {
      return usize::from(self.fleet);
    }
    let mut ids = self.visible();
    let place = ids.position(|i| i == self.selected);
    place.map_or(0, |n| n + self.heads())
  }
  fn open(&mut self, entry: usize) {
    let heads = self.heads();
    if entry < heads {
      self.select(self.selected);
      self.combined = true;
      self.fleet = entry == 1;
      return;
    }
    let index = self.visible().nth(entry - heads);
    if let Some(index) = index {
      self.select(index);
    }
  }
  /// Scrolls the list on the left so the open entry can be seen.
  fn reveal(&mut self, l: Layout) {
    let n = self.entry();
    self.first = self.first.clamp((n + 1).saturating_sub(Self::slots(l)), n);
  }
  pub fn detail(&self) -> bool {
    self
      .selected_device()
      .is_some_and(|d| self.detailed.contains(&d.name))
  }
  fn set_detail(&mut self, on: bool) {
    let Some(name) = self.selected_device().map(|d| d.name.clone()) else {
      return;
    };
    if on {
      self.detailed.insert(name);
    } else {
      self.detailed.remove(&name);
    }
  }
  pub fn columns(&self, l: Layout) -> usize {
    if self.combined {
      2
    } else if self.selected_device().is_some_and(|d| d.cores().is_some()) {
      ((l.width - RAIL - 26) / 172).clamp(3, 8) as usize
    } else {
      2
    }
  }
  pub fn selected_device(&self) -> Option<&Reading> {
    self.devices.get(self.selected)
  }
  pub fn charts(&self) -> Vec<(usize, usize)> {
    if self.combined {
      let charts = |i: usize| (0..1 + usize::from(self.devices[i].machine())).map(move |j| (i, j));
      let members = self.members(self.fleet);
      return members.into_iter().flat_map(charts).collect();
    }
    let Some(d) = self.selected_device() else {
      return vec![];
    };
    let cpu = d.id == "cpu";
    (d.cores().unwrap_or(1)..d.charts.len())
      .filter(|&j| {
        !cpu
          || self.filter == 0
          || d.charts[j]
            .name
            .starts_with(if self.filter == 1 { "P " } else { "E " })
      })
      .map(|j| (self.selected, j))
      .collect()
  }
  pub fn top(&self) -> i32 {
    START + 60
  }
  /// Width of everything under the device's name.
  pub fn width(l: Layout) -> i32 {
    l.width - RAIL - 22 - MARGIN - 50
  }
  /// Height of everything under the device's name.
  pub fn height(&self, l: Layout) -> usize {
    let grid = self.charts().len().div_ceil(self.columns(l)) as i32 * PLOT;
    let Some(d) = self.selected_device().filter(|_| !self.combined) else {
      return grid as usize;
    };
    let (columns, tall) = grouping(d, Self::width(l));
    let groups = d.groups.len().div_ceil(columns) as i32 * tall;
    let facts = groups + facts(d).count() as i32 * 24;
    let height = if self.detail() {
      grid + facts
    } else {
      d.below() + facts.max((figures(d) - 1).div_ceil(3) as i32 * FIGURE)
    };
    (height + 12) as usize
  }
  /// A device's readings as (age in seconds, value), newest first.
  pub fn samples(&self, id: &str, chart: usize) -> impl Iterator<Item = (f64, f64)> + '_ {
    let trace = self.traces.get(id);
    let span = PERIODS[self.seconds] as f64 + 1.;
    let end = trace.and_then(|t| t.back()).map(|t| t.0);
    trace
      .into_iter()
      .flat_map(|t| t.iter().rev())
      .filter_map(move |(at, values)| {
        let age = end?.duration_since(*at).as_secs_f64();
        Some((age, values.get(chart).map_or(f64::NAN, |&v| v as f64)))
      })
      .take_while(move |s| s.0 <= span)
  }
  /// The chart and the nearest sample at a point.
  pub fn point(&self, x: i32, y: i32) -> Option<(usize, usize)> {
    let plots = self.plots.borrow();
    let i = plots.iter().position(|p| inside(p.area, x, y))?;
    let [left, _, w, _] = plots[i].area;
    let span = PERIODS[self.seconds] as f64;
    let age = (left + w - 1 - x) as f64 * span / w as f64;
    let id = &self.devices.get(plots[i].device)?.id;
    let samples = self.samples(id, 0).enumerate();
    let (n, _) = samples.min_by(|a, b| (a.1 .0 - age).abs().total_cmp(&(b.1 .0 - age).abs()))?;
    Some((i, n))
  }
  pub fn clamp(&mut self, l: Layout) {
    self.fleet &= self.heads() > 1;
    let ids = self.visible().collect::<Vec<_>>();
    if !ids.contains(&self.selected) {
      self.selected = ids.first().copied().unwrap_or(usize::MAX);
      self.offset = 0;
    }
    self.first = self
      .first
      .min(self.entries().saturating_sub(Self::slots(l)));
    let height = self.height(l);
    self.offset = self
      .offset
      .min(height.saturating_sub((l.height - FOOT - self.top() - 2).max(0) as usize));
  }
  pub fn select(&mut self, index: usize) {
    self.selected = index;
    self.offset = 0;
    self.combined = false;
    self.fleet = false;
    self.wanted = None;
    self.hover = None;
  }
  pub fn step(&mut self, l: Layout, delta: isize) {
    let entry = self.entry().saturating_add_signed(delta);
    self.open(entry.min(self.entries() - 1));
    self.reveal(l);
  }
  pub fn export(&self) -> String {
    let mut lines = vec![];
    let list = if self.combined {
      self.members(self.fleet)
    } else {
      self.visible().filter(|&i| i == self.selected).collect()
    };
    for i in list {
      let d = &self.devices[i];
      lines.push(d.name.clone());
      lines.extend(
        d.charts
          .iter()
          .map(|c| format!("{}\t{}", c.name, c.format(c.value))),
      );
      lines.extend(d.details.iter().cloned());
      let facts = d.groups.iter().flat_map(|g| {
        let line = |f: &Fact| format!("{} {}\t{}", g.name, f.name, f.value);
        g.rows.iter().map(line).collect::<Vec<_>>()
      });
      lines.extend(facts);
    }
    lines.join("\r\n")
  }
  pub unsafe fn options(&mut self, hwnd: HWND, l: Layout) -> usize {
    let m = CreatePopupMenu();
    let cpu = self.selected_device().is_some_and(|d| d.id == "cpu");
    for (id, label) in [
      (1, "Move up"),
      (2, "Move down"),
      (3, "Hide device"),
      (4, "Restore devices and order"),
      (5, "Copy details\tCtrl+C"),
      (6, "Pause or resume\tSpace"),
      (7, "Refresh\tF5"),
    ] {
      if self.combined && id <= 3 {
        continue;
      }
      AppendMenuW(m, MF_STRING, id, info::wide(label).as_ptr());
    }
    let period = tools::sub(m, "Chart period");
    for (i, label) in ["60 seconds", "2 minutes", "5 minutes"].iter().enumerate() {
      tools::add(period, 20 + i, label, self.seconds == i);
    }
    tools::add(m, 30, "Automatic chart scale", self.auto);
    if cpu && !self.combined {
      tools::add(m, 31, "Show kernel time", self.kernel);
      AppendMenuW(m, MF_SEPARATOR, 0, null());
      for (i, label) in FILTERS.iter().enumerate() {
        AppendMenuW(
          m,
          if self.filter == i { MF_CHECKED } else { 0 },
          10 + i,
          info::wide(label).as_ptr(),
        );
      }
    }
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let cmd = TrackPopupMenu(
      m,
      TPM_RETURNCMD | TPM_RIGHTBUTTON,
      pt.x,
      pt.y,
      0,
      hwnd,
      null(),
    ) as usize;
    DestroyMenu(m);
    let ids = self.visible().collect::<Vec<_>>();
    match cmd {
      1 | 2 => {
        if let Some(pos) = ids.iter().position(|&i| i == self.selected) {
          let other = if cmd == 1 {
            pos.saturating_sub(1)
          } else {
            (pos + 1).min(ids.len() - 1)
          };
          self.devices.swap(ids[pos], ids[other]);
          self.selected = ids[other];
          self.order = self.devices.iter().map(|d| d.id.clone()).collect();
        }
      }
      3 if ids.len() > 1 => {
        self.hidden.insert(self.devices[self.selected].id.clone());
      }
      4 => {
        self.hidden.clear();
        self.order.clear();
        self.first = 0;
      }
      10..=12 => {
        self.filter = cmd - 10;
        self.offset = 0;
        self.set_detail(true);
        self.save();
      }
      20..=22 => self.seconds = cmd - 20,
      30 => self.auto = !self.auto,
      31 => {
        self.kernel = !self.kernel;
        self.save();
      }
      _ => {}
    }
    self.clamp(l);
    cmd
  }
  pub unsafe fn click(&mut self, hwnd: HWND, l: Layout, x: i32, y: i32, context: bool) -> usize {
    if (START..l.height - FOOT).contains(&y) && x < RAIL {
      self.open(self.first + ((y - START) / DEVICE) as usize);
      self.clamp(l);
    } else if self.combined && (self.top()..l.height - FOOT).contains(&y) {
      let plots = self.plots.borrow();
      let device = plots.iter().find(|p| inside(p.card, x, y));
      if let Some(i) = device.map(|p| p.device) {
        drop(plots);
        self.select(i);
        self.reveal(l);
        self.clamp(l);
      }
    }
    if context {
      return self.options(hwnd, l);
    }
    let mut left = self.tabs.get();
    if left > 0 && (START + 20..START + 51).contains(&y) {
      for (i, (w, _)) in TABS.iter().enumerate() {
        if (left..left + w).contains(&x) {
          self.set_detail(i == 1);
          self.save();
          self.offset = 0;
          self.hover = None;
          self.clamp(l);
        }
        left += w;
      }
    }
    0
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  fn frame(at: Instant, ids: &[&str]) -> Frame {
    Frame {
      at,
      devices: ids
        .iter()
        .map(|id| {
          let mut d = Reading::new(id, id, CPU);
          d.add("Load", Some(50.), "%");
          d
        })
        .collect(),
    }
  }
  #[test]
  fn device_selection_tracks_identity_and_expires() {
    let mut p = Page::default();
    let l = Layout::new(900, 600, false);
    let now = Instant::now();
    p.refresh(frame(now, &["cpu", "disk"]), l);
    p.select(1);
    p.refresh(frame(now, &["cpu", "ram", "disk"]), l);
    assert_eq!(p.selected, 2);
    p.refresh(frame(now, &["cpu"]), l);
    assert_eq!(p.selected, 0);
    assert_eq!(p.traces.len(), 1);
    p.search = "xxx".into();
    p.clamp(l);
    assert!(p.selected_device().is_none());
  }
  #[test]
  fn all_devices_is_an_entry_and_each_device_keeps_its_view() {
    let mut p = Page::default();
    let l = Layout::new(900, 600, false);
    p.refresh(frame(Instant::now(), &["cpu", "disk", "gpu"]), l);
    assert_eq!((p.entries(), p.entry(), p.combined), (4, 1, false));
    p.set_detail(true);
    p.step(l, 1);
    assert_eq!((p.selected, p.detail()), (1, false));
    p.step(l, -2);
    assert!(p.combined);
    p.step(l, -1);
    assert_eq!(p.entry(), 0);
    p.step(l, 1);
    assert_eq!((p.selected, p.combined, p.detail()), (0, false, true));
    p.open(9);
    assert_eq!(p.selected, 0);
    p.search = "none".into();
    p.clamp(l);
    p.step(l, 1);
    assert_eq!((p.entries(), p.entry()), (1, 0));
  }
  #[test]
  fn machines_come_first_and_have_a_page_with_this_pc() {
    let mut p = Page::default();
    let l = Layout::new(900, 600, false);
    let now = Instant::now();
    let ids = ["machine:a", "machine:b", "cpu", "memory", "disk"];
    let two = |at| {
      let mut f = frame(at, &ids);
      f.devices[..2]
        .iter_mut()
        .for_each(|d| d.add("Memory", Some(1.), "bytes"));
      f
    };
    p.refresh(two(now), l);
    // The page still opens on this PC's processor.
    assert_eq!((p.selected, p.entry(), p.entries()), (2, 4, 7));
    p.open(1);
    assert!(p.combined && p.fleet);
    let shown = [(2, 0), (3, 0), (0, 0), (0, 1), (1, 0), (1, 1)];
    assert_eq!(p.charts(), shown);
    p.step(l, -1);
    assert_eq!((p.entry(), p.members(false)), (0, vec![2, 3, 4]));
    p.step(l, 2);
    assert_eq!((p.selected, p.combined, p.fleet), (0, false, false));
    // Nothing new from a machine adds nothing to its curve.
    let mut f = two(now + Duration::from_secs(1));
    f.devices[0].at = Some(now);
    p.refresh(f, l);
    assert_eq!((p.traces["machine:a"].len(), p.traces["cpu"].len()), (1, 2));
    // The last machine is removed while the page is open.
    p.open(1);
    p.refresh(frame(now, &["cpu", "disk"]), l);
    assert_eq!((p.entry(), p.entries(), p.fleet), (0, 3, false));
  }
  #[test]
  fn a_new_page_opens_as_it_was_last_left() {
    let l = Layout::new(900, 600, false);
    let ids = ["cpu", "Disk 0 C: D:", "GPU 0"];
    let mut p = Page::with_views("");
    p.refresh(frame(Instant::now(), &ids), l);
    p.set_detail(true);
    p.step(l, 1);
    p.set_detail(true);
    let mut next = Page::with_views(&p.views());
    next.refresh(frame(Instant::now(), &ids), l);
    let open = [0, 1, 2].map(|i| {
      next.select(i);
      next.detail()
    });
    assert_eq!(open, [true, true, false]);
    next.select(0);
    next.set_detail(false);
    assert_eq!(next.views(), "Disk 0 C: D:");
    assert!(!next.kernel);
    next.kernel = true;
    let last = Page::with_views(&next.views());
    assert!(last.kernel);
    assert_eq!(last.detailed, next.detailed);
  }
  #[test]
  fn the_entry_left_open_opens_again() {
    let l = Layout::new(900, 600, false);
    let now = Instant::now();
    let ids = ["machine:a", "cpu", "disk"];
    let mut p = Page::default();
    assert_eq!(p.place(), None);
    p.refresh(frame(now, &ids), l);
    for entry in 0..p.entries() {
      p.open(entry);
      let name = p.place().unwrap().to_string();
      let mut next = Page::default().at(&name);
      // Its device may take a few readings to appear.
      next.refresh(frame(now, &["cpu"]), l);
      if entry != 0 && name != "cpu" {
        assert_eq!(next.place(), None);
      }
      next.refresh(frame(now, &ids), l);
      assert_eq!((next.entry(), next.place()), (entry, Some(name.as_str())));
    }
    // One that is gone is not waited for, and the user's choice comes first.
    let mut p = Page::default().at("gone");
    p.refresh(frame(now, &ids), l);
    p.select(2);
    assert_eq!(p.place(), Some("disk"));
    let mut p = Page::default().at("gone");
    (0..10).for_each(|_| p.refresh(frame(now, &ids), l));
    assert_eq!(p.place(), Some("cpu"));
  }
  #[test]
  fn history_has_time_and_sample_limits() {
    let mut p = Page::default();
    let l = Layout::new(900, 600, false);
    let now = Instant::now();
    for _ in 0..620 {
      p.refresh(frame(now, &["cpu"]), l);
    }
    assert_eq!(p.traces["cpu"].len(), 601);
    p.refresh(
      frame(now + std::time::Duration::from_secs(301), &["cpu"]),
      l,
    );
    assert_eq!(p.traces["cpu"].len(), 1);
  }
  #[test]
  fn hybrid_filters_preserve_device_totals_and_overview() {
    let mut p = Page::default();
    let mut f = frame(Instant::now(), &["cpu", "memory"]);
    let cpu = &mut f.devices[0];
    cpu.add("Speed", Some(2500.), "MHz");
    cpu.add("Kernel", Some(5.), "%");
    cpu.add("P 0", Some(45.), "%");
    cpu.add("E 1", Some(10.), "%");
    p.refresh(f, Layout::new(850, 500, false));
    assert_eq!(p.charts(), [(0, 3), (0, 4)]);
    p.filter = 1;
    assert_eq!(p.charts(), [(0, 3)]);
    p.filter = 2;
    assert_eq!(p.charts(), [(0, 4)]);
    p.combined = true;
    assert_eq!(p.charts(), [(0, 0), (1, 0)]);
    p.hidden.insert("memory".into());
    assert!(!p.export().contains("memory"));
    assert!(p.export().contains("Load\t50%"));
  }
  #[test]
  fn speed_follows_the_share_of_base_speed() {
    let list = |v: [(&str, f64); 3]| v.map(|(k, n)| (k.to_string(), n)).into();
    let base = list([("0,0", 2000.), ("0,1", 1400.), ("_Total", 1700.)]);
    let share = list([("0,0", 215.), ("0,1", 0.), ("_Total", 180.)]);
    assert_eq!(speeds(base, &share), Values::from([("0,0".into(), 4300.)]));
  }
  #[test]
  fn processor_load_has_no_holes() {
    let mut sampler = Sampler::new();
    sampler.cpu();
    for _ in 0..20 {
      std::thread::sleep(std::time::Duration::from_millis(100));
      let d = sampler.cpu();
      let missing = d
        .charts
        .iter()
        .filter(|c| c.unit == "%" && c.value.is_none());
      assert_eq!(
        missing.map(|c| &c.name).collect::<Vec<_>>(),
        Vec::<&String>::new()
      );
    }
  }
  #[test]
  fn samples_live_windows_counters() {
    let mut sampler = Sampler::new();
    sampler.read();
    std::thread::sleep(std::time::Duration::from_millis(150));
    let f = sampler.read();
    assert!(f.devices[1].charts[0].value.is_some());
    assert!(f.devices.iter().all(|d| !d.charts.is_empty()));
    for d in &f.devices {
      assert!(d.charts.iter().filter_map(|c| c.value).all(f64::is_finite));
    }
  }
}
