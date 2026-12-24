//! Real-time byte counters only. Never collect endpoints, filenames or payloads.
use super::*;
use std::{
  collections::HashMap,
  sync::{Arc, Mutex},
  thread::JoinHandle,
};
use windows_sys::{core::GUID, Win32::System::Diagnostics::Etw::*};

#[derive(Default)]
struct Counts {
  disk: HashMap<u32, [u64; 4]>,
  net: HashMap<u32, [u64; 2]>,
}

fn same(a: GUID, b: GUID) -> bool {
  a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

impl Counts {
  fn record(&mut self, provider: GUID, op: u8, small: bool, data: &[u8]) {
    let word = |offset: usize| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
    // DiskIo_TypeGroup1 ends with the issuing TID following two pointers.
    if same(provider, DiskIoGuid) && matches!(op, 10 | 11) {
      let offset = if small { 40 } else { 48 };
      if data.len() < offset + 4 {
        return;
      }
      let thread = word(offset);
      if thread == u32::MAX || thread == 0 {
        return;
      }
      let entry = self.disk.entry(thread).or_default();
      let i = (op - 10) as usize;
      entry[i] += u64::from(word(8));
      entry[i + 2] += 1;
    } else if (same(provider, TcpIpGuid) || same(provider, UdpIpGuid))
      && matches!(op, 10 | 11 | 26 | 27)
      && data.len() >= 8
    {
      // IPv4 and IPv6 send/receive events start with PID and size.
      self.net.entry(word(0)).or_default()[usize::from(op.is_multiple_of(2))] += u64::from(word(4));
    }
  }
}
unsafe extern "system" fn event(record: *mut EVENT_RECORD) {
  let r = &*record;
  if r.UserData.is_null() || r.UserContext.is_null() {
    return;
  }
  let h = &r.EventHeader;
  if !matches!(h.EventDescriptor.Opcode, 10 | 11 | 26 | 27) {
    return;
  }
  if let Ok(mut counter) = (&*r.UserContext.cast::<Mutex<Counts>>()).lock() {
    counter.record(
      h.ProviderId,
      h.EventDescriptor.Opcode,
      h.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0,
      std::slice::from_raw_parts(r.UserData.cast(), r.UserDataLength as usize),
    );
  }
}

#[repr(C)]
struct Properties {
  raw: EVENT_TRACE_PROPERTIES,
  name: [u16; 128],
}

/// True when `mask` holds a column that only a trace can fill.
pub fn needed(mask: u128) -> bool {
  (mask >> 66) & 2047 != 0
}

pub struct Trace {
  controller: CONTROLTRACE_HANDLE,
  consumer: PROCESSTRACE_HANDLE,
  counts: Arc<Mutex<Counts>>,
  worker: Option<JoinHandle<()>>,
  totals: HashMap<browser::Key, [u64; 4]>,
  lost: u32,
}
impl Trace {
  pub fn start() -> Result<Self, u32> {
    unsafe {
      let mut p: Properties = zeroed();
      // Simultaneous windows, elevated and not, must not control each other's sessions.
      let pid = std::process::id();
      let mut name = info::wide(&format!("TrayPulse.Processes.Activity.{pid}"));
      p.raw.Wnode.BufferSize = size_of::<Properties>() as u32;
      p.raw.Wnode.Guid = GUID::from_u128(0x64bc5082_32d8_4c6e_973c_260e00000000 | u128::from(pid));
      p.raw.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
      p.raw.Wnode.ClientContext = 1;
      p.raw.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
      p.raw.LogFileMode = EVENT_TRACE_REAL_TIME_MODE
        | EVENT_TRACE_SYSTEM_LOGGER_MODE
        | EVENT_TRACE_NO_PER_PROCESSOR_BUFFERING;
      p.raw.EnableFlags = EVENT_TRACE_FLAG_DISK_IO | EVENT_TRACE_FLAG_NETWORK_TCPIP;
      p.raw.BufferSize = 32;
      p.raw.MinimumBuffers = 4;
      p.raw.MaximumBuffers = 16;
      p.raw.FlushTimer = 1;
      let mut controller = zeroed();
      let status = StartTraceW(&mut controller, name.as_ptr(), &mut p.raw);
      if status != 0 {
        return Err(status);
      }
      let mut session = Self {
        controller,
        consumer: PROCESSTRACE_HANDLE { Value: u64::MAX },
        counts: Arc::default(),
        worker: None,
        totals: HashMap::new(),
        lost: 0,
      };
      let mut log: EVENT_TRACE_LOGFILEW = zeroed();
      log.LoggerName = name.as_mut_ptr();
      log.Anonymous1.ProcessTraceMode =
        PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
      log.Anonymous2.EventRecordCallback = Some(event);
      log.Context = Arc::as_ptr(&session.counts).cast_mut().cast();
      let handle = OpenTraceW(&mut log);
      if handle.Value == u64::MAX {
        return Err(GetLastError());
      }
      session.consumer = handle;
      session.worker = Some(
        std::thread::Builder::new()
          .name("activity".into())
          .spawn(move || {
            ProcessTrace(&handle, 1, null(), null());
          })
          .map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?,
      );
      Ok(session)
    }
  }
  pub fn read(&mut self, rows: &mut [Process], threads: &HashMap<u32, usize>, seconds: f64) {
    if self.worker.as_ref().is_none_or(|t| t.is_finished()) {
      return;
    }
    let mut props: Properties = unsafe { zeroed() };
    props.raw.Wnode.BufferSize = size_of::<Properties>() as u32;
    if unsafe {
      ControlTraceW(
        self.controller,
        null(),
        &mut props.raw,
        EVENT_TRACE_CONTROL_QUERY,
      )
    } != 0
    {
      return;
    }
    let lost = props
      .raw
      .EventsLost
      .saturating_add(props.raw.RealTimeBuffersLost);
    let ok = self.lost == lost;
    self.lost = lost;
    let Ok(mut buffer) = self.counts.lock() else {
      return;
    };
    let mut counts = std::mem::take(&mut *buffer);
    drop(buffer);
    let mut disk = vec![[0u64; 4]; rows.len()];
    for (tid, delta) in counts.disk {
      if let Some(&i) = threads.get(&tid) {
        for (n, value) in disk[i].iter_mut().zip(delta) {
          *n += value;
        }
      }
    }
    let mut next = HashMap::with_capacity(rows.len());
    for (p, delta) in rows.iter_mut().zip(disk) {
      let old = self.totals.get(&p.key());
      let mut totals = old.copied().unwrap_or_default();
      for j in 0..4 {
        totals[j] += delta[j];
        if old.is_some() && ok {
          p.activity[j] = Some(delta[j] as f64 / seconds);
          p.activity[4 + j] = Some(totals[j] as f64);
        }
      }
      next.insert(p.key(), totals);
      if old.is_some() && ok {
        let [rx, tx] = counts.net.remove(&p.pid).unwrap_or_default();
        p.activity[8] = Some((rx + tx) as f64 / seconds);
        p.activity[9] = Some(rx as f64 / seconds);
        p.activity[10] = Some(tx as f64 / seconds);
      }
    }
    self.totals = next;
  }
}
impl Drop for Trace {
  fn drop(&mut self) {
    unsafe {
      let mut p: Properties = zeroed();
      p.raw.Wnode.BufferSize = size_of::<Properties>() as u32;
      ControlTraceW(
        self.controller,
        null(),
        &mut p.raw,
        EVENT_TRACE_CONTROL_STOP,
      );
      if self.consumer.Value != u64::MAX {
        CloseTrace(self.consumer);
      }
      if let Some(worker) = self.worker.take() {
        let _ = worker.join();
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn counts_only_attributable_read_write_send_receive() {
    let mut c = Counts::default();
    let mut data = [0u8; 52];
    data[8..12].copy_from_slice(&4096u32.to_le_bytes());
    data[48..].copy_from_slice(&42u32.to_le_bytes());
    c.record(DiskIoGuid, 10, false, &data);
    c.record(DiskIoGuid, 11, false, &data[..32]);
    assert_eq!(c.disk[&42], [4096, 0, 1, 0]);
    let data = [7, 0, 0, 0, 128, 0, 0, 0];
    for op in [10, 26, 11, 12] {
      c.record(TcpIpGuid, op, false, &data);
    }
    c.record(UdpIpGuid, 27, false, &data);
    assert_eq!(c.net[&7], [256, 256]);
  }
}
