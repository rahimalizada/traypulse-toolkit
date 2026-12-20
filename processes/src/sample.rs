use std::{
  collections::HashMap,
  mem::{size_of, zeroed},
  ptr::{null, null_mut},
  time::Instant,
};
use windows_sys::{
  core::w,
  Wdk::System::SystemInformation::*,
  Win32::{
    Foundation::*,
    System::{
      Performance::*, SystemInformation::*, Threading::*,
      WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
    },
    UI::WindowsAndMessaging::*,
  },
};

#[derive(Default)]
pub struct Process {
  pub name: String,
  pub icon: Option<std::sync::Arc<Icon>>,
  pub extra: std::sync::Arc<super::info::Extra>,
  pub parent: u32,
  pub session: u32,
  pub user: std::sync::Arc<str>,
  pub image: std::sync::Arc<str>,
  pub windows: Vec<(usize, String)>,
  pub services: String,
  pub engine: String,
  pub activity: [Option<f64>; 13],
  pub stats: [f64; 32],
  pub suspended: bool,
  pub runtime: f64,
  pub children: u32,
  pub pid: u32,
  pub app: bool,
  pub threads: u32,
  pub handles: u32,
  pub cpu: f64,
  pub memory: f64,
  pub read: f64,
  pub write: f64,
  pub video: [Option<f64>; 2],
  pub gpu: Option<f64>,
  pub started: i64,
}

#[derive(Default)]
pub struct Sample {
  pub rows: Vec<Process>,
  pub cores: u32,
  pub activity_error: Option<u32>,
  pub hardware: std::sync::Arc<Vec<(&'static str, String)>>,
  pub total: f64,
  pub values: [Option<f64>; 5],
  pub uptime: u64,
  pub cache_and_pool: Option<(f64, f64)>,
}

pub fn processor_name() -> String {
  use windows_sys::Win32::System::Registry::*;
  let mut buffer = [0u16; 256];
  let mut bytes = size_of::<[u16; 256]>() as u32;
  unsafe {
    if RegGetValueW(
      HKEY_LOCAL_MACHINE,
      w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
      w!("ProcessorNameString"),
      RRF_RT_REG_SZ,
      null_mut(),
      buffer.as_mut_ptr().cast(),
      &mut bytes,
    ) == ERROR_SUCCESS
    {
      return String::from_utf16_lossy(&buffer[..(bytes as usize / 2).saturating_sub(1)])
        .trim()
        .to_owned();
    }
  }
  std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default()
}

pub fn path(pid: u32) -> Option<String> {
  unsafe {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
      return None;
    }
    let mut buf = [0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
  }
}

unsafe extern "system" fn visible(hwnd: HWND, param: LPARAM) -> BOOL {
  if IsWindowVisible(hwnd) != 0
    && GetWindow(hwnd, GW_OWNER).is_null()
    && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
  {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let mut title = [0u16; 512];
    let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 512);
    (*(param as *mut HashMap<u32, Vec<(usize, String)>>))
      .entry(pid)
      .or_default()
      .push((
        hwnd as usize,
        String::from_utf16_lossy(&title[..n as usize]),
      ));
  }
  1
}

// Windows PDH returns one value per adapter or GPU engine instance.
pub(super) fn instances(
  counter: isize,
  buf: &mut Vec<u64>,
  active_only: bool,
) -> Option<Vec<(String, f64)>> {
  if counter == 0 {
    return None;
  }
  unsafe {
    let mut bytes = 0;
    let mut count = 0;
    PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut());
    if bytes == 0 {
      return None;
    }
    let words = (bytes as usize).div_ceil(8);
    if buf.len() < words {
      buf.resize(words, 0);
    }
    let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) != 0 {
      return None;
    }
    let mut values = Vec::new();
    let mut available = false;
    for item in std::slice::from_raw_parts(items, count as usize) {
      if item.FmtValue.CStatus > 1 || item.szName.is_null() {
        continue;
      }
      available = true;
      // Most GPU engines are idle. Their long instance names never need decoding.
      let value = item.FmtValue.Anonymous.doubleValue;
      if active_only && value == 0. {
        continue;
      }
      let mut len = 0;
      while *item.szName.add(len) != 0 {
        len += 1
      }
      let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
      values.push((name, value));
    }
    available.then_some(values)
  }
}

#[derive(Default)]
pub struct Monitor {
  trace: Option<super::activity::Trace>,
  details: Option<super::browser::Key>,
  hardware: std::sync::Arc<Vec<(&'static str, String)>>,
  activity_error: Option<u32>,
  trend: HashMap<(u32, i64), f64>,
  icons: HashMap<std::sync::Arc<str>, std::sync::Arc<Icon>>,
  query: isize,
  counters: [isize; 3],
  previous: HashMap<(u32, i64), [i64; 12]>,
  extras: HashMap<(u32, i64), std::sync::Arc<super::info::Extra>>,
  video: [isize; 2],
  metadata: Option<Instant>,
  services: HashMap<u32, String>,
  users: HashMap<u32, std::sync::Arc<str>>,
  mask: u128,
  images: HashMap<(u32, i64), std::sync::Arc<str>>,
  last: Option<Instant>,
  buf: Vec<u64>,
}

impl Drop for Monitor {
  fn drop(&mut self) {
    if self.query != 0 {
      unsafe {
        PdhCloseQuery(self.query);
      }
    }
  }
}

impl Monitor {
  pub fn new() -> Self {
    let mut m = Self::default();
    unsafe {
      if PdhOpenQueryW(null(), 0, &mut m.query) == 0 {
        for (counter, name) in m.counters.iter_mut().zip([
          w!("\\PhysicalDisk(*)\\Disk Bytes/sec"),
          w!("\\Network Interface(*)\\Bytes Total/sec"),
          w!("\\GPU Engine(*)\\Utilization Percentage"),
        ]) {
          PdhAddEnglishCounterW(m.query, name, 0, counter);
        }
      }
    }
    m
  }

  pub fn details(&mut self, key: Option<super::browser::Key>) {
    if key != self.details {
      for k in [self.details, key].into_iter().flatten() {
        self.extras.remove(&k);
      }
      self.details = key;
    }
  }
  pub fn suspend(&mut self) {
    self.trace = None;
    self.mask = 0;
    self.activity_error = None;
    self.last = None;
    self.previous.clear();
  }
  pub fn sample(&mut self, mask: u128) -> Option<Sample> {
    let mut thread_map = HashMap::new();
    if (mask >> 66) & 2047 == 0 {
      self.trace = None;
      self.activity_error = None;
    } else if self.activity_error.is_none() && self.trace.is_none() {
      match super::activity::Trace::start() {
        Ok(trace) => {
          self.trace = Some(trace);
          self.activity_error = None;
        }
        Err(code) => self.activity_error = Some(code),
      }
    }
    if self.mask != mask {
      self.extras.clear();
      self.mask = mask;
      if self.query != 0 {
        for (j, path) in [
          w!("\\GPU Process Memory(*)\\Dedicated Usage"),
          w!("\\GPU Process Memory(*)\\Shared Usage"),
        ]
        .iter()
        .enumerate()
        {
          let counter = &mut self.video[j];
          unsafe {
            if mask & (1 << (61 + j)) != 0 {
              if *counter == 0 {
                PdhAddEnglishCounterW(self.query, *path, 0, counter);
              }
            } else if *counter != 0 {
              PdhRemoveCounter(*counter);
              *counter = 0;
            }
          }
        }
      }
    }
    if self.hardware.is_empty() {
      self.hardware = super::info::hardware().into();
    }
    let mut result = Sample {
      activity_error: self.activity_error,
      hardware: self.hardware.clone(),
      ..Default::default()
    };
    let mut apps = HashMap::<u32, Vec<(usize, String)>>::new();
    if self.metadata.is_none_or(|t| t.elapsed().as_secs() >= 5) {
      self.services = super::info::services();
      self.users.clear();
      self.metadata = Some(Instant::now());
      if mask & ((3 << 54) | (1 << 63)) != 0 {
        self.extras.clear();
      }
    }
    let now_ticks = super::info::now();
    unsafe {
      EnumWindows(Some(visible), &mut apps as *mut _ as isize);
      let mut mem: MEMORYSTATUSEX = zeroed();
      mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
      if GlobalMemoryStatusEx(&mut mem) != 0 {
        result.total = mem.ullTotalPhys as f64;
        result.values[1] = Some((mem.ullTotalPhys - mem.ullAvailPhys) as f64);
      }
      use windows_sys::Win32::System::ProcessStatus::{
        K32GetPerformanceInfo, PERFORMANCE_INFORMATION,
      };
      let mut perf: PERFORMANCE_INFORMATION = zeroed();
      if K32GetPerformanceInfo(&mut perf, size_of::<PERFORMANCE_INFORMATION>() as u32) != 0 {
        result.cache_and_pool = Some((
          (perf.SystemCache * perf.PageSize) as f64,
          (perf.KernelPaged * perf.PageSize) as f64,
        ));
      }
      result.uptime = GetTickCount64() / 60_000;
      loop {
        let mut needed = 0;
        let status = NtQuerySystemInformation(
          SystemProcessInformation,
          self.buf.as_mut_ptr().cast(),
          (self.buf.len() * 8) as u32,
          &mut needed,
        );
        if status == 0 {
          break;
        }
        if status != STATUS_INFO_LENGTH_MISMATCH {
          return None;
        }
        self.buf.resize(needed as usize / 8 + 8192, 0);
      }
    }
    let now = Instant::now();
    let seconds = self
      .last
      .replace(now)
      .map_or(1., |old| now.duration_since(old).as_secs_f64().max(0.001));
    let cores = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1) as f64;
    result.cores = cores as u32;
    let mut next = HashMap::with_capacity(self.previous.len());
    result.rows.reserve(self.previous.len());
    let mut offset = 0;
    loop {
      // SYSTEM_PROCESS_INFORMATION uses byte offsets into this aligned buffer.
      let p = unsafe {
        &*self
          .buf
          .as_ptr()
          .byte_add(offset)
          .cast::<SYSTEM_PROCESS_INFORMATION>()
      };
      let pid = p.UniqueProcessId as u32;
      if pid != 0 && !p.ImageName.Buffer.is_null() {
        let name = unsafe {
          String::from_utf16_lossy(std::slice::from_raw_parts(
            p.ImageName.Buffer,
            p.ImageName.Length as usize / 2,
          ))
        };
        // The final three 64-bit fields before ImageName are creation, user
        // and kernel times in 100 ns units. The final IO counters are bytes.
        let time = |i| i64::from_ne_bytes(p.Reserved1[i..i + 8].try_into().unwrap());
        let started = time(24);
        let threads = unsafe {
          std::slice::from_raw_parts(
            (p as *const SYSTEM_PROCESS_INFORMATION)
              .add(1)
              .cast::<windows_sys::Win32::System::WindowsProgramming::SYSTEM_THREAD_INFORMATION>(),
            p.NumberOfThreads as usize,
          )
        };
        if self.trace.is_some() {
          for thread in threads {
            thread_map.insert(thread.ClientId.UniqueThread as u32, result.rows.len());
          }
        }
        let switches: i64 = threads.iter().map(|t| i64::from(t.Reserved3)).sum();
        let hard = u32::from_ne_bytes(p.Reserved1[8..12].try_into().unwrap());
        let peak = u32::from_ne_bytes(p.Reserved1[12..16].try_into().unwrap());
        let totals = [
          time(32) + time(40),
          p.Reserved7[3],
          p.Reserved7[4],
          time(32),
          time(40),
          i64::from(p.Reserved4),
          i64::from(hard),
          switches,
          p.Reserved7[5],
          p.Reserved7[0],
          p.Reserved7[1],
          p.Reserved7[2],
        ];
        let key = (pid, started);
        let old = self.previous.get(&key).unwrap_or(&totals);
        let rate = |i: usize| (totals[i] - old[i]).max(0) as f64 / seconds;
        let image = self
          .images
          .entry(key)
          .or_insert_with(|| path(pid).unwrap_or_default().into())
          .clone();
        let mask = mask as u64
          | if self.details == Some(key) {
            (7 << 57) | (3 << 52)
          } else {
            0
          }
          | if apps.contains_key(&pid) && !image.starts_with("\\\\") {
            1 << 57
          } else {
            0
          };
        let extra = self
          .extras
          .entry(key)
          .or_insert_with(|| {
            let browser = matches!(
              name.to_ascii_lowercase().as_str(),
              "chrome.exe"
                | "msedge.exe"
                | "firefox.exe"
                | "brave.exe"
                | "msedgewebview2.exe"
                | "opera.exe"
                | "vivaldi.exe"
            );
            let mut e =
              super::info::extra(key, &image, if browser { mask | (1 << 60) } else { mask });
            if browser {
              e.role = super::info::role(&e.command);
              if mask & (1 << 60) == 0 {
                e.command = String::new();
              }
            }
            e.into()
          })
          .clone();
        let icon = if apps.contains_key(&pid) && !image.is_empty() && !image.starts_with("\\\\") {
          Some(
            self
              .icons
              .entry(image.clone())
              .or_insert_with(|| {
                let mut small = null_mut();
                unsafe {
                  PrivateExtractIconsW(
                    super::info::wide(&image).as_ptr(),
                    0,
                    16,
                    16,
                    &mut small,
                    null_mut(),
                    1,
                    0,
                  );
                }
                Icon(small as usize).into()
              })
              .clone(),
          )
        } else {
          None
        };
        result.rows.push(Process {
          extra,
          icon,
          name,
          pid,
          started,
          app: apps.contains_key(&pid),
          windows: apps.remove(&pid).unwrap_or_default(),
          services: self.services.get(&pid).cloned().unwrap_or_default(),
          image,
          user: self
            .users
            .entry(p.SessionId)
            .or_insert_with(|| super::info::session(p.SessionId))
            .clone(),
          parent: p.Reserved2 as u32,
          session: p.SessionId,
          children: 0,
          engine: String::new(),
          runtime: (now_ticks - started).max(0) as f64 / 1e7,
          suspended: !threads.is_empty()
            && threads
              .iter()
              .all(|t| t.ThreadState == 5 && matches!(t.WaitReason, 5 | 12)),

          activity: [None; 13],
          stats: [
            p.BasePriority as f64,
            peak as f64,
            totals[0] as f64 / 1e7,
            time(32) as f64 / 1e7,
            time(40) as f64 / 1e7,
            rate(3) / 1e5 / cores,
            rate(4) / 1e5 / cores,
            time(0) as f64,
            (p.WorkingSetSize as i64 - time(0)).max(0) as f64,
            p.PeakWorkingSetSize as f64,
            p.PagefileUsage as f64,
            p.PeakPagefileUsage as f64,
            p.VirtualSize as f64,
            p.PeakVirtualSize as f64,
            p.QuotaPagedPoolUsage as f64,
            p.QuotaNonPagedPoolUsage as f64,
            p.Reserved4 as f64,
            rate(5),
            hard as f64,
            rate(6),
            switches as f64,
            rate(7),
            rate(8),
            p.Reserved7[3] as f64,
            p.Reserved7[4] as f64,
            p.Reserved7[5] as f64,
            rate(9),
            rate(10),
            rate(11),
            p.Reserved7[0] as f64,
            p.Reserved7[1] as f64,
            p.Reserved7[2] as f64,
          ],
          threads: p.NumberOfThreads,
          handles: p.HandleCount,
          cpu: rate(0) / 100_000. / cores,
          memory: p.WorkingSetSize as f64,
          read: rate(1),
          write: rate(2),
          video: [None; 2],
          gpu: None,
        });
        next.insert(key, totals);
      }
      if p.NextEntryOffset == 0 {
        break;
      }
      offset += p.NextEntryOffset as usize;
    }
    if !self.previous.is_empty() {
      result.values[0] = Some(result.rows.iter().map(|p| p.cpu).sum::<f64>().min(100.));
    }
    self.extras.retain(|key, _| next.contains_key(key));
    self
      .icons
      .retain(|_, icon| std::sync::Arc::strong_count(icon) > 1);
    self.images.retain(|key, _| next.contains_key(key));
    self.previous = next;
    if let Some(trace) = &mut self.trace {
      trace.read(&mut result.rows, &thread_map, seconds);
    }
    let parents: HashMap<_, _> = result
      .rows
      .iter()
      .enumerate()
      .map(|(i, p)| (p.pid, i))
      .collect();
    for n in 0..result.rows.len() {
      if let Some(&i) = parents.get(&result.rows[n].parent) {
        if i != n && result.rows[i].started <= result.rows[n].started {
          result.rows[i].children += 1;
        }
      }
    }
    if self.query != 0 && unsafe { PdhCollectQueryData(self.query) } == 0 {
      // Process names and times have been copied out, so PDH can reuse the snapshot buffer.
      result.values[2] = instances(self.counters[0], &mut self.buf, false).and_then(|items| {
        items
          .into_iter()
          .find(|(name, _)| name == "_Total")
          .map(|(_, v)| v)
      });
      result.values[3] = instances(self.counters[1], &mut self.buf, false)
        .map(|items| items.iter().map(|(_, v)| v).sum());
      for (j, &counter) in self.video.iter().enumerate() {
        if counter == 0 {
          continue;
        }
        if let Some(items) = instances(counter, &mut self.buf, true) {
          for p in &mut result.rows {
            p.video[j] = Some(0.);
          }
          for (name, value) in items {
            if let Some(i) = name
              .strip_prefix("pid_")
              .and_then(|s| s.split_once('_'))
              .and_then(|(pid, _)| pid.parse::<u32>().ok())
              .and_then(|pid| parents.get(&pid))
            {
              *result.rows[*i].video[j].get_or_insert(0.) += value;
            }
          }
        }
      }
      if let Some(items) = instances(self.counters[2], &mut self.buf, true) {
        let mut engines = HashMap::new();
        let mut usage = HashMap::<u32, (f64, &str)>::new();
        for (name, value) in &items {
          if let Some((pid, engine)) = name.strip_prefix("pid_").and_then(|s| s.split_once('_')) {
            *engines.entry(engine).or_insert(0.) += value;
            if let Ok(pid) = pid.parse::<u32>() {
              let peak = usage.entry(pid).or_default();
              if *value > peak.0 {
                *peak = (*value, engine.rsplit("_engtype_").next().unwrap_or(engine));
              }
            }
          }
        }
        result.values[4] = Some(engines.into_values().fold(0., f64::max).min(100.));
        for row in &mut result.rows {
          let (percent, engine) = usage.get(&row.pid).copied().unwrap_or_default();
          row.gpu = Some(percent);
          row.engine = engine.into();
        }
      }
    }
    if mask & (3 << 77) != 0 {
      self.trend.retain(|k, _| self.previous.contains_key(k));
      for p in &mut result.rows {
        // Relative load estimate, never a wattage measurement.
        let load = p.cpu.max(p.gpu.unwrap_or_default());
        let avg = self.trend.entry((p.pid, p.started)).or_insert(load);
        *avg += (load - *avg) * (1. - (-seconds / 60.).exp());
        p.activity[11] = Some(load);
        p.activity[12] = Some(*avg);
      }
    } else {
      self.trend.clear();
    }
    Some(result)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn samples_own_process() {
    let mut monitor = Monitor::new();
    let first = monitor.sample(0).unwrap();
    assert!(first.total > 0.);
    assert!(first.values[0].is_none());
    let second = monitor.sample(0).unwrap();
    let me = second
      .rows
      .iter()
      .find(|p| p.pid == std::process::id())
      .unwrap();
    assert!(me.memory > 0. && me.threads > 0 && me.started > 0);
    assert!(second.values[0].is_some());
    assert!(super::super::info::open((me.pid, me.started + 1), 0).is_none());
    assert!(super::super::info::open((me.pid, me.started), 0).is_some());
    let expanded = monitor.sample(7 << 61).unwrap();
    assert!(expanded.rows.iter().any(|p| p.pid == me.pid));
    monitor.sample(0).unwrap();
    assert_eq!(monitor.video, [0, 0]);
  }
}
pub struct Icon(pub usize);
impl Icon {
  // GPUI's image atlas accepts the same BGRA layout as a 32-bit Windows DIB.
  pub fn bgra(&self) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::*;
    if self.0 == 0 {
      return None;
    }
    unsafe {
      let mut info: BITMAPINFO = zeroed();
      info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
      info.bmiHeader.biWidth = 16;
      info.bmiHeader.biHeight = -16;
      info.bmiHeader.biPlanes = 1;
      info.bmiHeader.biBitCount = 32;
      let dc = CreateCompatibleDC(null_mut());
      if dc.is_null() {
        return None;
      }
      let mut data = null_mut();
      let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
      if bmp.is_null() {
        DeleteDC(dc);
        return None;
      }
      let old = SelectObject(dc, bmp);
      data.write_bytes(0, 1024);
      let ok = DrawIconEx(dc, 0, 0, self.0 as HICON, 16, 16, 0, null_mut(), DI_NORMAL);
      GdiFlush();
      let pixels = (ok != 0).then(|| std::slice::from_raw_parts(data.cast::<u8>(), 1024).to_vec());
      SelectObject(dc, old);
      DeleteObject(bmp);
      DeleteDC(dc);
      pixels
    }
  }
}
impl Drop for Icon {
  fn drop(&mut self) {
    if self.0 != 0 {
      unsafe {
        DestroyIcon(self.0 as HICON);
      }
    }
  }
}
