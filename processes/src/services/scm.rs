//! Local Service Control Manager access, confined to the companion's worker.
use super::*;
use std::{
  collections::HashMap,
  time::{Duration, Instant},
};
use windows_sys::Win32::System::Registry::*;

struct Handle(SC_HANDLE);
impl Handle {
  fn checked(raw: SC_HANDLE) -> Result<Self, u32> {
    if raw.is_null() {
      Err(unsafe { GetLastError() })
    } else {
      Ok(Self(raw))
    }
  }
  fn manager() -> Result<Self, u32> {
    Self::checked(unsafe {
      OpenSCManagerW(
        null(),
        null(),
        SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
      )
    })
  }
  fn open(&self, name: &str, rights: u32) -> Result<Self, u32> {
    Self::checked(unsafe { OpenServiceW(self.0, info::wide(name).as_ptr(), rights) })
  }
  fn status(&self) -> Result<SERVICE_STATUS_PROCESS, u32> {
    unsafe {
      let mut s = zeroed::<SERVICE_STATUS_PROCESS>();
      check(QueryServiceStatusEx(
        self.0,
        SC_STATUS_PROCESS_INFO,
        (&mut s as *mut SERVICE_STATUS_PROCESS).cast(),
        size_of_val(&s) as u32,
        &mut 0,
      ))?;
      Ok(s)
    }
  }
  fn setting(&self, field: u32) -> Option<u32> {
    let mut n = 0u32;
    let ok = unsafe { QueryServiceConfig2W(self.0, field, (&mut n as *mut u32).cast(), 4, &mut 0) };
    (ok != 0).then_some(n)
  }
  fn metadata(&self, name: &str) -> Result<Meta, u32> {
    unsafe {
      let mut data = [0u64; 1024];
      let len = size_of_val(&data) as u32;
      let ptr = data.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
      check(QueryServiceConfigW(self.0, ptr, len, &mut 0))?;
      let start = (*ptr).dwStartType;
      let path = wide_string((*ptr).lpBinaryPathName);
      let account = wide_string((*ptr).lpServiceStartName);
      let mut dependencies = vec![];
      let mut dep = (*ptr).lpDependencies;
      while !dep.is_null() && *dep != 0 {
        dependencies.push(wide_string(dep));
        while *dep != 0 {
          dep = dep.add(1);
        }
        dep = dep.add(1);
      }
      let delayed = self.setting(SERVICE_CONFIG_DELAYED_AUTO_START_INFO);
      let protected = self.setting(SERVICE_CONFIG_LAUNCH_PROTECTED);
      let description = if QueryServiceConfig2W(
        self.0,
        SERVICE_CONFIG_DESCRIPTION,
        data.as_mut_ptr().cast(),
        len,
        &mut 0,
      ) != 0
      {
        wide_string((*data.as_ptr().cast::<SERVICE_DESCRIPTIONW>()).lpDescription)
          .replace(['\r', '\n', '\t'], " ")
      } else {
        String::new()
      };
      let key = info::wide(&format!("SYSTEM\\CurrentControlSet\\Services\\{name}"));
      let packaged = path.to_ascii_lowercase().contains("\\windowsapps\\")
        || [w!("PackageFullName"), w!("PackageFamilyName")]
          .into_iter()
          .any(|value| {
            RegGetValueW(
              HKEY_LOCAL_MACHINE,
              key.as_ptr(),
              value,
              RRF_RT_REG_SZ,
              null_mut(),
              null_mut(),
              &mut 0,
            ) == ERROR_SUCCESS
          });
      Ok(Meta {
        start,
        delayed,
        protected,
        path,
        account,
        description,
        dependencies,
        packaged,
      })
    }
  }
  fn no_dependents(&self) -> Result<(), u32> {
    unsafe {
      let mut count = 0;
      if EnumDependentServicesW(self.0, SERVICE_ACTIVE, null_mut(), 0, &mut 0, &mut count) == 0 {
        let code = GetLastError();
        if code != ERROR_MORE_DATA {
          return Err(code);
        }
      } else if count == 0 {
        return Ok(());
      }
      Err(ERROR_DEPENDENT_SERVICES_RUNNING)
    }
  }
  fn set_start(&self, old: &Meta, start: u32, delay: bool) -> Result<(), u32> {
    let basic = |value| unsafe {
      check(ChangeServiceConfigW(
        self.0,
        SERVICE_NO_CHANGE,
        value,
        SERVICE_NO_CHANGE,
        null(),
        null(),
        null_mut(),
        null(),
        null(),
        null(),
        null(),
      ))
    };
    if start != old.start {
      basic(start)?;
    }
    if start == SERVICE_AUTO_START && old.delayed != Some(delay as u32) {
      let d = SERVICE_DELAYED_AUTO_START_INFO {
        fDelayedAutostart: delay as i32,
      };
      if let Err(code) = unsafe {
        check(ChangeServiceConfig2W(
          self.0,
          SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
          (&d as *const SERVICE_DELAYED_AUTO_START_INFO).cast(),
        ))
      } {
        if start != old.start && basic(old.start).is_err() {
          return Err(ERROR_PARTIAL_COPY);
        }
        return Err(code);
      }
    }
    Ok(())
  }
}
impl Drop for Handle {
  fn drop(&mut self) {
    unsafe {
      CloseServiceHandle(self.0);
    }
  }
}
unsafe fn wide_string(s: *const u16) -> String {
  if s.is_null() {
    return String::new();
  }
  let mut n = 0;
  while *s.add(n) != 0 {
    n += 1;
  }
  String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
}
fn check(result: BOOL) -> Result<(), u32> {
  if result == 0 {
    Err(unsafe { GetLastError() })
  } else {
    Ok(())
  }
}

#[derive(Default)]
pub struct Reader {
  buffer: Vec<u64>,
  cache: HashMap<String, Arc<Meta>>,
  last: Option<Instant>,
}
impl Reader {
  pub fn read(&mut self, force: bool) -> Result<Vec<Service>, u32> {
    let manager = Handle::manager()?;
    if force
      || self
        .last
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
    {
      self.cache.clear();
      self.last = Some(Instant::now());
    }
    self.buffer.resize(32768, 0);
    let mut rows = Vec::with_capacity(self.cache.len().max(256));
    let mut resume = 0;
    loop {
      let mut count = 0;
      let ok = unsafe {
        EnumServicesStatusExW(
          manager.0,
          SC_ENUM_PROCESS_INFO,
          SERVICE_WIN32,
          SERVICE_STATE_ALL,
          self.buffer.as_mut_ptr().cast(),
          size_of_val(&self.buffer[..]) as u32,
          &mut 0,
          &mut count,
          &mut resume,
          null(),
        )
      };
      if ok == 0 {
        let code = unsafe { GetLastError() };
        if code != ERROR_MORE_DATA || count == 0 {
          return Err(code);
        }
      }
      for entry in unsafe {
        std::slice::from_raw_parts(
          self.buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
          count as usize,
        )
      } {
        let name = unsafe { wide_string(entry.lpServiceName) };
        let display = unsafe { wide_string(entry.lpDisplayName) };
        let meta = if let Some(m) = self.cache.get(&name) {
          m.clone()
        } else {
          let m = Arc::new(
            manager
              .open(&name, SERVICE_QUERY_CONFIG)
              .and_then(|s| s.metadata(&name))
              .unwrap_or_default(),
          );
          self.cache.insert(name.clone(), m.clone());
          m
        };
        let s = entry.ServiceStatusProcess;
        rows.push(Service {
          name,
          display,
          meta,
          state: s.dwCurrentState,
          pid: s.dwProcessId,
          stop: s.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0,
        });
      }
      if ok != 0 {
        break;
      }
    }
    Ok(rows)
  }
}

// Open once and revalidate the selected service after confirmation. Do not walk
// the dependency tree stopping other services on the user's behalf.
pub fn execute(item: &Service, action: Action) -> Result<&'static str, u32> {
  let rights = match action {
    Action::Start => SERVICE_START,
    Action::Stop => SERVICE_STOP | SERVICE_ENUMERATE_DEPENDENTS,
    Action::Restart => SERVICE_START | SERVICE_STOP | SERVICE_ENUMERATE_DEPENDENTS,
    Action::Startup(..) => SERVICE_CHANGE_CONFIG,
    Action::Delete => 0x0001_0000 | SERVICE_ENUMERATE_DEPENDENTS,
  };
  let manager = Handle::manager()?;
  let service = manager.open(
    &item.name,
    rights | SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
  )?;
  let config = service.metadata(&item.name)?;
  let status = service.status()?;
  if !item.allowed(action)
    || config != *item.meta
    || status.dwProcessId != item.pid
    || status.dwCurrentState != item.state
    || status.dwServiceType & SERVICE_WIN32 == 0
  {
    return Err(ERROR_RETRY);
  }
  unsafe {
    match action {
      Action::Startup(start, delay) => {
        service.set_start(&config, start, delay)?;
        let new = service.metadata(&item.name)?;
        if new.start != start || (start == SERVICE_AUTO_START && new.delayed != Some(delay as u32))
        {
          return Err(ERROR_RETRY);
        }
        return Ok("Startup type updated");
      }
      Action::Delete => {
        service.no_dependents()?;
        check(DeleteService(service.0))?;
        drop(service);
        return Ok(match manager.open(&item.name, SERVICE_QUERY_STATUS) {
          Err(ERROR_SERVICE_DOES_NOT_EXIST) => "Service deleted",
          _ => "Marked for deletion. Windows removes it after it stops and open handles close.",
        });
      }
      Action::Stop | Action::Restart => {
        service.no_dependents()?;
        check(ControlService(
          service.0,
          SERVICE_CONTROL_STOP,
          &mut zeroed(),
        ))?;
        if action == Action::Stop {
          return Ok("Stop requested");
        }
        let now = Instant::now();
        while service.status()?.dwCurrentState != SERVICE_STOPPED {
          if now.elapsed() > Duration::from_secs(20) {
            return Err(ERROR_TIMEOUT);
          }
          std::thread::sleep(Duration::from_millis(200));
        }
        if service.metadata(&item.name)? != config {
          return Err(ERROR_RETRY);
        }
      }
      Action::Start => {}
    }
    check(StartServiceW(service.0, 0, null()))?;
  }
  Ok("Start requested")
}
