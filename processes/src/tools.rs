use super::*;
use info::{string, wide};
use std::{collections::HashSet, path::PathBuf, process::Command};
use windows_sys::Win32::{
  System::{DataExchange::*, Diagnostics::ToolHelp::*, Memory::*, RestartManager::*, Threading::*},
  UI::{Controls::Dialogs::*, Shell::*},
};

fn settings() -> Option<PathBuf> {
  Some(
    PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
      .join("TrayPulse Toolkit")
      .join("processes.txt"),
  )
}
pub fn load() -> Browser {
  let mut b = Browser::default();
  let mut new_layout = false;
  if let Some(text) = settings().and_then(|p| std::fs::read_to_string(p).ok()) {
    let mut lines = text.lines();
    for id in lines
      .next()
      .unwrap_or_default()
      .split_whitespace()
      .filter_map(|s| s.parse::<usize>().ok())
    {
      if (1..LABELS.len()).contains(&id) && !b.columns.contains(&id) {
        b.columns.push(id);
      }
    }
    for s in lines {
      if s == "layout:2" {
        new_layout = true;
        continue;
      }
      if let Some(name) = s.strip_prefix("hide:") {
        b.hidden.insert(name.to_owned());
      } else if let Some(value) = s.strip_prefix("width:") {
        if let Some((col, width)) = value.split_once(',') {
          if let (Ok(col), Ok(width)) = (col.parse::<usize>(), width.parse::<i32>()) {
            if col == 0 {
              b.panel = width;
            } else if col < LABELS.len() {
              b.widths.insert(col, width.clamp(60, 520));
            }
          }
        }
      } else {
        b.focus.insert(s.to_owned());
      }
    }
  }
  if b.columns == [1, 2, 3, 4, 5, 6] && b.widths.is_empty() && !new_layout {
    b.columns.clear();
  }
  b
}
fn save(b: &Browser) -> std::io::Result<()> {
  let path = settings().ok_or(std::io::ErrorKind::NotFound)?;
  std::fs::create_dir_all(path.parent().unwrap())?;
  let mut text = b
    .columns
    .iter()
    .copied()
    .map(|n| n.to_string())
    .collect::<Vec<_>>()
    .join(" ");
  text += &format!("\nlayout:2\nwidth:0,{}", b.panel);
  for (id, width) in &b.widths {
    text += &format!("\nwidth:{id},{width}");
  }
  for name in &b.hidden {
    text += &format!("\nhide:{name}");
  }
  for s in &b.focus {
    text.push('\n');
    text.push_str(s);
  }
  std::fs::write(path, text)
}
pub fn persist(hwnd: HWND, b: &Browser) {
  if save(b).is_err() {
    alert(hwnd, "Could not save preferences.");
  }
}
fn alert(hwnd: HWND, s: &str) {
  unsafe {
    MessageBoxW(
      hwnd,
      wide(s).as_ptr(),
      w!("TrayPulse Toolkit — Processes report"),
      MB_OK,
    );
  }
}
fn confirm(hwnd: HWND, s: &str) -> bool {
  unsafe {
    MessageBoxW(
      hwnd,
      wide(s).as_ptr(),
      w!("Confirm process action"),
      MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
    ) == IDYES
  }
}
pub(super) unsafe fn add(m: HMENU, id: usize, s: &str, checked: bool) {
  AppendMenuW(
    m,
    if checked { MF_CHECKED } else { MF_STRING },
    id,
    wide(&s.replace('&', "&&")).as_ptr(),
  );
}
pub(super) unsafe fn sub(m: HMENU, s: &str) -> HMENU {
  let child = CreatePopupMenu();
  AppendMenuW(m, MF_POPUP, child as usize, wide(s).as_ptr());
  child
}
pub unsafe fn menu(hwnd: HWND, win: &mut Window, kind: usize) {
  let id = choose(hwnd, &win.view, kind);
  if id != 0 {
    command(hwnd, win, id);
  }
}
/// Menu commands that show one hidden program again.
const HIDDEN: std::ops::Range<usize> = 600..700;
const PACES: [&str; 4] = ["1 second", "2 seconds", "5 seconds", "500 ms"];
/// Returns 0, or 70 plus the chosen position in `PACE`.
pub(super) unsafe fn interval(hwnd: HWND, current: usize) -> usize {
  let m = CreatePopupMenu();
  for (i, label) in PACES.iter().enumerate() {
    add(m, 70 + i, label, current == i);
  }
  popup(hwnd, m)
}
const RULE_IDS: std::ops::RangeInclusive<usize> = 900..=921;
const PRIORITIES: [&str; 6] = [
  "Leave priority alone",
  "Low priority",
  "Below normal priority",
  "Normal priority",
  "Above normal priority",
  "High priority",
];
const EFFICIENCY: [&str; 3] = [
  "Leave efficiency mode alone",
  "Efficiency mode on",
  "Efficiency mode off",
];
pub(super) fn saved_rule(name: &str) -> rules::Rule {
  rules::read()
    .into_iter()
    .find(|r| r.name.to_lowercase() == name.to_lowercase())
    .unwrap_or_else(|| rules::Rule::new(name))
}
unsafe fn rule_items(m: HMENU, r: &rules::Rule) {
  for (i, label) in PRIORITIES.iter().enumerate() {
    add(m, 900 + i, label, r.priority as usize == i);
  }
  AppendMenuW(m, MF_SEPARATOR, 0, null());
  for (i, label) in EFFICIENCY.iter().enumerate() {
    add(m, 910 + i, label, r.efficiency as usize == i);
  }
  if r.priority != 0 || r.efficiency != 0 {
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(m, 920, "Pause this rule", r.off);
    add(m, 921, "Delete this rule", false);
  }
}
pub(super) unsafe fn rule_menu(hwnd: HWND, r: rules::Rule) {
  let m = CreatePopupMenu();
  rule_items(m, &r);
  let id = popup(hwnd, m);
  change_rule(hwnd, r, id);
}
unsafe fn change_rule(hwnd: HWND, mut r: rules::Rule, id: usize) {
  match id {
    900..=905 => r.priority = (id - 900) as u8,
    910..=912 => r.efficiency = (id - 910) as u8,
    920 => r.off = !r.off,
    921 => (),
    _ => return,
  }
  // A rule with nothing left to change is deleted.
  let gone = id == 921 || r.priority == 0 && r.efficiency == 0;
  if !if gone { r.delete() } else { r.save() } {
    if !gone {
      alert(hwnd, "Could not save the rule.");
    }
    return;
  }
  if ask_tray(0).is_none() {
    alert(
      hwnd,
      "Saved. The rule applies once the TrayPulse tray icons are running.",
    );
  } else if r.active()
    && !gone
    && rules::read()
      .iter()
      .position(|x| x.name.to_lowercase() == r.name.to_lowercase())
      .and_then(|i| rule_counts(i))
      .is_some_and(|(_, refused)| refused != 0)
  {
    alert(hwnd, "Saved, but Windows refused the change for a running copy of this program. It may be protected or running as administrator.");
  }
}
/// Reloads the tray's rules (0) or asks about rule n - 1. None without a tray that knows rules.
unsafe fn ask_tray(rule: usize) -> Option<usize> {
  let tray = settings::current_tray();
  let mut answer = 0;
  (!tray.is_null()
    && SendMessageTimeoutW(
      tray,
      rules::RULES,
      rule,
      0,
      SMTO_ABORTIFHUNG,
      1000,
      &mut answer,
    ) != 0
    && answer & 1 != 0)
    .then_some(answer)
}
/// How often the tray applied a rule, and how often Windows refused it.
unsafe fn rule_counts(i: usize) -> Option<(usize, usize)> {
  ask_tray(i + 1).map(|v| (v >> 24, v >> 8 & 0xffff))
}
/// The rule at a position in `rules::read`, in words.
pub(super) fn describe_rule(i: usize, r: &rules::Rule) -> String {
  let mut s = [
    (r.priority != 0).then(|| PRIORITIES[r.priority as usize]),
    (r.efficiency != 0).then(|| EFFICIENCY[r.efficiency as usize]),
  ]
  .into_iter()
  .flatten()
  .collect::<Vec<_>>()
  .join(" · ");
  if r.active() {
    s += &match unsafe { rule_counts(i) } {
      None => " · tray not running".into(),
      Some((0, 0)) => " · not running, or protected by Windows".into(),
      Some((n, 0)) => format!(" · applied {n}×"),
      Some((n, refused)) => format!(" · applied {n}×, refused {refused}×"),
    }
  }
  s
}
unsafe fn popup(hwnd: HWND, m: HMENU) -> usize {
  let mut pt = zeroed();
  GetCursorPos(&mut pt);
  let id = TrackPopupMenu(
    m,
    TPM_RETURNCMD | TPM_RIGHTBUTTON,
    pt.x,
    pt.y,
    0,
    hwnd,
    null(),
  ) as usize;
  DestroyMenu(m);
  id
}
unsafe fn choose(hwnd: HWND, v: &View, kind: usize) -> usize {
  let b = &v.browser;
  let m = CreatePopupMenu();
  if kind == 0 {
    for (i, label) in MODES.iter().enumerate() {
      add(m, i + 1, label, b.mode == i);
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(m, 10, "Hide system session", b.hide_system);
    add(m, 11, "Show focus list only", b.only_focus);
    add(m, 15, "Expand all", false);
    add(m, 16, "Collapse all", false);
    add(m, 17, "Clear focus list", false);
    if !b.hidden.is_empty() {
      let list = sub(m, "Hidden programs · choose to show");
      for (i, name) in b.hidden.iter().take(HIDDEN.len()).enumerate() {
        add(list, HIDDEN.start + i, name, false);
      }
      AppendMenuW(list, MF_SEPARATOR, 0, null());
      add(list, 58, "Show all", false);
    }
    add(m, 29, "Restore all growth alerts", false);
    add(m, 52, "Reset growth history", false);
  } else if kind == 2 {
    add(m, 35, "Search columns…", false);
    let filter = v.query.to_lowercase();
    let needle = filter.strip_prefix("columns:").unwrap_or("").trim();
    for (start, end, label) in [
      (1, 14, "Identity and counters"),
      (14, 19, "CPU"),
      (19, 34, "Memory and switching"),
      (34, 44, "I/O"),
      (44, 66, "Details"),
      (66, 74, "Disk"),
      (74, 77, "Network"),
      (77, 80, "Power and image"),
    ] {
      let matches = |name: &str| {
        needle.is_empty()
          || label.to_lowercase().contains(needle)
          || name.to_lowercase().contains(needle)
      };
      if !LABELS[start..end].iter().any(|name| matches(name)) {
        continue;
      }
      let list = sub(m, label);
      for (i, name) in LABELS.iter().enumerate().take(end).skip(start) {
        if !matches(name) {
          continue;
        }
        add(list, 100 + i, name, b.fields().any(|n| n == i));
      }
    }
    let order = sub(m, "Move to first column");
    for i in b.fields() {
      add(order, 200 + i, LABELS[i], false);
    }
    add(m, 31, "Previous columns", false);
    add(m, 32, "Next columns", false);
    add(m, 34, "Fit column widths", false);
    add(m, 37, "Autofit to contents", false);
    add(m, 38, "Use full width", v.hidden);
    add(m, 33, "Reset columns", false);
  } else {
    if kind != 1 {
      add(m, 54, "Run new task…\tCtrl+N", false);
      add(m, 55, "Restart Explorer…", false);
      if launch::elevated() == Some(false) {
        add(m, 56, "Restart as administrator · stops recording…", false);
      }
      AppendMenuW(m, MF_SEPARATOR, 0, null());
    }
    add(m, 12, "Pause sampling\tSpace", b.paused);
    if kind == 1 {
      add(m, 13, "Hold order", !b.hold.is_empty());
    }
    add(m, 18, "Refresh now\tF5", false);
    let pace = sub(m, "Refresh interval");
    for (i, label) in PACES.iter().enumerate() {
      add(pace, 70 + i, label, b.interval == i);
    }
    if kind == 1 {
      add(m, 14, "Select visible processes\tCtrl+A", false);
      add(m, 21, "Export filtered CSV…", false);
    }
    add(m, 22, "Find file locks…", false);
    add(m, 36, "Find folder locks…", false);
    add(m, 23, "Pick window in 3 seconds", false);
    if let Some(p) = v.selection().filter(|_| kind == 1) {
      AppendMenuW(m, MF_SEPARATOR, 0, null());
      add(
        m,
        19,
        "Focus this executable",
        b.focus.contains(&p.name.to_ascii_lowercase()),
      );
      add(m, 57, "Hide this program", false);
      add(m, 20, "Copy selected rows\tCtrl+C", false);
      add(m, 950, "Watch process…", false);
      let copy = sub(m, "Copy field");
      for id in [0, 1, 79, 47, 49, 50, 57, 58, 59, 60] {
        add(copy, 300 + id, LABELS[id], false);
      }
      add(m, 24, "Show in Explorer", false);
      add(
        m,
        30,
        "Ignore growth alerts for this name",
        b.ignored.contains(&p.name),
      );
      add(m, 25, "Go to parent", false);
      add(m, 26, "Inspect process…", false);
      add(m, 27, "Select process tree", false);
      if !p.services.is_empty() {
        add(m, 28, "Show hosted services", b.windows.contains(&p.key()));
      }
      if !p.windows.is_empty() {
        let list = sub(m, "Windows");
        add(list, 28, "List window titles", b.windows.contains(&p.key()));
        for (j, (_, title)) in p.windows.iter().take(64).enumerate() {
          let child = sub(
            list,
            &title
              .replace('&', "&&")
              .chars()
              .take(80)
              .collect::<String>(),
          );
          for (k, name) in [
            "Bring forward",
            "Restore",
            "Minimize",
            "Maximize",
            "Copy title",
            "Close…",
          ]
          .iter()
          .enumerate()
          {
            add(child, 1000 + j * 10 + k, name, false);
          }
        }
      }
      let priority = sub(m, "Set priority for selection");
      for (i, name) in ["Low", "Below normal", "Normal", "Above normal", "High"]
        .iter()
        .enumerate()
      {
        add(priority, 40 + i, name, false);
      }
      let io = sub(m, "Set I/O priority for selection");
      for (i, label) in ["Very low", "Low", "Normal"].iter().enumerate() {
        add(io, 85 + i, label, false);
      }
      let memory = sub(m, "Set memory priority for selection");
      for (i, label) in ["Very low", "Low", "Medium", "Below normal", "Normal"]
        .iter()
        .enumerate()
      {
        add(memory, 80 + i, label, false);
      }
      rule_items(sub(m, "Rule for this program"), &saved_rule(&p.name));
      add(m, 45, "Enable power throttling…", false);
      add(m, 46, "Disable power throttling…", false);
      add(m, 47, "End selected processes…\tDelete", false);
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(
      m,
      50,
      "Task Manager · users, affinity and diagnostics",
      false,
    );
    add(
      m,
      51,
      "Resource Monitor · suspend, resume, files and network",
      false,
    );
    add(m, 53, "Task Scheduler · manage external rules", false);
  }
  popup(hwnd, m)
}

fn quote(s: &str) -> String {
  let prefix =
    if s.trim_start().starts_with(['=', '+', '-', '@']) || s.starts_with(['\r', '\n', '\t']) {
      "'"
    } else {
      ""
    };
  format!("\"{prefix}{}\"", s.replace('"', "\"\""))
}
fn export(v: &View, selected: bool) -> String {
  let cols = std::iter::once(0)
    .chain(v.browser.fields())
    .collect::<Vec<_>>();
  let mut data = cols
    .iter()
    .map(|&i| quote(LABELS[i]))
    .collect::<Vec<_>>()
    .join(",");
  for &i in &v.browser.filtered {
    let p = &v.sample.rows[i];
    if selected && !v.browser.marks.contains(&p.key()) {
      continue;
    }
    data.push_str("\r\n");
    data.push_str(
      &cols
        .iter()
        .map(|&i| quote(&p.field(i)))
        .collect::<Vec<_>>()
        .join(","),
    );
  }
  data
}
pub(super) unsafe fn clipboard(hwnd: HWND, s: &str) {
  let data = wide(s);
  let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
  if !h.is_null() {
    let p = GlobalLock(h);
    if !p.is_null() {
      std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
      GlobalUnlock(h);
      if OpenClipboard(hwnd) != 0 {
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
        CloseClipboard();
        if ok {
          return;
        }
      }
    }
    GlobalFree(h);
  }
  alert(hwnd, "Could not copy to the clipboard.");
}

pub(super) unsafe fn file(hwnd: HWND, save: bool) -> Option<PathBuf> {
  let mut buf = [0u16; 32768];
  let mut dlg = OPENFILENAMEW {
    lStructSize: size_of::<OPENFILENAMEW>() as u32,
    hwndOwner: hwnd,
    lpstrFile: buf.as_mut_ptr(),
    nMaxFile: 32768,
    Flags: OFN_EXPLORER
      | OFN_NOCHANGEDIR
      | OFN_PATHMUSTEXIST
      | if save {
        OFN_OVERWRITEPROMPT
      } else {
        OFN_FILEMUSTEXIST
      },
    ..zeroed()
  };
  let ok = if save {
    dlg.lpstrDefExt = w!("csv");
    dlg.lpstrFilter = w!("CSV files\0*.csv\0");
    GetSaveFileNameW(&mut dlg)
  } else {
    GetOpenFileNameW(&mut dlg)
  };
  (ok != 0).then(|| PathBuf::from(string(&buf)))
}

pub(super) type Owners = std::sync::Arc<std::sync::Mutex<Option<Vec<browser::Key>>>>;
impl View {
  pub fn poll_owners(&mut self) -> bool {
    let Some(owners) = self.owners.lock().ok().and_then(|mut data| data.take()) else {
      return false;
    };
    self.browser.marks.clear();
    self.selected = None;
    for key in owners {
      if info::open(key, 0).is_none() {
        continue;
      }
      if self.selected.is_none() {
        jump(self, key);
      } else if self.sample.rows.iter().any(|p| p.key() == key) {
        self.browser.marks.insert(key);
      }
    }
    true
  }
  pub fn popup(&mut self, kind: usize, visible: usize) -> usize {
    unsafe {
      let hwnd = GetActiveWindow();
      let id = choose(hwnd, self, kind);
      self.toolbar(id, visible);
      id
    }
  }
  pub fn toolbar(&mut self, id: usize, visible: usize) {
    if matches!(id, 0 | 23) {
      return;
    }
    unsafe {
      let hwnd = GetActiveWindow();
      let paint = draw::Painter::new(GetDpiForWindow(hwnd).max(96) as i32);
      apply(hwnd, self, id, visible, &paint);
    }
  }
  pub fn pick_window(&mut self) {
    unsafe {
      pick_target(self);
    }
  }
}
pub(super) fn jump(v: &mut View, key: browser::Key) {
  v.browser.mode = 2;
  v.browser.hide_system = false;
  v.browser.only_focus = false;
  v.browser.reveal = Some(key);
  v.query.clear();
  v.rebuild();
  if let Some(n) = v
    .rows
    .iter()
    .position(|r| r.index().is_some_and(|i| v.sample.rows[i].key() == key))
  {
    v.selected = None;
    v.select(n, false, false);
    v.first = n as i32;
    v.browser.saved_scroll = v.first;
  }
}

pub unsafe fn command(hwnd: HWND, win: &mut Window, id: usize) {
  if id == 950 {
    if let Some(p) = win.view.selection() {
      let watch = history::Watch {
        path: p.image.to_string(),
        name: p.name.clone(),
        key: p.key(),
        on: true,
      };
      if confirm(
        hwnd,
        &format!(
          "Record {} in local History?\n{}",
          p.name,
          if watch.path.is_empty() {
            "Only this instance can be observed."
          } else {
            "Includes future instances from the same path while recording."
          }
        ),
      ) {
        win.switch_page(hwnd, "History");
        if let Some(page) = &mut win.timeline {
          page.q.watch = true;
          page.action = Some(history::Action::Watch(watch));
          page.pending = true;
          win.tick();
        }
      }
    }
    return;
  }
  if id == 54 {
    run::new_task(hwnd);
    return;
  }
  if id == 56 {
    // The new window opens before this one closes, so it needs the current position now.
    placement::save(hwnd);
    if launch::elevate() {
      PostMessageW(hwnd, WM_CLOSE, 1, 0);
    }
    return;
  }
  if id == 55 {
    if confirm(
      hwnd,
      "Restart Windows Explorer?\n\nThe taskbar and desktop disappear for a few seconds. Open folder windows may close, and file copies in progress stop.",
    ) {
      run::explorer();
    }
    return;
  }
  if RULE_IDS.contains(&id) {
    if let Some(p) = win.view.selection() {
      change_rule(hwnd, saved_rule(&p.name), id);
    }
    return;
  }
  let visible = win.layout.widths.iter().filter(|&&w| w > 0).count();
  apply(hwnd, &mut win.view, id, visible, &win.paint);
  match id {
    12 if win.view.browser.paused => {
      let _ = win.request.try_send(Request::Pause);
    }
    18 => {
      win.tick();
      return;
    }
    23 => {
      SetTimer(hwnd, 2, 3000, None);
    }
    25 | 27 if win.view.query.is_empty() => {
      SetWindowTextW(win.edit, w!(""));
    }
    35 => {
      SetWindowTextW(win.edit, w!("columns: "));
      focus_search(win.edit);
      SendMessageW(win.edit, EM_SETSEL, 9, 9);
    }
    70..=73 => {
      SetTimer(hwnd, 1, PACE[win.view.browser.interval], None);
    }
    _ => {}
  }
  win.resize(hwnd);
}
unsafe fn apply(hwnd: HWND, v: &mut View, id: usize, visible: usize, paint: &draw::Painter) {
  let b = &mut v.browser;
  match id {
    1..=4 => {
      b.mode = id - 1;
      v.first = 0;
    }
    10 => b.hide_system = !b.hide_system,
    11 => b.only_focus = !b.only_focus,
    12 => b.paused = !b.paused,
    13 => b.freeze(&v.sample),
    14 => {
      b.marks = b.filtered.iter().map(|&i| v.sample.rows[i].key()).collect();
      v.selected = b.marks.iter().next().copied();
      v.hidden = false;
    }
    15 => {
      b.folded.clear();
      v.rebuild();
      let b = &mut v.browser;
      b.expanded.extend(b.groups.iter().map(|g| g.id.clone()));
      b.closed.clear();
      b.windows.extend(
        v.sample
          .rows
          .iter()
          .filter(|p| !p.windows.is_empty() || !p.services.is_empty())
          .map(Process::key),
      );
    }
    16 => {
      b.expanded.clear();
      b.folded = b.groups.iter().map(|g| g.id.clone()).collect();
      b.closed = v
        .sample
        .rows
        .iter()
        .filter(|p| p.children > 0)
        .map(Process::key)
        .collect();
      b.windows.clear();
    }
    17 => {
      b.focus.clear();
      b.only_focus = false;
    }
    18 => return,
    19 => {
      if let Some(key) = v.selected {
        if let Some(p) = v.sample.rows.iter().find(|p| p.key() == key) {
          let n = p.name.to_ascii_lowercase();
          if !b.focus.remove(&n) {
            b.focus.insert(n);
          }
        }
      }
    }
    57 => {
      let marked = v.sample.rows.iter().filter(|p| b.marks.contains(&p.key()));
      b.hidden.extend(marked.map(|p| p.name.to_ascii_lowercase()));
      b.reveal = None;
    }
    58 => b.hidden.clear(),
    id if HIDDEN.contains(&id) => {
      if let Some(name) = b.hidden.iter().nth(id - HIDDEN.start).cloned() {
        b.hidden.remove(&name);
      }
    }
    20 => clipboard(hwnd, &export(v, true)),
    21 => {
      if let Some(path) = file(hwnd, true) {
        if std::fs::write(path, format!("\u{feff}{}", export(v, false))).is_err() {
          alert(hwnd, "Could not save the CSV file.");
        }
      }
    }
    22 => {
      if let Some(path) = file(hwnd, false) {
        locks(hwnd, v.owners.clone(), path);
      }
    }
    36 => {
      use windows_sys::Win32::System::Com::CoTaskMemFree;
      let mut buf = [0u16; 260];
      let browse = BROWSEINFOW {
        hwndOwner: hwnd,
        pszDisplayName: buf.as_mut_ptr(),
        lpszTitle: w!("Check files in this folder for locks"),
        ulFlags: BIF_RETURNONLYFSDIRS,
        ..zeroed()
      };
      let item = SHBrowseForFolderW(&browse);
      if !item.is_null() {
        if SHGetPathFromIDListW(item, buf.as_mut_ptr()) != 0 {
          locks(hwnd, v.owners.clone(), PathBuf::from(string(&buf)));
        }
        CoTaskMemFree(item.cast());
      }
    }
    37 => {
      for col in b.fields().collect::<Vec<_>>() {
        let mut width = paint.measure(LABELS[col]) + 36;
        for &i in &b.filtered {
          width = width.max(paint.measure(&v.sample.rows[i].field(col)) + 22);
          if width >= 520 {
            break;
          }
        }
        b.widths.insert(col, width.clamp(60, 520));
      }
    }
    38 => v.hidden = !v.hidden,
    39 => {
      if v.selected.is_some() {
        clipboard(hwnd, &export(v, true));
      } else {
        clipboard(
          hwnd,
          &format!("{}\r\n{}", v.processor, draw::bytes(v.sample.total)),
        );
      }
    }
    23 => return,
    24 => {
      if let Some(p) = v.selection() {
        if !p.image.is_empty() {
          let Some(root) = std::env::var_os("SystemRoot") else {
            return;
          };
          let _ = Command::new(PathBuf::from(root).join("explorer.exe"))
            .arg(format!("/select,{}", p.image))
            .spawn();
        }
      }
    }
    25 => {
      if let Some(p) = v.selection() {
        if let Some(parent) = v
          .sample
          .rows
          .iter()
          .find(|a| a.pid == p.parent && a.started <= p.started)
        {
          let key = parent.key();
          jump(v, key);
        }
      }
    }
    26 => {
      if let Some(p) = v.selection() {
        inspect(p.key(), p.image.to_string());
      }
    }
    27 => {
      if let Some(key) = v.selected {
        v.query.clear();
        b.hide_system = false;
        b.only_focus = false;
        b.marks = HashSet::from([key]);
        loop {
          let before = b.marks.len();
          for p in &v.sample.rows {
            if b
              .marks
              .iter()
              .any(|&(pid, start)| pid == p.parent && start <= p.started)
            {
              b.marks.insert(p.key());
            }
          }
          if before == b.marks.len() {
            break;
          }
        }
        v.hidden = false;
      }
    }
    28 => {
      if let Some(key) = v.selected {
        if !b.windows.remove(&key) {
          b.windows.insert(key);
        }
      }
    }
    29 => b.ignored.clear(),
    52 => b.warnings.clear(),
    30 => {
      if let Some(p) = v.sample.rows.iter().find(|p| Some(p.key()) == v.selected) {
        if !b.ignored.remove(&p.name) {
          b.ignored.insert(p.name.clone());
        }
      }
    }
    31 => b.offset = b.offset.saturating_sub(1),
    32 => {
      if b.offset + visible < b.fields().count() {
        b.offset += 1;
      }
    }
    35 => v.query = "columns: ".into(),
    34 => b.widths.clear(),
    33 => {
      b.columns.clear();
      b.widths.clear();
      b.panel = 0;
      b.offset = 0;
      v.sort = 0;
      v.desc = false;
    }
    40..=47 | 80..=87 => control(hwnd, v, id),
    50 | 51 | 53 => {
      if let Some(dir) = std::env::var_os("SystemRoot") {
        let system = PathBuf::from(dir).join("System32");
        let mut tool = Command::new(system.join(match id {
          50 => "Taskmgr.exe",
          51 => "resmon.exe",
          _ => "mmc.exe",
        }));
        if id == 53 {
          tool.arg(system.join("taskschd.msc"));
        }
        if tool.spawn().is_err() {
          alert(hwnd, "Windows could not open this tool.");
        }
      }
    }
    70..=73 => {
      b.interval = id - 70;
    }
    100..=279 => {
      let col = id % 100;
      if b.columns.is_empty() {
        b.columns = b.fields().collect();
      }
      if let Some(n) = b.columns.iter().position(|&a| a == col) {
        if b.columns.len() > 1 || id >= 200 {
          b.columns.remove(n);
        }
        if id >= 200 {
          b.columns.insert(0, col);
        }
      } else {
        b.columns.insert(0, col);
      }
      b.offset = 0;
      if !b.columns.contains(&v.sort) {
        v.sort = 0;
      }
    }
    300..=379 => {
      if let Some(p) = v.selection() {
        let col = id - 300;
        let value = if (57..=60).contains(&col) {
          let extra = info::extra(p.key(), &p.image, 1 << col);
          if col == 60 {
            extra.command
          } else {
            extra.version[col - 57].clone()
          }
        } else {
          p.field(col)
        };
        if !value.is_empty() {
          clipboard(hwnd, &value);
        }
      }
    }
    1000.. => {
      if let Some(p) = v.selection() {
        window_action(hwnd, p, id - 1000);
      }
    }
    _ => {}
  }
  if (matches!(id, 17 | 19 | 33 | 34 | 37 | 57 | 58 | 100..=279) || HIDDEN.contains(&id))
    && save(&v.browser).is_err()
  {
    alert(hwnd, "Could not save preferences.");
  }
  v.rebuild();
}
pub const PACE: [u32; 4] = [1000, 2000, 5000, 500];
pub unsafe fn pick(win: &mut Window) {
  if pick_target(&mut win.view) {
    SetWindowTextW(win.edit, w!(""));
  }
}
unsafe fn pick_target(v: &mut View) -> bool {
  let mut pt = zeroed();
  GetCursorPos(&mut pt);
  let mut pid = 0;
  GetWindowThreadProcessId(WindowFromPoint(pt), &mut pid);
  if let Some(p) = v.sample.rows.iter().find(|p| p.pid == pid) {
    let key = p.key();
    jump(v, key);
    true
  } else {
    false
  }
}

unsafe fn window_action(hwnd: HWND, p: &Process, index: usize) {
  let Some((handle, title)) = p.windows.get(index / 10) else {
    return;
  };
  let window = *handle as HWND;
  let op = index % 10;
  if op == 5
    && !confirm(
      hwnd,
      &format!("Ask {} to close this window?\n{title}", p.name),
    )
  {
    return;
  }
  let mut pid = 0;
  GetWindowThreadProcessId(window, &mut pid);
  let Some(_handle) = info::open(p.key(), 0) else {
    return;
  };
  if pid != p.pid || window == hwnd {
    return;
  }
  match op {
    0 => {
      if IsIconic(window) != 0 {
        ShowWindowAsync(window, SW_RESTORE);
      }
      SetForegroundWindow(window);
    }
    1..=3 => {
      ShowWindowAsync(window, [SW_RESTORE, SW_MINIMIZE, SW_MAXIMIZE][op - 1]);
    }
    4 => clipboard(hwnd, title),
    5 => {
      PostMessageW(window, WM_CLOSE, 0, 0);
    }
    _ => {}
  }
}

unsafe fn control(hwnd: HWND, v: &View, id: usize) {
  let targets = v
    .sample
    .rows
    .iter()
    .filter(|p| v.browser.marks.contains(&p.key()))
    .collect::<Vec<_>>();
  if targets.is_empty() {
    return;
  }
  let action = if id >= 85 {
    [
      "Set very low I/O priority",
      "Set low I/O priority",
      "Set normal I/O priority",
    ][id - 85]
  } else if id >= 80 {
    [
      "Set very low memory priority",
      "Set low memory priority",
      "Set medium memory priority",
      "Set below normal memory priority",
      "Set normal memory priority",
    ][id - 80]
  } else {
    [
      "Set low priority",
      "Set below-normal priority",
      "Set normal priority",
      "Set above-normal priority",
      "Set high priority",
      "Enable power throttling",
      "Disable power throttling",
      "End processes",
    ][id - 40]
  };
  let names = targets
    .iter()
    .take(10)
    .map(|p| format!("{} ({})", p.name, p.pid))
    .collect::<Vec<_>>()
    .join("\n");
  let warning = if id == 47 {
    "Unsaved work can be lost."
  } else {
    "This may affect responsiveness."
  };
  if !confirm(
    hwnd,
    &format!(
      "{action} for {} selected processes?\n{warning}\n\n{names}{}",
      targets.len(),
      if targets.len() > 10 {
        "\n… and additional selected processes"
      } else {
        ""
      }
    ),
  ) {
    return;
  }
  let done = targets.iter().filter(|p| apply_control(p, id)).count();
  alert(
    hwnd,
    &format!(
      "{done} of {} succeeded. Exited, protected or inaccessible processes are skipped.",
      targets.len()
    ),
  );
}

pub(super) unsafe fn apply_control(p: &Process, id: usize) -> bool {
  if p.pid == std::process::id() || p.session == 0 || p.pid <= 4 {
    return false;
  }
  let rights = if id == 47 {
    PROCESS_TERMINATE
  } else {
    PROCESS_SET_INFORMATION
  };
  let Some(h) = info::open(p.key(), rights) else {
    return false;
  };
  let mut critical = 1;
  if IsProcessCritical(h.0, &mut critical) == 0 || critical != 0 {
    return false;
  }
  let ok = match id {
    47 => TerminateProcess(h.0, 1),
    85..=87 => {
      // windows-sys exposes the information class and query, but omits the setter.
      #[link(name = "ntdll")]
      extern "system" {
        fn NtSetInformationProcess(
          process: HANDLE,
          class: i32,
          data: *const std::ffi::c_void,
          len: u32,
        ) -> i32;
      }
      let value = id as u32 - 85;
      i32::from(
        NtSetInformationProcess(
          h.0,
          windows_sys::Wdk::System::Threading::ProcessIoPriority,
          (&value as *const u32).cast(),
          4,
        ) == 0,
      )
    }
    80..=84 => {
      let priority = id as u32 - 79;
      SetProcessInformation(
        h.0,
        ProcessMemoryPriority,
        (&priority as *const u32).cast(),
        4,
      )
    }
    45 | 46 => {
      let state = PROCESS_POWER_THROTTLING_STATE {
        Version: 1,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if id == 45 {
          PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
          0
        },
      };
      SetProcessInformation(
        h.0,
        ProcessPowerThrottling,
        (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
        size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
      )
    }
    _ => SetPriorityClass(
      h.0,
      [
        IDLE_PRIORITY_CLASS,
        BELOW_NORMAL_PRIORITY_CLASS,
        NORMAL_PRIORITY_CLASS,
        ABOVE_NORMAL_PRIORITY_CLASS,
        HIGH_PRIORITY_CLASS,
      ][id - 40],
    ),
  };
  ok != 0
}
// The read-only report has its own message loop. F5 always reopens the same identity.
unsafe extern "system" fn report_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
  match msg {
    WM_SIZE => {
      let edit = GetDlgItem(hwnd, 1);
      if !edit.is_null() {
        MoveWindow(edit, 0, 0, lp as u16 as i32, (lp >> 16) as u16 as i32, 1);
      }
      0
    }
    WM_DESTROY => {
      PostQuitMessage(0);
      0
    }
    _ => DefWindowProcW(hwnd, msg, wp, lp),
  }
}
fn inspect(key: browser::Key, path: String) {
  std::thread::spawn(move || unsafe {
    let instance = GetModuleHandleW(null());
    let class = WNDCLASSW {
      lpfnWndProc: Some(report_proc),
      hInstance: instance,
      hCursor: LoadCursorW(null_mut(), IDC_ARROW),
      lpszClassName: w!("TrayPulseProcessInspector"),
      ..zeroed()
    };
    RegisterClassW(&class);
    let title = wide(&format!(
      "Process {}    ·    F5 refresh    ·    Ctrl+A select all    ·    Esc close",
      key.0
    ));
    let hwnd = CreateWindowExW(
      0,
      class.lpszClassName,
      title.as_ptr(),
      WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
      CW_USEDEFAULT,
      CW_USEDEFAULT,
      740,
      600,
      null_mut(),
      null_mut(),
      instance,
      null(),
    );
    if hwnd.is_null() {
      return;
    }
    let edit = CreateWindowExW(
      0,
      w!("EDIT"),
      null(),
      WS_VISIBLE
        | WS_CHILD
        | WS_VSCROLL
        | WS_HSCROLL
        | (ES_READONLY | ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL) as u32,
      0,
      0,
      1,
      1,
      hwnd,
      1 as HMENU,
      instance,
      null(),
    );
    SendMessageW(
      edit,
      WM_SETFONT,
      GetStockObject(DEFAULT_GUI_FONT) as usize,
      0,
    );
    let refresh = || {
      let report = inspection(key, &path);
      SetWindowTextW(edit, wide(&report.replace('\n', "\r\n")).as_ptr());
    };
    refresh();
    ShowWindow(hwnd, SW_SHOW);
    SetFocus(edit);
    let mut msg = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
      if msg.message == WM_KEYDOWN {
        match msg.wParam as u16 {
          VK_ESCAPE => {
            DestroyWindow(hwnd);
            break;
          }
          VK_F5 => {
            refresh();
            continue;
          }
          VK_A if GetKeyState(VK_CONTROL as i32) < 0 => {
            SendMessageW(edit, EM_SETSEL, 0, -1);
            continue;
          }
          _ => {}
        }
      }
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
  });
}
unsafe fn inspection(key: browser::Key, path: &str) -> String {
  let Some(_process) = info::open(key, 0) else {
    return "Process exited or access denied.".into();
  };
  let extra = info::extra(key, path, (7 << 57) | (7 << 52));
  let (owner, integrity) = info::identity(_process.0);
  let mut text = format!(
    "PID {}    {}    {}\n{}\n{}\nOwner  {owner}     Integrity  {integrity}     Elevated  {}\n\n",
    key.0,
    extra.arch,
    extra.efficiency,
    path,
    extra.version.join("  "),
    extra.elevated
  );
  let mut handles = 0;
  if GetProcessHandleCount(_process.0, &mut handles) != 0 {
    text += &format!("Handles  {handles}     See Resource Monitor for associated files.\n");
  }
  if key.0 == std::process::id() {
    if let Ok(dir) = std::env::current_dir() {
      text += &format!("Working directory  {}\n", dir.display());
    }
  } else {
    text.push_str("Working directory unavailable for external processes.\n");
  }
  let h = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, key.0);
  if h != INVALID_HANDLE_VALUE {
    let mut m = MODULEENTRY32W {
      dwSize: size_of::<MODULEENTRY32W>() as u32,
      ..zeroed()
    };
    let mut ok = Module32FirstW(h, &mut m);
    text.push_str("\nModules · size and path\n");
    for _ in 0..2048 {
      if ok == 0 {
        break;
      }
      text += &format!("{} KiB    {}\n", m.modBaseSize / 1024, string(&m.szExePath));
      ok = Module32NextW(h, &mut m);
    }
    if ok != 0 {
      text.push_str("Additional modules omitted after 2,048 entries.\n");
    }
    CloseHandle(h);
  } else {
    text.push_str("Modules unavailable\n");
  }
  let h = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
  if h != INVALID_HANDLE_VALUE {
    let mut t = THREADENTRY32 {
      dwSize: size_of::<THREADENTRY32>() as u32,
      ..zeroed()
    };
    let mut ok = Thread32First(h, &mut t);
    let mut count = 0;
    text.push_str("\nThreads · ID and base priority\n");
    while ok != 0 && count < 4096 {
      if t.th32OwnerProcessID == key.0 {
        count += 1;
        text += &format!("{}    {}\n", t.th32ThreadID, t.tpBasePri);
      }
      ok = Thread32Next(h, &mut t);
    }
    if ok != 0 {
      text.push_str("Additional threads omitted after 4,096 entries.\n");
    }
    CloseHandle(h);
  } else {
    text.push_str("Threads unavailable");
  }
  if info::open(key, 0).is_some() {
    text
  } else {
    "Process exited during inspection.".into()
  }
}

pub unsafe fn drop_files(hwnd: HWND, wp: usize, v: &View) {
  let drop = wp as HDROP;
  let mut buf = [0u16; 32768];
  if DragQueryFileW(drop, 0, buf.as_mut_ptr(), 32768) > 0 {
    locks(hwnd, v.owners.clone(), PathBuf::from(string(&buf)));
  }
  DragFinish(drop);
}

fn locks(hwnd: HWND, results: Owners, path: PathBuf) {
  let parent = hwnd as usize;
  std::thread::spawn(move || unsafe {
    loop {
      let mut files = Vec::new();
      let mut partial = false;
      if path.is_dir() {
        let Ok(entries) = path.read_dir() else {
          alert(null_mut(), "Cannot read this folder.");
          return;
        };
        for entry in entries.take(257) {
          match entry {
            Ok(f) if f.file_type().is_ok_and(|t| t.is_file()) && files.len() < 256 => {
              files.push(wide(&f.path().to_string_lossy()))
            }
            _ => partial = true,
          }
        }
      } else {
        files.push(wide(&path.to_string_lossy()));
      }
      let mut session = 0;
      if files.is_empty() || RmStartSession(&mut session, 0, [0u16; 33].as_mut_ptr()) != 0 {
        alert(null_mut(), "No files checked. The result is incomplete.");
        return;
      }
      let pointers = files.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
      let mut needed = 0;
      let mut n = 0;
      let mut reason = 0;
      let mut report = String::new();
      let mut owners = Vec::new();
      if RmRegisterResources(
        session,
        pointers.len() as u32,
        pointers.as_ptr(),
        0,
        null(),
        0,
        null(),
      ) == 0
      {
        let status = RmGetList(session, &mut needed, &mut n, null_mut(), &mut reason);
        if status == ERROR_MORE_DATA && needed <= 4096 {
          let mut apps = vec![zeroed::<RM_PROCESS_INFO>(); needed as usize];
          n = needed;
          if RmGetList(session, &mut needed, &mut n, apps.as_mut_ptr(), &mut reason) == 0 {
            for a in apps.iter().take(n as usize).take(18) {
              let start = a.Process.ProcessStartTime;
              owners.push((
                a.Process.dwProcessId,
                ((start.dwHighDateTime as i64) << 32) | start.dwLowDateTime as i64,
              ));
              report += &format!(
                "PID {}    {}    {}\n",
                a.Process.dwProcessId,
                string(&a.strAppName),
                string(&a.strServiceShortName)
              );
            }
            partial |= n > 18;
          } else {
            partial = true
          }
        } else if status != 0 {
          partial = true
        }
      } else {
        partial = true
      }
      RmEndSession(session);
      if report.is_empty() {
        report.push_str("No owners reported by Windows Restart Manager.\n");
      }
      if partial {
        report.push_str("Incomplete results. Some files or owners were skipped.\n");
      }
      if owners.is_empty() {
        if MessageBoxW(
          null_mut(),
          wide(&report).as_ptr(),
          w!("File owners · Retry to recheck"),
          MB_RETRYCANCEL,
        ) != IDRETRY
        {
          break;
        }
      } else {
        report.push_str("\nYes selects the listed owners in Processes. No repeats the scan.");
        match MessageBoxW(
          null_mut(),
          wide(&report).as_ptr(),
          w!("File owners"),
          MB_YESNOCANCEL,
        ) {
          IDYES => {
            if let Ok(mut result) = results.lock() {
              *result = Some(owners);
            }
            PostMessageW(parent as HWND, OWNER, 0, 0);
            break;
          }
          IDNO => continue,
          _ => break,
        }
      }
    }
  });
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  #[ignore = "writes a rule to the registry and needs the tray running"]
  fn rule_choices_are_saved_and_the_last_one_deletes_it() {
    let name = "traypulse-rule-test.exe";
    let saved = || rules::read().into_iter().find(|r| r.name == name);
    let choose = |id| {
      unsafe { change_rule(null_mut(), saved_rule(name), id) };
      saved().map(|r| (r.priority, r.efficiency, r.off))
    };
    assert_eq!(choose(902), Some((2, 0, false)));
    assert_eq!(choose(911), Some((2, 1, false)));
    assert_eq!(choose(920), Some((2, 1, true)));
    assert_eq!(choose(900), Some((0, 1, true)));
    assert_eq!(choose(910), None);
    assert_eq!(choose(905), Some((5, 0, false)));
    assert_eq!(choose(921), None);
  }
  #[test]
  fn controls_validate_identity_on_a_disposable_child() {
    use std::process::Stdio;
    let mut child = Command::new(
      PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("cmd.exe"),
    )
    .args(["/d", "/q"])
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .spawn()
    .unwrap();
    let mut sample = Monitor::new().sample(0).unwrap();
    let p = sample
      .rows
      .iter_mut()
      .find(|p| p.pid == child.id())
      .unwrap();
    if p.session != 0 {
      unsafe {
        p.started += 1;
        assert!(!apply_control(p, 47));
        p.started -= 1;
        assert!(child.try_wait().unwrap().is_none());
        assert!(apply_control(p, 41));
        if apply_control(p, 86) {
          assert_eq!(info::extra(p.key(), "", 1 << 63).io, "Low");
        }
        assert!(apply_control(p, 81));
        assert_eq!(info::extra(p.key(), "", 1 << 55).priority, "2");
        assert!(apply_control(p, 47));
      }
    }
    child.wait().unwrap();
  }
  #[test]
  fn collapsed_groups_export_once_and_respect_filters() {
    let mut v = View::default();
    for pid in 1..=2 {
      v.sample.rows.push(Process {
        pid,
        name: format!("job{pid}"),
        ..Default::default()
      });
    }
    v.rebuild();
    v.browser.folded.insert(v.browser.groups[0].id.clone());
    v.rebuild();
    assert_eq!(export(&v, false).lines().count(), 3);
    v.query = "job1".into();
    v.rebuild();
    assert_eq!(export(&v, false).lines().count(), 2);
  }
  #[test]
  fn csv_quotes_and_neutralizes_formulas() {
    assert_eq!(quote("  =1+1"), "\"'  =1+1\"");
    assert_eq!(quote("a,\"b\""), "\"a,\"\"b\"\"\"");
  }
}
