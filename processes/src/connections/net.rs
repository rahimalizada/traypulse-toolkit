use super::*;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV6};
use windows_sys::Win32::{
  NetworkManagement::IpHelper::*,
  Networking::WinSock::{AF_INET, AF_INET6},
  System::{Threading::IsProcessCritical, WindowsProgramming::SYSTEM_PROCESS_INFORMATION},
};

fn v4(ip: u32, port: u32) -> SocketAddr {
  SocketAddr::from((Ipv4Addr::from(ip.to_ne_bytes()), u16::from_be(port as u16)))
}
fn v6(ip: [u8; 16], scope: u32, port: u32) -> SocketAddr {
  SocketAddr::V6(SocketAddrV6::new(
    Ipv6Addr::from(ip),
    u16::from_be(port as u16),
    0,
    u32::from_be(scope),
  ))
}

#[derive(Default)]
pub struct Reader {
  buffer: Vec<u64>,
  owners: HashMap<browser::Key, Arc<App>>,
}
// Windows returns a DWORD count followed by a naturally aligned array.
// All four OWNER_MODULE layouts include a 64-bit creation timestamp.
fn table(buffer: &mut Vec<u64>, kind: usize, rows: &mut Vec<Endpoint>) -> Result<(), u32> {
  let family = if kind == 1 || kind == 3 {
    AF_INET
  } else {
    AF_INET6
  } as u32;
  loop {
    let mut size = (buffer.len() * 8) as u32;
    let ptr = buffer.as_mut_ptr().cast();
    let code = unsafe {
      if kind <= 2 {
        GetExtendedTcpTable(ptr, &mut size, 0, family, TCP_TABLE_OWNER_MODULE_ALL, 0)
      } else {
        GetExtendedUdpTable(ptr, &mut size, 0, family, UDP_TABLE_OWNER_MODULE, 0)
      }
    };
    if code == ERROR_INSUFFICIENT_BUFFER {
      buffer.resize(size as usize / 8 + 512, 0);
      continue;
    }
    if code != 0 {
      return Err(code);
    }
    break;
  }
  let count = buffer[0] as u32 as usize;
  macro_rules! read {
    ($ty:ty,$r:ident,$local:expr,$remote:expr,$state:expr) => {{
      let offset = size_of::<u32>().next_multiple_of(std::mem::align_of::<$ty>());
      if count > (buffer.len() * 8 - offset) / size_of::<$ty>() {
        return Err(ERROR_INVALID_DATA);
      }
      let slice = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().byte_add(offset).cast::<$ty>(), count)
      };
      rows.extend(slice.iter().map(|$r| Endpoint {
        local: $local,
        remote: $remote,
        state: $state,
        pid: $r.dwOwningPid,
        created: $r.liCreateTimestamp,
      }));
    }};
  }
  match kind {
    1 => read!(
      MIB_TCPROW_OWNER_MODULE,
      r,
      v4(r.dwLocalAddr, r.dwLocalPort),
      (r.dwState != 2).then(|| v4(r.dwRemoteAddr, r.dwRemotePort)),
      r.dwState
    ),
    2 => read!(
      MIB_TCP6ROW_OWNER_MODULE,
      r,
      v6(r.ucLocalAddr, r.dwLocalScopeId, r.dwLocalPort),
      (r.dwState != 2).then(|| v6(r.ucRemoteAddr, r.dwRemoteScopeId, r.dwRemotePort)),
      r.dwState
    ),
    3 => read!(
      MIB_UDPROW_OWNER_MODULE,
      r,
      v4(r.dwLocalAddr, r.dwLocalPort),
      None,
      0
    ),
    _ => read!(
      MIB_UDP6ROW_OWNER_MODULE,
      r,
      v6(r.ucLocalAddr, r.dwLocalScopeId, r.dwLocalPort),
      None,
      0
    ),
  }
  Ok(())
}

fn resolve(pid: u32, name: String) -> App {
  let path = sample::path(pid).unwrap_or_default();
  let mut label = name.clone();
  let icon = if path.is_empty() || path.starts_with(r"\\") {
    None
  } else {
    let [description, _, _] = info::version(&path);
    if !description.is_empty() {
      label = description
    }
    Some(sample::extract_icon(&path))
  };
  App {
    group: if path.is_empty() {
      name.to_lowercase()
    } else {
      path.to_lowercase()
    },
    name,
    label,
    icon,
  }
}
impl Reader {
  fn owners(&mut self, ids: &mut HashMap<u32, Owner>) -> Option<()> {
    unsafe { sample::query_processes(&mut self.buffer)? }
    let mut old = std::mem::take(&mut self.owners);
    let mut offset = 0;
    loop {
      let p = unsafe {
        &*self
          .buffer
          .as_ptr()
          .byte_add(offset)
          .cast::<SYSTEM_PROCESS_INFORMATION>()
      };
      let pid = p.UniqueProcessId as u32;
      if let Some(owner) = ids.get_mut(&pid) {
        let key = (
          pid,
          i64::from_ne_bytes(p.Reserved1[24..32].try_into().unwrap()),
        );
        let app = old.remove(&key).unwrap_or_else(|| {
          let name = if p.ImageName.Buffer.is_null() {
            format!("PID {pid}")
          } else {
            String::from_utf16_lossy(unsafe {
              std::slice::from_raw_parts(p.ImageName.Buffer, p.ImageName.Length as usize / 2)
            })
          };
          Arc::new(resolve(pid, name))
        });
        owner.started = key.1;
        owner.session = p.SessionId;
        owner.app = app.clone();
        self.owners.insert(key, app);
      }
      if p.NextEntryOffset == 0 {
        break;
      }
      offset += p.NextEntryOffset as usize;
    }
    Some(())
  }
  pub fn collect(&mut self, job: Option<Job>) -> Snapshot {
    let mut notice = match job {
      Some(Job::Close(id)) => self.close(id).unwrap_or_else(|e| e),
      Some(Job::End(key, session)) => {
        let p = Process {
          pid: key.0,
          started: key.1,
          session,
          ..Default::default()
        };
        if unsafe { tools::apply_control(&p, 47) } {
          "Process ended.".into()
        } else {
          "Process exited, protected or access denied.".into()
        }
      }
      None => String::new(),
    };
    let mut endpoints = Vec::new();
    if self.buffer.is_empty() {
      self.buffer.resize(8192, 0)
    }
    for (i, protocol) in PROTOCOLS.iter().enumerate().skip(1) {
      if let Err(code) = table(&mut self.buffer, i, &mut endpoints) {
        notice.push_str(&format!(" {} unavailable ({code}).", protocol))
      }
    }
    let mut owners = HashMap::new();
    for e in &endpoints {
      if e.pid != 0 {
        owners.entry(e.pid).or_insert_with(Owner::default);
      }
    }
    if self.owners(&mut owners).is_none() {
      notice.push_str(" Process inventory unavailable.")
    }
    let unowned = App::placeholder("Unowned");
    let exited = App::placeholder("Exited");
    let rows = endpoints
      .into_iter()
      .map(|e| {
        let owner = owners
          .get(&e.pid)
          .filter(|o| o.started > 0 && (e.created <= 0 || o.started <= e.created));
        let app = owner
          .map(|o| &o.app)
          .unwrap_or(if e.pid == 0 { &unowned } else { &exited })
          .clone();
        RowData::new(
          e,
          owner.map_or(0, |o| o.started),
          owner.map_or(u32::MAX, |o| o.session),
          app,
        )
      })
      .collect();
    Snapshot {
      rows,
      notice,
      status: services::system_status(),
    }
  }
  pub(super) fn close(&mut self, id: Identity) -> Result<String, String> {
    let (e, started) = id;
    if !e.supported() || started <= 0 {
      return Err(UNSUPPORTED.into());
    }
    let handle = info::open((e.pid, started), 0).ok_or("Owner changed or access denied.")?;
    let mut critical = 1;
    if unsafe { IsProcessCritical(handle.0, &mut critical) } == 0 || critical != 0 {
      return Err("Protected process. Connection left open.".into());
    }
    let mut current = Vec::new();
    table(&mut self.buffer, 1, &mut current).map_err(|_| "Could not verify the connection.")?;
    // SetTcpEntry accepts only the four addresses/ports, not the owner.
    // Refuse ambiguous tuples as well as recycled connections.
    let mut candidates = current
      .iter()
      .filter(|r| r.local == e.local && r.remote == e.remote);
    if candidates.next() != Some(&e) || candidates.next().is_some() {
      return Err("Connection changed or closed. Refresh and try again.".into());
    }
    let (SocketAddr::V4(local), Some(SocketAddr::V4(remote))) = (e.local, e.remote) else {
      return Err(UNSUPPORTED.into());
    };
    let row = MIB_TCPROW_LH {
      Anonymous: MIB_TCPROW_LH_0 {
        State: MIB_TCP_STATE_DELETE_TCB,
      },
      dwLocalAddr: u32::from_ne_bytes(local.ip().octets()),
      dwLocalPort: local.port().to_be() as u32,
      dwRemoteAddr: u32::from_ne_bytes(remote.ip().octets()),
      dwRemotePort: remote.port().to_be() as u32,
    };
    match unsafe { SetTcpEntry(&row) } {
      0 => Ok("Connection closed.".into()),
      // SetTcpEntry returns 317 for an unelevated process.
      ERROR_ACCESS_DENIED | ERROR_MR_MID_NOT_FOUND => Err(
        "Access denied. Windows requires administrator rights and may protect this endpoint."
          .into(),
      ),
      code => Err(format!(
        "Could not close connection · {}",
        std::io::Error::from_raw_os_error(code as i32)
      )),
    }
  }
}
