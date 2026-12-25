use super::*;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows_sys::Win32::{
  NetworkManagement::IpHelper::*,
  Networking::WinSock::*,
  Storage::FileSystem::*,
  System::{Ioctl::*, Power::*, IO::DeviceIoControl},
};

type Facts = Vec<(&'static str, String)>;
#[derive(Default)]
pub(super) struct Hardware {
  pub cpu: String,
  pub adapters: HashMap<String, (String, Vec<String>)>,
  /// The processor's fixed facts, as name and value.
  pub facts: Facts,
  pub classes: HashMap<String, &'static str>,
  /// The efficiency cores that are low-power ones.
  pub low_power: HashSet<String>,
  pub modules: Vec<String>,
  batteries: Option<(Instant, Vec<String>)>,
  disks: HashMap<u32, (Instant, Vec<String>, Option<f64>)>,
  addresses: HashMap<u64, Vec<String>>,
  refresh: Option<Instant>,
  previous: HashMap<u64, (Instant, u64, u64)>,
}
impl Hardware {
  pub fn new() -> Self {
    let (classes, low_power, mut facts) = cpu_sets();
    facts.extend(cache_info());
    let mut h = Self {
      cpu: sample::processor_name(),
      adapters: adapters(),
      facts,
      classes,
      low_power,
      modules: vec![],
      batteries: None,
      disks: HashMap::new(),
      addresses: HashMap::new(),
      refresh: None,
      previous: HashMap::new(),
    };
    unsafe {
      let n = GetSystemFirmwareTable(RSMB, 0, null_mut(), 0);
      if (8..=16777216).contains(&n) {
        let mut buf = vec![0; n as usize];
        if GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), n) == n {
          h.modules = modules(&buf[8..]);
        }
      }
      let mut installed = 0;
      let mut usable: MEMORYSTATUSEX = zeroed();
      usable.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
      if GetPhysicallyInstalledSystemMemory(&mut installed) != 0
        && GlobalMemoryStatusEx(&mut usable) != 0
      {
        let reserved = (installed * 1024).saturating_sub(usable.ullTotalPhys);
        h.modules.push(format!(
          "Hardware reserved {}",
          metric(1, Some(reserved as f64))
        ));
      }
    }
    if h.modules.is_empty() {
      h.modules.push("Memory module details unavailable".into());
    }
    h
  }
  /// What a drive says about itself, and its temperature in °C.
  pub fn disk(&mut self, n: u32) -> (Vec<String>, Option<f64>) {
    if let Some((t, lines, heat)) = self.disks.get(&n) {
      if t.elapsed().as_secs() < if heat.is_some() { 10 } else { 60 } {
        return (lines.clone(), *heat);
      }
    }
    let (lines, heat) = disk_info(n);
    self.disks.insert(n, (Instant::now(), lines.clone(), heat));
    (lines, heat)
  }
  pub fn network(&mut self, at: Instant, devices: &mut Vec<Reading>) {
    if self
      .refresh
      .is_none_or(|last| at.duration_since(last).as_secs() >= 10)
    {
      if let Some(map) = addresses() {
        self.addresses = map;
      }
      self
        .previous
        .retain(|key, _| self.addresses.contains_key(key));
      self.refresh = Some(at);
    }
    let start = devices.len();
    for (&id, ips) in &self.addresses {
      let mut r: MIB_IF_ROW2 = unsafe { zeroed() };
      r.InterfaceLuid.Value = id;
      if unsafe { GetIfEntry2Ex(MibIfEntryNormal, &mut r) } != 0 || r.Type == 24 {
        continue;
      }
      let mut d = Reading::new(&format!("net{id}"), &info::string(&r.Alias), NETWORK);
      let prev = self.previous.insert(id, (at, r.InOctets, r.OutOctets));
      let rate = |new: u64, old: u64, t: Instant| {
        let elapsed = at.duration_since(t).as_secs_f64();
        (elapsed > 0.).then_some(new.checked_sub(old)? as f64 / elapsed)
      };
      let rx = prev.and_then(|(t, x, _)| rate(r.InOctets, x, t));
      let tx = prev.and_then(|(t, _, x)| rate(r.OutOctets, x, t));
      d.add("Throughput", rx.zip(tx).map(|(x, y)| x + y), "B/s");
      d.add("Receive", rx, "B/s");
      d.add("Send", tx, "B/s");
      let kind = match r.Type {
        6 => "Ethernet",
        71 => "Wi-Fi",
        23 => "PPP",
        131 => "Tunnel",
        _ => "Network",
      };
      let link = if r.OperStatus != 1 {
        "Offline".into()
      } else if r.ReceiveLinkSpeed == u64::MAX {
        "Connected".into()
      } else {
        format!("{} Mbps", r.ReceiveLinkSpeed / 1_000_000)
      };
      d.details.push(format!(
        "{kind}    {link}    {}",
        info::string(&r.Description)
      ));
      d.details.extend(ips.iter().cloned());
      d.details.push(format!(
        "Received {}    Sent {}    Errors in / out  {} / {}",
        bytes(r.InOctets as f64),
        bytes(r.OutOctets as f64),
        r.InErrors,
        r.OutErrors
      ));
      devices.push(d);
    }
    devices[start..].sort_by_key(|d| d.id[3..].parse::<u64>().unwrap_or_default());
  }
  pub fn battery(&mut self, devices: &mut Vec<Reading>) {
    unsafe {
      let mut power: SYSTEM_POWER_STATUS = zeroed();
      if GetSystemPowerStatus(&mut power) == 0
        || power.BatteryFlag == 255
        || power.BatteryFlag & 128 != 0
      {
        return;
      }
      let mut d = Reading::new("battery", "Battery", 0x179e7e);
      d.add(
        "Charge",
        (power.BatteryLifePercent <= 100).then_some(power.BatteryLifePercent as f64),
        "%",
      );
      d.details.push(
        match (power.ACLineStatus, power.BatteryFlag & 8) {
          (1, 8) => "Charging",
          (1, _) => "Plugged in",
          (0, _) => "On battery",
          _ => "Power source unknown",
        }
        .into(),
      );
      let mut b: SYSTEM_BATTERY_STATE = zeroed();
      if CallNtPowerInformation(
        SystemBatteryState,
        null(),
        0,
        (&mut b as *mut SYSTEM_BATTERY_STATE).cast(),
        size_of::<SYSTEM_BATTERY_STATE>() as u32,
      ) == 0
        && b.BatteryPresent != 0
      {
        d.add(
          "Power",
          (b.Rate != u32::MAX && b.Rate != 0x80000000).then_some(b.Rate as i32 as f64 / 1000.),
          "W",
        );
        if b.MaxCapacity != 0 && b.MaxCapacity != u32::MAX && b.RemainingCapacity <= b.MaxCapacity {
          d.details.push(format!(
            "Remaining {:.1} Wh    Full charge {:.1} Wh",
            b.RemainingCapacity as f64 / 1000.,
            b.MaxCapacity as f64 / 1000.
          ));
        }
      }
      if power.BatteryLifeTime != u32::MAX {
        d.details.push(format!(
          "Estimated time remaining {} min",
          power.BatteryLifeTime / 60
        ));
      }
      if self
        .batteries
        .as_ref()
        .is_none_or(|(t, _)| t.elapsed().as_secs() >= 60)
      {
        self.batteries = Some((Instant::now(), battery_details()));
      }
      if let Some((_, lines)) = &self.batteries {
        d.details.extend(lines.iter().cloned());
        if lines.is_empty() {
          d.details
            .push("Individual battery details unavailable".into());
        }
      }
      devices.push(d);
    }
  }
}

unsafe fn battery_details() -> Vec<String> {
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
  let mut lines = vec![];
  let mut n = 0;
  if CM_Get_Device_Interface_List_SizeW(
    &mut n,
    &GUID_DEVICE_BATTERY,
    null(),
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
  ) != CR_SUCCESS
    || !(2..=65536).contains(&n)
  {
    return lines;
  }
  let mut paths = vec![0u16; n as usize];
  if CM_Get_Device_Interface_ListW(
    &GUID_DEVICE_BATTERY,
    null(),
    paths.as_mut_ptr(),
    n,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
  ) != CR_SUCCESS
  {
    return lines;
  }
  for path in paths
    .split_inclusive(|&ch| ch == 0)
    .take_while(|p| p.len() > 1 && p.last() == Some(&0))
  {
    let raw = CreateFileW(
      path.as_ptr(),
      GENERIC_READ,
      FILE_SHARE_READ | FILE_SHARE_WRITE,
      null(),
      OPEN_EXISTING,
      0,
      null_mut(),
    );
    if raw == INVALID_HANDLE_VALUE {
      continue;
    }
    let h = info::Handle(raw);
    let mut len = 0;
    let mut q = BATTERY_QUERY_INFORMATION {
      BatteryTag: 0,
      InformationLevel: BatteryInformation,
      AtRate: 0,
    };
    if DeviceIoControl(
      h.0,
      IOCTL_BATTERY_QUERY_TAG,
      (&0u32 as *const u32).cast(),
      4,
      (&mut q.BatteryTag as *mut u32).cast(),
      4,
      &mut len,
      null_mut(),
    ) == 0
      || q.BatteryTag == 0
    {
      continue;
    }
    let mut b: BATTERY_INFORMATION = zeroed();
    if DeviceIoControl(
      h.0,
      IOCTL_BATTERY_QUERY_INFORMATION,
      (&q as *const BATTERY_QUERY_INFORMATION).cast(),
      size_of_val(&q) as u32,
      (&mut b as *mut BATTERY_INFORMATION).cast(),
      size_of_val(&b) as u32,
      &mut len,
      null_mut(),
    ) == 0
      || len < size_of_val(&b) as u32
      || b.Capabilities & BATTERY_SYSTEM_BATTERY == 0
    {
      continue;
    }
    let chemistry = String::from_utf8_lossy(&b.Chemistry);
    let cycles = if b.CycleCount == 0 || b.CycleCount == u32::MAX {
      "—".into()
    } else {
      b.CycleCount.to_string()
    };
    let mut line = format!(
      "Battery {}    {}    Cycles {cycles}",
      lines.len() + 1,
      chemistry.trim_matches(char::from(0))
    );
    if b.Capabilities & BATTERY_CAPACITY_RELATIVE == 0
      && (1..BATTERY_UNKNOWN_CAPACITY).contains(&b.DesignedCapacity)
      && (1..BATTERY_UNKNOWN_CAPACITY).contains(&b.FullChargedCapacity)
    {
      line += &format!(
        "    Design {:.1} Wh    Health {:.0}%",
        b.DesignedCapacity as f64 / 1000.,
        100. * b.FullChargedCapacity as f64 / b.DesignedCapacity as f64
      );
    }
    lines.push(line);
  }
  lines
}

fn addresses() -> Option<HashMap<u64, Vec<String>>> {
  let mut map = HashMap::new();
  let mut len = 16384;
  let mut buf = Vec::<u64>::new();
  unsafe {
    let mut ptr;
    loop {
      if len > 4 * 1024 * 1024 {
        return None;
      }
      buf.resize((len as usize).div_ceil(8), 0);
      ptr = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
      let old = len;
      match GetAdaptersAddresses(
        AF_UNSPEC as u32,
        GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
        null(),
        ptr,
        &mut len,
      ) {
        ERROR_SUCCESS => break,
        ERROR_BUFFER_OVERFLOW if len > old => continue,
        _ => return None,
      }
    }
    while let Some(a) = ptr.as_ref() {
      let list = map.entry(a.Luid.Value).or_insert_with(Vec::new);
      let mac = a
        .PhysicalAddress
        .iter()
        .take(a.PhysicalAddressLength as usize);
      let mac: Vec<_> = mac.map(|b| format!("{b:02X}")).collect();
      if !mac.is_empty() {
        list.push(format!("MAC   {}", mac.join("-")));
      }
      let mut current = a.FirstUnicastAddress;
      while let Some(ip) = current.as_ref() {
        let addr = ip.Address.lpSockaddr;
        if !addr.is_null() {
          match (*addr).sa_family {
            AF_INET => list.push(format!(
              "IPv4   {}",
              Ipv4Addr::from(
                (*addr.cast::<SOCKADDR_IN>())
                  .sin_addr
                  .S_un
                  .S_addr
                  .to_ne_bytes()
              )
            )),
            AF_INET6 => list.push(format!(
              "IPv6   {}",
              Ipv6Addr::from((*addr.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte)
            )),
            _ => {}
          }
        }
        current = ip.Next;
      }
      ptr = a.Next;
    }
  }
  Some(map)
}

fn cache_info() -> Facts {
  let mut cache = [0u64; 3];
  let mut sockets = 0;
  unsafe {
    let mut n = 0;
    GetLogicalProcessorInformationEx(RelationAll, null_mut(), &mut n);
    let mut buf = vec![0u64; (n as usize).div_ceil(8)];
    if n == 0 || GetLogicalProcessorInformationEx(RelationAll, buf.as_mut_ptr().cast(), &mut n) == 0
    {
      return vec![];
    }
    let mut pos = 0;
    while pos + 8 <= n as usize {
      let ptr = buf.as_ptr().cast::<u8>().add(pos);
      let kind = ptr.cast::<i32>().read_unaligned();
      let size = ptr.add(4).cast::<u32>().read_unaligned() as usize;
      if size < 8 || pos + size > n as usize {
        break;
      }
      if kind == RelationProcessorPackage {
        sockets += 1;
      }
      if kind == RelationCache && size >= 8 + size_of::<CACHE_RELATIONSHIP>() {
        let rel = ptr.add(8).cast::<CACHE_RELATIONSHIP>().read_unaligned();
        if (1..=3).contains(&rel.Level) {
          cache[rel.Level as usize - 1] += rel.CacheSize as u64;
        }
      }
      pos += size;
    }
  }
  let sizes = cache.map(|n| metric(1, (n > 0).then_some(n as f64)));
  // One unit for the three when they share it.
  let numbers = sizes.each_ref().map(|s| s.strip_suffix(" MB"));
  let sizes = match numbers {
    [Some(a), Some(b), Some(c)] => format!("{a} / {b} / {c} MB"),
    _ => sizes.join(" / "),
  };
  vec![("Sockets", sockets.to_string()), ("L1 / L2 / L3", sizes)]
}

// Match PDH's LUID to a Windows adapter. Never assume display order equals counter order.
fn adapters() -> HashMap<String, (String, Vec<String>)> {
  use windows_sys::Wdk::Graphics::Direct3D::*;
  let mut names = HashMap::new();
  unsafe {
    let mut list: [D3DKMT_ADAPTERINFO; 32] = zeroed();
    let mut all = D3DKMT_ENUMADAPTERS2 {
      NumAdapters: list.len() as u32,
      pAdapters: list.as_mut_ptr(),
    };
    if D3DKMTEnumAdapters2(&mut all) != 0 {
      return names;
    }
    for entry in list.iter().take(all.NumAdapters as usize) {
      let id = entry.AdapterLuid;
      let mut desc: D3DKMT_DRIVER_DESCRIPTION = zeroed();
      let mut version: D3DKMT_KMD_DRIVER_VERSION = zeroed();
      let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: entry.hAdapter,
        Type: KMTQAITYPE_DRIVER_DESCRIPTION,
        pPrivateDriverData: (&mut desc as *mut D3DKMT_DRIVER_DESCRIPTION).cast(),
        PrivateDriverDataSize: size_of_val(&desc) as u32,
      };
      if D3DKMTQueryAdapterInfo(&mut query) == 0 {
        let name = info::string(&desc.DriverDescription);
        query.Type = KMTQAITYPE_KMD_DRIVER_VERSION;
        query.pPrivateDriverData = (&mut version as *mut D3DKMT_KMD_DRIVER_VERSION).cast();
        query.PrivateDriverDataSize = size_of_val(&version) as u32;
        let driver = if D3DKMTQueryAdapterInfo(&mut query) == 0 && version.DriverVersion > 0 {
          let v = version.DriverVersion;
          format!(
            "Driver {}.{}.{}.{}",
            v >> 48,
            (v >> 32) & 65535,
            (v >> 16) & 65535,
            v & 65535
          )
        } else {
          "Driver version unavailable".into()
        };
        if !name.is_empty() {
          let mut facts = vec![driver];
          facts.extend(driver_date(&name).map(|d| format!("Driver date {d}")));
          facts.extend(directx(id).map(|v| format!("DirectX feature level {v}")));
          facts.extend(displays(&name));
          names.insert(
            format!("luid_0x{:08x}_0x{:08x}", id.HighPart, id.LowPart),
            (name, facts),
          );
        }
      }
      D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
        hAdapter: entry.hAdapter,
      });
    }
  }
  names
}

/// Reads one value under HKEY_LOCAL_MACHINE.
unsafe fn machine<T>(key: &str, name: *const u16, flags: u32, value: &mut T) -> bool {
  use windows_sys::Win32::System::Registry::*;
  RegGetValueW(
    HKEY_LOCAL_MACHINE,
    info::wide(key).as_ptr(),
    name,
    flags,
    null_mut(),
    (value as *mut T).cast(),
    &mut (size_of::<T>() as u32),
  ) == 0
}

/// Windows stores a driver's date as month-day-year.
unsafe fn driver_date(adapter: &str) -> Option<String> {
  use windows_sys::Win32::System::Registry::RRF_RT_REG_SZ;
  for i in 0..32 {
    let key = format!(
      "SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{i:04}"
    );
    let (mut name, mut date) = ([0u16; 256], [0u16; 32]);
    if machine(&key, w!("DriverDesc"), RRF_RT_REG_SZ, &mut name)
      && info::string(&name) == adapter
      && machine(&key, w!("DriverDate"), RRF_RT_REG_SZ, &mut date)
    {
      let text = info::string(&date);
      let mut parts = text.split('-').map(|n| n.parse::<u16>().ok());
      let mut t: SYSTEMTIME = zeroed();
      (t.wMonth, t.wDay, t.wYear) = (parts.next()??, parts.next()??, parts.next()??);
      return Some(settings::date(&t));
    }
  }
  None
}

/// Windows keeps the levels it found, so no graphics driver has to be loaded.
unsafe fn directx(id: LUID) -> Option<String> {
  use windows_sys::Win32::System::Registry::*;
  let root = "SOFTWARE\\Microsoft\\DirectX";
  let mut key = null_mut();
  if RegOpenKeyExW(
    HKEY_LOCAL_MACHINE,
    info::wide(root).as_ptr(),
    0,
    KEY_READ,
    &mut key,
  ) != 0
  {
    return None;
  }
  let mut found = None;
  for i in 0..64 {
    let mut name = [0u16; 256];
    if RegEnumKeyW(key, i, name.as_mut_ptr(), 256) != 0 {
      break;
    }
    let path = format!("{root}\\{}", info::string(&name));
    let (mut luid, mut level) = (0u64, 0u32);
    if machine(&path, w!("AdapterLuid"), RRF_RT_REG_QWORD, &mut luid)
      && luid == ((id.HighPart as u32 as u64) << 32 | id.LowPart as u64)
      && (machine(
        &path,
        w!("MaxD3D12FeatureLevel"),
        RRF_RT_REG_DWORD,
        &mut level,
      ) || machine(
        &path,
        w!("MaxD3D11FeatureLevel"),
        RRF_RT_REG_DWORD,
        &mut level,
      ))
    {
      found = Some(format!("{}_{}", level >> 12, level >> 8 & 15));
      break;
    }
  }
  RegCloseKey(key);
  found
}

unsafe fn displays(adapter: &str) -> Vec<String> {
  let mut lines = vec![];
  let mut d: DISPLAY_DEVICEW = zeroed();
  d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
  for i in 0..32 {
    if EnumDisplayDevicesW(null(), i, &mut d, 0) == 0 {
      break;
    }
    let mut mode: DEVMODEW = zeroed();
    mode.dmSize = size_of::<DEVMODEW>() as u16;
    if d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0
      && info::string(&d.DeviceString) == adapter
      && EnumDisplaySettingsW(d.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0
    {
      lines.push(format!(
        "Display {} × {} at {} Hz",
        mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency
      ));
    }
  }
  lines
}

fn cpu_sets() -> (HashMap<String, &'static str>, HashSet<String>, Facts) {
  let mut classes = HashMap::new();
  let mut cores = HashSet::new();
  let mut cpus = vec![];
  unsafe {
    let mut len = 0;
    GetSystemCpuSetInformation(null_mut(), 0, &mut len, null_mut(), 0);
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    if len > 0
      && GetSystemCpuSetInformation(buf.as_mut_ptr().cast(), len, &mut len, null_mut(), 0) != 0
    {
      let mut pos = 0;
      while pos + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= len as usize {
        let info = buf
          .as_ptr()
          .cast::<u8>()
          .add(pos)
          .cast::<SYSTEM_CPU_SET_INFORMATION>()
          .read_unaligned();
        if info.Size == 0 {
          break;
        }
        if info.Type == CpuSetInformation {
          cpus.push(info.Anonymous.CpuSet);
        }
        pos += info.Size as usize;
      }
    }
  }
  let max = cpus.iter().map(|c| c.EfficiencyClass).max();
  let hybrid = cpus.iter().any(|c| Some(c.EfficiencyClass) != max);
  // Windows gives both kinds of efficiency core the same class; the low-power ones
  // sit apart from the performance cores' last-level cache.
  let near: HashSet<_> = cpus
    .iter()
    .filter(|c| Some(c.EfficiencyClass) == max)
    .map(|c| (c.Group, c.LastLevelCacheIndex))
    .collect();
  let (mut low_power, mut ordinary) = (HashSet::new(), false);
  for c in cpus {
    cores.insert((c.Group, c.CoreIndex));
    let class = if !hybrid {
      "CPU"
    } else if Some(c.EfficiencyClass) == max {
      "P"
    } else {
      "E"
    };
    let name = format!("{},{}", c.Group, c.LogicalProcessorIndex);
    if class == "E" {
      if near.contains(&(c.Group, c.LastLevelCacheIndex)) {
        ordinary = true;
      } else {
        low_power.insert(name.clone());
      }
    }
    classes.insert(name, class);
  }
  // With one kind of efficiency core there is nothing to tell apart.
  if !ordinary {
    low_power.clear();
  }
  let facts = if classes.is_empty() {
    vec![]
  } else {
    vec![
      ("Cores", cores.len().to_string()),
      ("Logical processors", classes.len().to_string()),
    ]
  };
  (classes, low_power, facts)
}

// SMBIOS Type 17 memory devices. Firmware tables can end midway through a record.
fn modules(mut data: &[u8]) -> Vec<String> {
  let mut lines = vec![];
  let mut slots = 0;
  // Facts that every module often shares are listed once.
  let mut kinds: Vec<String> = vec![];
  let mut most = 0;
  while data.len() >= 4 && data[0] != 127 {
    let size = data[1] as usize;
    if size < 4 || size > data.len() {
      break;
    }
    let strings = &data[size..];
    let Some(end) = strings.windows(2).position(|w| w == [0, 0]) else {
      break;
    };
    if data[0] == 16 && size >= 15 {
      let kb = u32::from_le_bytes(data[7..11].try_into().unwrap());
      most += match kb {
        0x80000000 if size >= 23 => u64::from_le_bytes(data[15..23].try_into().unwrap()),
        0x80000000 => 0,
        n => n as u64 * 1024,
      };
    }
    if data[0] == 17 && size >= 21 {
      slots += 1;
      let field = |i: usize| {
        let Some(index) = data[i].checked_sub(1) else {
          return "";
        };
        strings[..end]
          .split(|&n| n == 0)
          .nth(index as usize)
          .and_then(|s| std::str::from_utf8(s).ok())
          .unwrap_or("")
          .trim()
      };
      let word = |i| u16::from_le_bytes([data[i], data[i + 1]]);
      let cap = word(12);
      if cap != 0 {
        let capacity = match cap {
          0xffff => None,
          0x7fff if size >= 32 => Some(
            (u32::from_le_bytes(data[28..32].try_into().unwrap()) & 0x7fffffff) as f64 * 1048576.,
          ),
          0x7fff => None,
          n if n & 0x8000 != 0 => Some((n & 0x7fff) as f64 * 1024.),
          n => Some(n as f64 * 1048576.),
        };
        let kind = match data[18] {
          24 => "DDR3",
          26 => "DDR4",
          30 => "LPDDR4",
          34 => "DDR5",
          35 => "LPDDR5",
          _ => "RAM",
        };
        let speed = if size >= 34 {
          word(32)
        } else if size >= 23 {
          word(21)
        } else {
          0
        };
        let rate = if matches!(speed, 0 | 65535) {
          String::new()
        } else {
          format!("{speed} MT/s")
        };
        let vendor = if size >= 27 { field(23) } else { "" };
        lines.push(format!(
          "{}    {} {kind}    {rate}    {vendor}",
          field(16),
          metric(1, capacity)
        ));
        let mut kind = vec![];
        match data[14] {
          9 => kind.push("DIMM".into()),
          13 => kind.push("SODIMM".into()),
          5 | 11 | 16 => kind.push("Onboard".into()),
          _ => {}
        }
        if size >= 28 && data[27] & 15 != 0 {
          kind.push(match data[27] & 15 {
            1 => "1 rank".into(),
            n => format!("{n} ranks"),
          });
        }
        let (total, width) = (word(8), word(10));
        if !matches!(width, 0 | 65535) {
          let ecc = total != 65535 && total > width;
          kind.push(format!("{width}-bit{}", if ecc { " with ECC" } else { "" }));
        }
        if size >= 40 && word(38) != 0 {
          kind.push(format!("{} V", word(38) as f64 / 1000.));
        }
        if size >= 34 && !matches!(word(21), 0 | 65535) && word(21) != speed {
          kind.push(format!("rated {} MT/s", word(21)));
        }
        let kind = kind.join(" · ");
        if !kind.is_empty() && !kinds.contains(&kind) {
          kinds.push(kind);
        }
      }
    }
    data = &strings[end + 2..];
  }
  if slots > 0 {
    lines.insert(
      0,
      format!(
        "Firmware reports {} of {slots} memory devices populated",
        lines.len()
      ),
    );
  }
  lines.extend(kinds);
  if most > 0 {
    lines.push(format!("Supports up to {}", metric(1, Some(most as f64))));
  }
  lines
}

// IOCTL_STORAGE_QUERY_PROPERTY is read-only and requires no new privileges.
unsafe fn nvme_health(handle: HANDLE, lines: &mut Vec<String>, heat: &mut Option<f64>) -> bool {
  use windows_sys::Win32::Storage::Nvme::*;
  const SIZE: usize =
    size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() + size_of::<NVME_HEALTH_INFO_LOG>();
  let mut block = [0u32; SIZE / 4];
  let size = size_of_val(&block) as u32;
  let mut len = 0;
  block[0] = StorageDeviceProtocolSpecificProperty as u32;
  block[1] = PropertyStandardQuery as u32;
  let base = block.as_mut_ptr();
  let protocol = &mut *base.add(2).cast::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
  protocol.ProtocolType = ProtocolTypeNvme;
  protocol.DataType = NVMeDataTypeLogPage as u32;
  protocol.ProtocolDataRequestValue = NVME_LOG_PAGE_HEALTH_INFO as u32;
  protocol.ProtocolDataOffset = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32;
  protocol.ProtocolDataLength = size_of::<NVME_HEALTH_INFO_LOG>() as u32;
  if DeviceIoControl(
    handle,
    IOCTL_STORAGE_QUERY_PROPERTY,
    base.cast(),
    size,
    base.cast(),
    size,
    &mut len,
    null_mut(),
  ) == 0
    || len != size
  {
    return false;
  }
  let desc = &*base.cast::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>();
  if desc.Size != size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() as u32
    || desc.ProtocolSpecificData.ProtocolDataOffset
      != size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32
    || desc.ProtocolSpecificData.ProtocolDataLength != size_of::<NVME_HEALTH_INFO_LOG>() as u32
  {
    return false;
  }
  let log = base
    .cast::<u8>()
    .add(desc.Size as usize)
    .cast::<NVME_HEALTH_INFO_LOG>()
    .read_unaligned();
  let warn = log.CriticalWarning.AsUchar;
  let status = if warn == 0 {
    "No critical warnings".into()
  } else {
    format!("Critical warning 0x{warn:02x}")
  };
  lines.push(format!(
    "NVMe SMART    {status}    Life used {}%    Spare {}%",
    log.PercentageUsed, log.AvailableSpare
  ));
  let temp = u16::from_le_bytes(log.Temperature);
  if temp > 0 && temp != u16::MAX {
    *heat = Some(temp as f64 - 273.);
  }
  lines.push(format!(
    "Media errors {}    Unsafe shutdowns {}    Power-on hours {}",
    u128::from_le_bytes(log.MediaErrors),
    u128::from_le_bytes(log.UnsafeShutdowns),
    u128::from_le_bytes(log.PowerOnHours)
  ));
  true
}

fn disk_info(index: u32) -> (Vec<String>, Option<f64>) {
  let mut lines = vec![];
  let mut heat = None;
  unsafe {
    let path = info::wide(&format!("\\\\.\\PhysicalDrive{index}"));
    let raw = CreateFileW(
      path.as_ptr(),
      0,
      FILE_SHARE_READ | FILE_SHARE_WRITE,
      null(),
      OPEN_EXISTING,
      0,
      null_mut(),
    );
    if raw == INVALID_HANDLE_VALUE {
      return (vec!["Device identity and health unavailable".into()], heat);
    }
    let handle = info::Handle(raw);
    let query: STORAGE_PROPERTY_QUERY = zeroed();
    let mut buf = [0u32; 1024];
    let mut len = 0;
    if DeviceIoControl(
      handle.0,
      IOCTL_STORAGE_QUERY_PROPERTY,
      (&query as *const STORAGE_PROPERTY_QUERY).cast(),
      size_of::<STORAGE_PROPERTY_QUERY>() as u32,
      buf.as_mut_ptr().cast(),
      4096,
      &mut len,
      null_mut(),
    ) != 0
      && len as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>()
    {
      let desc = &*buf.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>();
      let raw = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len.min(4096) as usize);
      let field = |offset: u32| {
        if offset == 0 {
          String::new()
        } else {
          let s = raw
            .get(offset as usize..)
            .unwrap_or_default()
            .split(|&b| b == 0)
            .next()
            .unwrap_or_default();
          String::from_utf8_lossy(s).trim().to_owned()
        }
      };
      let bus = [
        (BusTypeUsb, "USB"),
        (BusTypeNvme, "NVMe"),
        (BusTypeSata, "SATA"),
        (BusTypeRAID, "RAID"),
      ]
      .into_iter()
      .find(|(id, _)| *id == desc.BusType)
      .map_or("Disk", |(_, label)| label);
      lines.push(format!(
        "{} {}    {bus}    {}",
        field(desc.VendorIdOffset),
        field(desc.ProductIdOffset),
        if desc.RemovableMedia != 0 {
          "Removable"
        } else {
          "Fixed"
        }
      ));
      if desc.BusType == BusTypeNvme && nvme_health(handle.0, &mut lines, &mut heat) {
        return (lines, heat);
      }
    }
    let mut health: STORAGE_PREDICT_FAILURE = zeroed();
    let status = if DeviceIoControl(
      handle.0,
      IOCTL_STORAGE_PREDICT_FAILURE,
      null(),
      0,
      (&mut health as *mut STORAGE_PREDICT_FAILURE).cast(),
      size_of::<STORAGE_PREDICT_FAILURE>() as u32,
      &mut len,
      null_mut(),
    ) == 0
      || len < 4
    {
      "Unavailable"
    } else if health.PredictFailure != 0 {
      "Warning · failure predicted"
    } else {
      "No failure predicted"
    };
    lines.push(format!("SMART failure prediction    {status}"));
  }
  (lines, heat)
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn firmware_stops_at_malformed_records() {
    assert!(modules(&[17, 0, 0, 0]).is_empty());
    let mut data = vec![0u8; 34];
    data[0] = 17;
    data[1] = 34;
    data[13] = 32;
    data[16] = 1;
    data[18] = 34;
    assert!(modules(&data).is_empty());
    data.extend_from_slice(b"Bank A\0\0");
    assert_eq!(modules(&data)[1].trim(), "Bank A    8.0 GB DDR5");
  }
  #[test]
  fn shared_module_facts_are_listed_once() {
    let mut board = vec![0u8; 23];
    (board[0], board[1]) = (16, 23);
    board[7..11].copy_from_slice(&(64u32 << 20).to_le_bytes());
    let mut data = vec![0u8; 40];
    (data[0], data[1]) = (17, 40);
    (data[8], data[10], data[13], data[14]) = (72, 64, 32, 13);
    (data[16], data[18], data[27]) = (1, 34, 2);
    data[21..23].copy_from_slice(&5600u16.to_le_bytes());
    data[32..34].copy_from_slice(&4800u16.to_le_bytes());
    data[38..40].copy_from_slice(&1100u16.to_le_bytes());
    data.extend_from_slice(b"Bank A\0\0");
    let table = [&board[..], b"\0\0", &data, &data].concat();
    let lines = modules(&table);
    assert_eq!(
      lines[3..],
      [
        "SODIMM · 2 ranks · 64-bit with ECC · 1.1 V · rated 5600 MT/s",
        "Supports up to 64.0 GB"
      ]
    );
  }
}
