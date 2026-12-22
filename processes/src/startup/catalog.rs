use super::*;
use ::windows::{
  core::{Interface, Result as WinResult, BSTR, HSTRING, VARIANT},
  Data::Xml::Dom::{IXmlNode, XmlDocument},
  Management::Deployment::PackageManager,
  Win32::{
    Foundation::VARIANT_BOOL,
    System::{Com::*, TaskScheduler::*},
  },
};

fn xml(text: &str) -> WinResult<XmlDocument> {
  let doc = XmlDocument::new()?;
  doc.LoadXml(&HSTRING::from(text))?;
  Ok(doc)
}
fn value(node: &IXmlNode, path: &str) -> String {
  node
    .SelectSingleNode(&HSTRING::from(path))
    .and_then(|v| v.InnerText())
    .map(|v| v.to_string())
    .unwrap_or_default()
}
fn manifest(pkg: &::windows::ApplicationModel::Package) -> WinResult<Vec<Entry>> {
  let root = pkg.InstalledPath()?.to_string();
  let path = Path::new(&root).join("AppxManifest.xml");
  let bytes = std::fs::read(path).map_err(|_| ::windows::core::Error::from_win32())?;
  let text = if bytes.starts_with(&[255, 254]) {
    String::from_utf16_lossy(
      &bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect::<Vec<_>>(),
    )
  } else {
    String::from_utf8_lossy(&bytes).into_owned()
  };
  if !text.contains("StartupTask") {
    return Ok(vec![]);
  }
  let doc = xml(text.trim_start_matches('\u{feff}'))?;
  let tasks = doc.SelectNodes(&HSTRING::from("//*[local-name()='StartupTask']"))?;
  let family = pkg.Id()?.FamilyName()?.to_string();
  let mut rows = Vec::new();
  for i in 0..tasks.Length()? {
    let t = tasks.Item(i)?;
    let id = value(&t, "@TaskId");
    if id.is_empty() || id.contains(['\\', '/', '\0']) {
      continue;
    }
    let mut exe = value(&t, "../@Executable");
    if exe.is_empty() {
      exe = value(&t, "ancestor::*[local-name()='Application']/@Executable")
    }
    let enabled = matches!(value(&t, "@Enabled").as_str(), "true" | "1");
    let path = resolve(&exe, &root);
    let mut row = Entry::new(
      Source::Package(family.clone(), enabled),
      &id,
      "App package (current user)",
      State::Unknown,
      path.clone(),
      command(&path.to_string_lossy(), &value(&t, "../@Parameters")),
    );
    if let Ok(name) = pkg.DisplayName() {
      if !name.is_empty() {
        row.name = name.to_string()
      }
    }
    row.publisher = pkg.PublisherDisplayName().unwrap_or_default().to_string();
    rows.push(row);
  }
  Ok(rows)
}
pub(super) fn packages(
  cache: &mut HashMap<String, Vec<Entry>>,
  rows: &mut Vec<Entry>,
) -> WinResult<bool> {
  let mut old = std::mem::take(cache);
  let mut complete = true;
  for pkg in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
    if pkg.IsFramework().unwrap_or(false) || pkg.IsResourcePackage().unwrap_or(false) {
      continue;
    }
    let key = pkg.Id()?.FullName()?.to_string();
    let items = if let Some(items) = old.remove(&key) {
      items
    } else if let Ok(items) = manifest(&pkg) {
      items
    } else {
      complete = false;
      continue;
    };
    for mut r in items.iter().cloned() {
      if let Source::Package(family, default) = &r.source {
        r.state = classic::app_state(family, &r.raw, *default);
      }
      rows.push(r)
    }
    cache.insert(key, items);
  }
  Ok(complete)
}
fn sid() -> String {
  use windows_sys::Win32::Security::{
    Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
  };
  use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
  unsafe {
    let mut token = null_mut();
    let mut buf = [0usize; 96];
    let mut size = 0;
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
      return String::new();
    }
    let ok = GetTokenInformation(
      token,
      TokenUser,
      buf.as_mut_ptr().cast(),
      size_of_val(&buf) as u32,
      &mut size,
    );
    CloseHandle(token);
    let mut ptr = null_mut();
    if ok == 0
      || ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut ptr) == 0
    {
      return String::new();
    }
    let mut n = 0;
    while *ptr.add(n) != 0 {
      n += 1
    }
    let s = info::string(std::slice::from_raw_parts(ptr, n));
    LocalFree(ptr.cast());
    s
  }
}
unsafe fn scheduler() -> WinResult<ITaskService> {
  let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
  let v = VARIANT::default();
  service.Connect(&v, &v, &v, &v)?;
  Ok(service)
}
unsafe fn task_row(task: &IRegisteredTask, user: &str) -> WinResult<Option<Entry>> {
  let state = match task.Enabled() {
    Ok(b) if b.0 != 0 => State::Enabled,
    Ok(_) => State::Disabled,
    Err(_) => State::Unknown,
  };
  parse_task(
    &task.Xml()?.to_string(),
    &task.Path()?.to_string(),
    state,
    user,
  )
}
fn parse_task(text: &str, name: &str, state: State, user: &str) -> WinResult<Option<Entry>> {
  if !text.contains("LogonTrigger") && !text.contains("BootTrigger") {
    return Ok(None);
  }
  let node = xml(text)?.DocumentElement()?.cast::<IXmlNode>()?;
  if node
    .SelectNodes(&HSTRING::from(
      "./*[local-name()='Triggers']/*[local-name()='LogonTrigger' or local-name()='BootTrigger']",
    ))?
    .Length()?
    == 0
  {
    return Ok(None);
  }
  let owner = value(
    &node,
    "./*[local-name()='Principals']/*[local-name()='Principal']/*[local-name()='UserId']",
  );
  let account = format!(
    r"{}\{}",
    std::env::var("USERDOMAIN").unwrap_or_default(),
    std::env::var("USERNAME").unwrap_or_default()
  );
  let location = if !owner.is_empty() && (owner == user || owner.eq_ignore_ascii_case(&account)) {
    "Scheduled task (current user)"
  } else if matches!(
    owner.as_str(),
    "S-1-5-18" | "S-1-5-19" | "S-1-5-20" | "SYSTEM" | "NT AUTHORITY\\SYSTEM"
  ) {
    "Scheduled task (system)"
  } else if owner.is_empty() {
    "Scheduled task (all users)"
  } else {
    "Scheduled task (other user)"
  };

  let actions = node.SelectNodes(&HSTRING::from(
    "./*[local-name()='Actions']/*[local-name()='Exec']",
  ))?;
  let mut path = PathBuf::new();
  let mut commands = Vec::new();
  for i in 0..actions.Length()? {
    let action = actions.Item(i)?;
    let exe = value(&action, "./*[local-name()='Command']");
    if i == 0 {
      path = resolve(
        &exe,
        &value(&action, "./*[local-name()='WorkingDirectory']"),
      )
    }
    commands.push(command(
      &exe,
      &value(&action, "./*[local-name()='Arguments']"),
    ));
  }
  let mut row = Entry::new(
    Source::Task(owner),
    name,
    location,
    state,
    path,
    commands.join(" ; "),
  );
  row.publisher = value(
    &node,
    "./*[local-name()='RegistrationInfo']/*[local-name()='Author']",
  );
  Ok(Some(row))
}
unsafe fn walk(folder: ITaskFolder, user: &str, rows: &mut Vec<Entry>) -> WinResult<bool> {
  let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
  let mut complete = true;
  for i in 1..=tasks.Count()? {
    match tasks
      .get_Item(&VARIANT::from(i))
      .and_then(|t| task_row(&t, user))
    {
      Ok(Some(r)) => rows.push(r),
      Ok(None) => {}
      Err(_) => complete = false,
    }
  }
  let children = folder.GetFolders(0)?;
  for i in 1..=children.Count()? {
    let child = children.get_Item(&VARIANT::from(i))?;
    if !child
      .Path()?
      .to_string()
      .eq_ignore_ascii_case(r"\Microsoft\Windows")
    {
      complete &= walk(child, user, rows).unwrap_or(false)
    }
  }
  Ok(complete)
}
pub(super) fn tasks(rows: &mut Vec<Entry>) -> WinResult<bool> {
  unsafe { walk(scheduler()?.GetFolder(&BSTR::from("\\"))?, &sid(), rows) }
}
pub(super) fn apply(row: &Entry, remove: bool) -> Result<(), String> {
  let (dir, name) = row.raw.rsplit_once('\\').ok_or("Invalid task path")?;
  let run = || unsafe {
    let folder = scheduler()?.GetFolder(&BSTR::from(if dir.is_empty() { "\\" } else { dir }))?;
    let name = BSTR::from(name);
    let task = folder.GetTask(&name)?;
    if task_row(&task, &sid())?
      .as_ref()
      .is_none_or(|r| !r.same(row))
    {
      return Ok(false);
    }
    if remove {
      folder.DeleteTask(&name, 0)?
    } else {
      task.SetEnabled(VARIANT_BOOL(if row.state == State::Enabled {
        0
      } else {
        -1
      }))?
    }
    Ok::<_, ::windows::core::Error>(true)
  };
  if run().map_err(|e| e.to_string())? {
    Ok(())
  } else {
    Err("The task changed. Refresh and try again.".into())
  }
}

#[test]
fn namespaced_task_preserves_owner_working_directory_and_arguments() {
  let _reader = Reader::new();
  let xml = r#"<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
 <Triggers><LogonTrigger/></Triggers><Principals><Principal><UserId>S-1-5-21-1</UserId></Principal></Principals>
 <Actions><Exec><Command>"test.exe"</Command><Arguments>--file "one two"</Arguments><WorkingDirectory>C:\Test Dir</WorkingDirectory></Exec></Actions></Task>"#;
  let task = |xml: &str| parse_task(xml, r"\Company\Test", State::Enabled, "S-1-5-21-1").unwrap();
  let row = task(xml).unwrap();
  assert_eq!(row.path, Path::new(r"C:\Test Dir\test.exe"));
  assert_eq!(row.command, r#""test.exe" --file "one two""#);
  assert_eq!(row.location, "Scheduled task (current user)");
  assert!(!row.same(&task(&xml.replace("21-1", "21-2")).unwrap()));
  assert!(task(&xml.replace("LogonTrigger", "BootTrigger")).is_some());
  assert!(task(&xml.replace("LogonTrigger", "TimeTrigger")).is_none());
}
