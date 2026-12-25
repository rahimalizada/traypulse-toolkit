use super::*;
use tools::{add, sub};

fn parse_time(s: &str) -> Option<i64> {
  use windows_sys::Win32::System::Time::*;
  let s = s.trim();
  if let Ok(t) = s.parse::<i64>() {
    return (1..=32503680000).contains(&t).then_some(t * TICK);
  }
  let parts = s
    .split(['-', ':', ' '])
    .map(str::parse::<u16>)
    .collect::<Result<Vec<_>, _>>()
    .ok()?;
  if !(5..=6).contains(&parts.len()) {
    return None;
  }
  unsafe {
    let local = SYSTEMTIME {
      wYear: parts[0],
      wMonth: parts[1],
      wDay: parts[2],
      wHour: parts[3],
      wMinute: parts[4],
      wSecond: parts.get(5).copied().unwrap_or(0),
      wDayOfWeek: 0,
      wMilliseconds: 0,
    };
    let mut utc = zeroed();
    let mut ft = zeroed();
    if TzSpecificLocalTimeToSystemTime(null(), &local, &mut utc) == 0
      || SystemTimeToFileTime(&utc, &mut ft) == 0
    {
      return None;
    }
    let t = (((ft.dwHighDateTime as i64) << 32) + ft.dwLowDateTime as i64) / 10_000_000 - EPOCH;
    (1..=32503680000).contains(&t).then_some(t * TICK)
  }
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
unsafe fn confirm(hwnd: HWND, msg: &str) -> bool {
  MessageBoxW(
    hwnd,
    info::wide(msg).as_ptr(),
    w!("TrayPulse — History"),
    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
  ) == IDYES
}
pub const HEADERS: [&str; 6] = ["Peak CPU", "Seen", "PID", "Started", "Points", "State"];
pub fn label(i: usize) -> &'static str {
  if i < FIELDS {
    COLUMNS[i]
  } else {
    HEADERS[i - FIELDS]
  }
}
/// The two views in the toolbar, shorter when space is tight.
pub fn views(l: Layout) -> [(i32, &'static str); 2] {
  if l.width < 1190 {
    [(66, "System"), (72, "Process")]
  } else {
    [(112, "System history"), (130, "Process observation")]
  }
}
pub fn pill_width(l: Layout) -> i32 {
  (l.width - 205) / 6
}
pub fn field_width(i: usize) -> i32 {
  if i == 19 {
    175
  } else {
    96
  }
}
pub fn name_width(p: &Page, l: Layout) -> i32 {
  let count = if p.q.watch {
    574
  } else {
    (p.columns[p.q.range as usize].count_ones() as i32) * 96
  };
  (l.width - count - 145).max(190)
}
impl Page {
  fn clear_cursor(&mut self) {
    self.q.from = 0;
    self.q.to = 0;
    self.hover = None;
  }
  fn zoom(&mut self, center: i64, span: i64) {
    self.q.span = span.clamp(10 * TICK, 365 * DAY);
    self.q.end = (center + self.q.span / 2).min(now()).max(self.q.span);
    self.clear_cursor()
  }
  fn names(&self) -> Vec<String> {
    NAMES
      .iter()
      .map(|v| v.to_string())
      .chain(self.result.data.metrics.iter().cloned())
      .collect()
  }
  fn metric(&mut self, name: String, mode: usize) {
    match mode {
      1 if self.lanes.len() < 12 => {
        self.lanes.push(Lane::new(&name));
        self.lane = self.lanes.len() - 1;
      }
      2 => self.lanes[self.lane].overlay = Some(name),
      0 => self.lanes[self.lane].name = name,
      _ => self.notice = "Up to 12 lanes".into(),
    }
  }
  /// Tooltips of the buttons, at the places `history_input` reads.
  pub(crate) fn hints(&self, l: Layout, add: &mut impl FnMut(i32, i32, i32, i32, &str)) {
    let w = l.width;
    let go = "Go to process\nShows the selected process on the Processes page.";
    let more = "More\nRecording, storage, events and keyboard controls.";
    add(w - 45, 48, 32, 32, more);
    add(w - 85, 48, 32, 32, go);
    let [system, watch] = views(l).map(|v| v.0);
    let edge = w - 110 - watch;
    let text = "Process observation\nThe recorded runs of the program you watch.";
    add(edge, 48, watch, 32, text);
    let text = "System history\nThe recorded readings of the whole computer.";
    add(edge - system, 48, system, 32, text);
    let live = if self.q.end == 0 {
      "Live (Space)\nThe charts follow the newest readings. Click to stay at this time."
    } else {
      "Paused (Space)\nThe charts stay at this time. Click to follow the newest readings."
    };
    add(edge - system - 74, 48, 64, 32, live);
    let pill = pill_width(l);
    for (i, name) in NAMES.iter().take(6).enumerate() {
      let text = format!(
        "{name}\nClick to show it in the current lane. Drag it onto a lane to compare, or click its right end for a lane of its own."
      );
      add(MARGIN + i as i32 * pill, STRIP, pill - 5, 30, &text);
    }
    let text = "More readings\nChoose any recorded reading for the current lane.";
    add(w - 187, STRIP, 108, 30, text);
    let text = "Add lane\nAdds a chart below the others for another reading.";
    add(w - 70, STRIP, 50, 30, text);
    for (_, top, _) in self.bands(l) {
      let text = "Overlay\nDraws a second reading over this lane.";
      add(300, top, 240, 28, text);
      if self.lanes.len() > 1 {
        add(
          w - 45,
          top + 3,
          28,
          25,
          "Remove lane\nTakes this chart away. The recording stays.",
        );
      }
    }
    let table = self.table(l);
    let y = table - UNDER + 27;
    let text = "Time span\nChoose how much time the charts show.";
    add(23, y, 98, 30, text);
    let text = "Now\nReturns to the newest readings, or stays at this time.";
    add(w - 65, y, 40, 30, text);
    if self.q.watch {
      let text = if self.result.watch.on {
        "Stop observation\nStops recording the watched program."
      } else {
        "Resume\nRecords the watched program again."
      };
      add(w - 205, table, 110, LINE, text);
      let text = "Delete\nRemoves what was recorded about the watched program.";
      add(w - 92, table, 72, LINE, text);
      return;
    }
    let text = "Moment\nLists the processes at one point in time.";
    add(150, table + 8, 78, 30, text);
    let text = "Range\nLists the processes over the selected time.";
    add(230, table + 8, 78, 30, text);
    if self.q.to > self.q.from {
      let text = "Zoom to selection\nShows only the selected time in the charts.";
      add(322, table, 117, LINE, text);
    }
    let text = "Columns\nChoose which columns the list shows.";
    add(w - 126, table + 8, 98, 30, text);
  }
  unsafe fn picker(&mut self, hwnd: HWND, mode: usize) {
    let m = CreatePopupMenu();
    let names = self.names();
    let mut groups = HashMap::new();
    for (i, s) in names.iter().enumerate() {
      let menu = if let Some((group, _)) = s.split_once(" · ") {
        *groups.entry(group).or_insert_with(|| sub(m, group))
      } else {
        m
      };
      add(menu, i + 1, s, self.lanes[self.lane].name == *s)
    }
    if mode == 2 {
      add(m, 900, "Remove overlay", false)
    }
    let n = popup(hwnd, m);
    if n == 900 {
      self.lanes[self.lane].overlay = None
    } else if n > 0 {
      self.metric(names[n - 1].clone(), mode)
    }
  }
  unsafe fn menu(&self, hwnd: HWND, kind: usize) -> usize {
    let m = CreatePopupMenu();
    let c = &self.result.settings;
    match kind {
      1 => {
        for (i, (s, label)) in SPANS.iter().enumerate() {
          add(m, 100 + i, label, self.q.span == *s)
        }
        add(m, 6, "Zoom to selection", false);
        add(m, 2, "Follow live", self.q.end == 0);
        let events = sub(m, "Events and peaks");
        if self.result.data.events.is_empty() {
          add(events, 0, "No recorded events", false)
        }
        for (i, (at, text)) in self.result.data.events.iter().enumerate() {
          add(
            events,
            500 + i,
            &format!("{}   {text}", stamp(*at, true)),
            false,
          )
        }
      }
      2 => {
        for i in 0..if self.q.range { 18 } else { 16 } {
          add(
            m,
            200 + i,
            label(i),
            self.columns[self.q.range as usize] & (1 << i) != 0,
          )
        }
        add(m, 218, "Reset columns", false)
      }
      3 => {
        add(m, 7, "Go to process", false);
        add(m, 8, "Copy name", false);
        add(m, 9, "Copy name and PID", false);
        add(m, 10, "Overlay process curve", self.q.curve.is_some());
      }
      _ => {
        add(
          m,
          1,
          if self.result.recording {
            "Stop recording"
          } else {
            "Start local recording…"
          },
          false,
        );
        add(m, 2, "Follow live", self.q.end == 0);
        add(m, 6, "Zoom to selection", false);
        add(m, 3, "Show peaks", self.peaks);
        add(m, 4, "Copy chart data", false);
        add(m, 5, "Reload recordings", false);
        if !self.result.watch.name.is_empty() {
          add(
            m,
            11,
            if self.result.watch.on {
              "Stop observation"
            } else {
              "Resume observation"
            },
            false,
          )
        }
        add(m, 12, "Delete observation…", false);
        let storage = sub(m, "Storage and recording");
        add(
          storage,
          0,
          &format!(
            "{} used · {}",
            bytes(self.result.size as f64),
            c.root.display()
          ),
          false,
        );
        add(storage, 13, "Open history folder", false);
        add(storage, 14, "Change folder…", false);
        add(storage, 15, "Use default folder", false);
        let days = sub(storage, "Keep history");
        for (i, n) in [1, 7, 30, 90, 365].iter().enumerate() {
          add(days, 300 + i, &format!("{n} days"), c.days == *n)
        }
        let quota = sub(storage, "Disk limit");
        for (i, n) in [32, 128, 512, 2048, 4096].iter().enumerate() {
          add(quota, 310 + i, &format!("{n} MiB"), c.quota == n * MIB)
        }
        let precision = sub(storage, "Compact to minute frames after");
        for (i, n) in [1, 7, 30, 365].iter().enumerate() {
          add(precision, 320 + i, &format!("{n} days"), c.precision == *n)
        }
        let count = sub(storage, "Busiest processes per frame");
        for (i, n) in [0, 20, 40, 512].iter().enumerate() {
          add(count, 330 + i, &n.to_string(), c.limit == *n)
        }
        add(storage, 16, "Device readings", c.devices);
        add(
          storage,
          17,
          "Process disk and network when available",
          c.activity,
        );
        add(storage, 18, "Clear all history…", false);
        add(m, 19, "Keyboard and mouse controls", false);
      }
    }
    popup(hwnd, m)
  }
}
impl Window {
  pub(crate) unsafe fn history_prompt(&mut self, hwnd: HWND, save: bool) {
    let p = self.timeline.as_mut().unwrap();
    let mode = std::mem::take(&mut p.prompt);
    p.notice.clear();
    if save {
      let mut buf = vec![0u16; 32768];
      GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32);
      let s = info::string(&buf);
      if mode == 14 {
        let path = PathBuf::from(s.trim().trim_matches('"'));
        if path.is_absolute()
          && confirm(
            hwnd,
            "Use a new History subfolder here? Existing records stay in their original folder.",
          )
        {
          let mut c = p.result.settings.clone();
          c.root = path.join("TrayPulse History");
          p.action = Some(Action::Settings(c))
        } else {
          p.notice = "Enter an absolute local folder path.".into()
        }
      } else if let Some((a, b)) = s
        .split_once("..")
        .and_then(|(a, b)| Some((parse_time(a)?, parse_time(b)?)))
        .filter(|(a, b)| a < b && b - a <= 365 * DAY && *b <= now())
      {
        p.q.end = b;
        p.q.span = b - a;
        p.clear_cursor();
      } else {
        p.notice =
          "Use local YYYY-MM-DD HH:MM .. YYYY-MM-DD HH:MM, up to 365 days ending by now.".into()
      }
    }
    SetWindowTextW(self.edit, info::wide(&p.search).as_ptr());
    SetFocus(hwnd);
    p.pending = true;
    self.tick();
    self.update(hwnd)
  }
  unsafe fn history_action(&mut self, hwnd: HWND, id: usize) {
    let p = self.timeline.as_mut().unwrap();
    let mut c = p.result.settings.clone();
    const HELP:&str="Click to pin a moment. Drag to select a range. Wheel zooms. Drag the overview to pan.\nDrag lane titles to reorder, dividers to resize or a metric onto a chart to overlay.\n\nLeft / Right steps through samples. Shift steps ten. Home jumps to the first sample. End follows live. Escape clears. Ctrl+F searches. Ctrl+C copies. F5 reloads.";
    match id {
      0 => {}
      1 => {
        let question=format!("Record performance and process names locally while this window is open?\n\n{}\nUp to {} days and {} MiB.",c.root.display(),c.days,c.quota/MIB);
        if p.result.recording || confirm(hwnd, &question) {
          p.action = Some(Action::Record)
        }
      }
      2 => {
        p.q.end = if p.q.end == 0 { now() } else { 0 };
        p.clear_cursor()
      }
      3 => p.peaks = !p.peaks,
      4 => tools::clipboard(hwnd, &p.export()),
      5 => p.action = Some(Action::Refresh),
      6 => {
        if p.q.to > p.q.from {
          p.q.span = p.q.to - p.q.from;
          p.q.end = p.q.to;
          p.clear_cursor()
        } else {
          p.notice = "Drag across the chart to select a range.".into()
        }
      }
      7..=10 => {
        if let Some(r) = p.selection() {
          let key = r.task.key;
          match id {
            7 => {
              self.connection_target = Some(key);
              self.switch_page(hwnd, "Processes");
              self.tick();
            }
            8 => tools::clipboard(hwnd, &r.task.name),
            9 => tools::clipboard(hwnd, &format!("{} ({})", r.task.name, key.0)),
            _ => {
              p.q.curve = if p.q.curve == Some(key) {
                None
              } else {
                Some(key)
              }
            }
          }
        } else {
          p.notice = "Select a process first.".into()
        }
      }
      11 => p.action = Some(Action::ToggleWatch),
      12 | 18 => {
        let msg = if id == 12 {
          "Stop and delete the process observation?"
        } else {
          "Stop recording and delete all local history and observations in this folder?"
        };
        if confirm(hwnd, msg) {
          p.action = Some(Action::Clear(id == 12));
          p.q.run = None;
          p.q.curve = None;
          p.clear_cursor();
        }
      }
      13 => {
        if c.root.is_dir() {
          if let Some(root) = std::env::var_os("SystemRoot") {
            let _ = std::process::Command::new(PathBuf::from(root).join("explorer.exe"))
              .arg(c.root)
              .spawn();
          }
        } else {
          p.notice = "No history folder yet.".into()
        }
      }
      14 | 110 => {
        p.prompt = id;
        let text = if id == 14 {
          p.notice = "Enter a parent folder above · Enter applies · Esc cancels".into();
          c.root.parent().unwrap_or(&c.root).display().to_string()
        } else {
          p.notice = "Edit local start .. end above · Enter applies · Esc cancels".into();
          format!(
            "{} .. {}",
            &stamp(p.result.data.start, true)[..19],
            &stamp(p.result.data.end, true)[..19]
          )
        };
        SetWindowTextW(self.edit, info::wide(&text).as_ptr());
        focus_search(self.edit);
        SendMessageW(self.edit, EM_SETSEL, 0, -1);
      }
      19 => {
        MessageBoxW(
          hwnd,
          info::wide(HELP).as_ptr(),
          w!("History controls"),
          MB_OK,
        );
      }
      100..=109 => {
        p.q.span = SPANS[id - 100].0;
        p.q.end = 0;
        p.clear_cursor()
      }
      200..=218 => {
        let mask = &mut p.columns[p.q.range as usize];
        if id == 218 {
          *mask = if p.q.range { 63 | (3 << 16) } else { 63 }
        } else {
          *mask ^= 1 << (id - 200)
        }
        p.shift = 0;
        let path = storage::default_root().with_file_name("history-columns.txt");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, format!("{} {}\n", p.columns[0], p.columns[1]));
      }
      500..=580 => {
        if let Some(&(at, _)) = p.result.data.events.get(id - 500) {
          p.zoom(at, 5 * MINUTE);
          p.q.from = at;
          p.q.to = at;
          p.q.range = false
        }
      }
      _ => {
        match id {
          15 => c.root = storage::default_root(),
          16 => c.devices = !c.devices,
          17 => c.activity = !c.activity,
          300..=304 => c.days = [1, 7, 30, 90, 365][id - 300],
          310..=314 => c.quota = [32, 128, 512, 2048, 4096][id - 310] * MIB,
          320..=323 => c.precision = [1, 7, 30, 365][id - 320],
          330..=333 => c.limit = [0, 20, 40, 512][id - 330],
          _ => return,
        }
        let warning="Apply the shorter retention or lower precision? Older data may be permanently deleted or compacted.";
        if (c.days >= p.result.settings.days
          && c.quota >= p.result.settings.quota
          && c.precision >= p.result.settings.precision)
          || confirm(hwnd, warning)
        {
          p.action = Some(Action::Settings(c))
        }
      }
    }
  }

  pub(crate) unsafe fn history_input(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) {
    let l = self.layout;
    let p = self.timeline.as_mut().unwrap();
    let mut id = 0;
    let mut pt = POINT {
      x: lp as i16 as i32,
      y: (lp >> 16) as i16 as i32,
    };
    if matches!(msg, WM_CONTEXTMENU | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
      ScreenToClient(hwnd, &mut pt);
    }
    let x = pt.x * 96 / self.dpi;
    let y = pt.y * 96 / self.dpi;
    let table = p.table(l);
    let bands = p.bands(l);
    let lane = bands.iter().find(|(_, a, h)| y >= *a && y < a + h).copied();
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    let mut query = true;
    match msg {
      WM_KEYDOWN => match wp as u16 {
        VK_ESCAPE => {
          p.clear_cursor();
          p.q.curve = None;
          p.notice.clear();
        }
        VK_F5 => id = 5,
        VK_C if ctrl => id = if p.selected.is_some() { 9 } else { 4 },
        VK_SPACE => id = 2,
        VK_END => {
          p.q.end = 0;
          p.clear_cursor()
        }
        VK_RETURN => id = 7,
        VK_LEFT | VK_RIGHT | VK_HOME => {
          let points = &p.result.data.points;
          if !points.is_empty() {
            let i = if p.q.to == 0 {
              points.len() - 1
            } else {
              points
                .partition_point(|pnt| pnt.at <= p.q.to)
                .saturating_sub(1)
            };
            let delta = if shift { 10 } else { 1 };
            let i = if wp as u16 == VK_HOME {
              0
            } else if wp as u16 == VK_LEFT {
              i.saturating_sub(delta)
            } else {
              (i + delta).min(points.len() - 1)
            };
            p.q.to = points[i].at;
            p.q.from = p.q.to;
            p.q.end = p.result.data.end;
            p.q.range = false;
            p.hover = None;
          }
        }
        VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR => {
          let step = if matches!(wp as u16, VK_NEXT | VK_PRIOR) {
            p.slots(l)
          } else {
            1
          };
          let i = p
            .visible
            .iter()
            .position(|&i| Some(p.result.data.rows[i].task.key) == p.selected);
          let pos = if matches!(wp as u16, VK_UP | VK_PRIOR) {
            i.unwrap_or(0).saturating_sub(step)
          } else {
            i.map_or(0, |i| i + step)
              .min(p.visible.len().saturating_sub(1))
          };
          if let Some(&n) = p.visible.get(pos) {
            p.selected = Some(p.result.data.rows[n].task.key);
            p.first = p.first.clamp((pos + 1).saturating_sub(p.slots(l)), pos);
          }
          query = false;
        }
        _ => return,
      },
      WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
        let delta = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
        if y >= table {
          if shift || msg == WM_MOUSEHWHEEL {
            p.shift = p
              .shift
              .saturating_add_signed(delta)
              .min((p.columns[p.q.range as usize].count_ones() as usize).saturating_sub(1))
          } else {
            p.first = p
              .first
              .saturating_add_signed(delta * 3)
              .min(p.visible.len().saturating_sub(p.slots(l)))
          }
          query = false;
        } else if x < LEFT || lane.is_some_and(|(_, a, _)| y - a < 30) {
          p.offset = p.offset.saturating_add_signed(delta).min(p.lanes.len() - 1);
          query = false
        } else {
          let span = p.result.data.end - p.result.data.start;
          p.zoom(p.at(l, x), if delta < 0 { span / 2 } else { span * 2 })
        }
      }
      WM_MOUSEMOVE => {
        query = false;
        let t = p.at(l, x);
        let hover = if lane.is_some() && x >= LEFT && x <= l.width - LEFT {
          Some(t)
        } else {
          None
        };
        if hover == p.hover && p.drag.is_none() {
          return;
        }
        p.hover = hover;
        match p.drag {
          Some(Drag::Select(start)) => {
            p.q.from = start.min(t);
            p.q.to = start.max(t);
            p.q.range = p.q.to - p.q.from > 1;
          }
          Some(Drag::Split) => p.split = y - l.height * SPLIT / 100,
          Some(Drag::Nav(start, old)) => {
            let full = (p.result.data.end.max(now()) - p.result.data.earliest).max(1);
            p.q.end = (old + (x as i64 - start) * full / (l.width - 203).max(1) as i64)
              .clamp(p.result.data.earliest.min(now()), now());
          }
          _ => {}
        }
      }
      WM_LBUTTONUP => {
        let Some(drag) = p.drag.take() else { return };
        ReleaseCapture();
        match drag {
          Drag::Select(start) => {
            let t = p.at(l, x);
            p.q.from = start.min(t);
            p.q.to = start.max(t);
            p.q.range = p.q.to - p.q.from > 1;
            p.hover = None
          }
          Drag::Pill(i) => {
            if let Some((j, a, h)) = lane {
              p.lane = j;
              p.metric(
                NAMES[i].into(),
                if y - a < 6 || a + h - y < 6 { 1 } else { 2 },
              )
            } else {
              p.metric(NAMES[i].into(), 0)
            }
          }
          Drag::Lane(i) => {
            if let Some((j, _, _)) = lane {
              p.lanes.swap(i, j);
              p.lane = j;
              if i == j {
                p.picker(hwnd, 0)
              }
            }
          }
          Drag::Size(i, start) => {
            if i + 1 < p.lanes.len() {
              let diff = (y - start).clamp(40 - p.lanes[i].weight, p.lanes[i + 1].weight - 40);
              p.lanes[i].weight += diff;
              p.lanes[i + 1].weight -= diff
            }
          }
          Drag::Nav(..) | Drag::Split => {}
        }
      }
      WM_CONTEXTMENU | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
        p.notice.clear();
        let right = msg == WM_CONTEXTMENU;
        if y < STRIP {
          let [system, watch] = views(l).map(|v| v.0);
          let edge = l.width - 110 - watch;
          id = match x {
            _ if x >= l.width - 48 => p.menu(hwnd, 0),
            _ if x >= l.width - 88 => 7,
            _ if (edge..l.width - 108).contains(&x) => {
              p.q.watch = true;
              p.q.run = None;
              p.sort = 19;
              p.desc = true;
              p.first = 0;
              p.q.range = false;
              p.clear_cursor();
              0
            }
            _ if (edge - system..edge).contains(&x) => {
              p.q.watch = false;
              p.q.run = None;
              p.sort = 0;
              p.first = 0;
              p.clear_cursor();
              0
            }
            _ if (edge - system - 76..edge - system - 8).contains(&x) => 2,
            _ => 0,
          };
        } else if y < TOP_Y {
          let i = ((x - MARGIN) / pill_width(l)).max(0) as usize;
          if i < 6 {
            if right || ((x - MARGIN) % pill_width(l)) > pill_width(l) - 18 {
              p.metric(NAMES[i].into(), 1)
            } else {
              p.drag = Some(Drag::Pill(i))
            }
          } else {
            p.picker(hwnd, usize::from(x > l.width - 78))
          }
        } else if let Some((i, a, h)) = lane {
          p.lane = i;
          if right {
            p.picker(hwnd, 2)
          } else if y - a < 30 {
            if x > l.width - 45 && p.lanes.len() > 1 {
              p.lanes.remove(i);
              p.lane = 0;
              p.offset = 0
            } else if (300..540).contains(&x) {
              p.picker(hwnd, 2)
            } else {
              p.drag = Some(Drag::Lane(i))
            }
          } else if a + h - y < 5 && i + 1 < p.lanes.len() {
            p.drag = Some(Drag::Size(i, y))
          } else if p.result.data.points.is_empty() && !p.result.recording && !p.q.watch {
            id = 1
          } else {
            let t = p.at(l, x);
            p.q.end = p.result.data.end;
            p.q.from = t;
            p.q.to = t;
            p.drag = Some(Drag::Select(t))
          }
        } else if y < table {
          if table - y < 20 {
            p.drag = Some(Drag::Split)
          } else if x < 125 || right {
            id = p.menu(hwnd, 1)
          } else if x > l.width - 65 {
            id = 2
          } else {
            p.drag = Some(Drag::Nav(x as i64, p.result.data.end));
            p.clear_cursor()
          }
        } else if y < table + LINE {
          if p.q.watch {
            id = if x > l.width - 90 {
              12
            } else if x > l.width - 205 {
              11
            } else if p.result.watch.name.is_empty() {
              self.switch_page(hwnd, "Processes");
              return;
            } else {
              0
            }
          } else if x > l.width - 130 {
            id = p.menu(hwnd, 2)
          } else if x > l.width - 336 {
            focus_search(self.edit);
            return;
          } else if (150..310).contains(&x) {
            p.q.range = x >= 230;
            if p.q.range && p.q.from == p.q.to {
              p.clear_cursor()
            }
            p.shift = 0;
            p.first = 0
          } else if p.q.to > p.q.from && x >= 310 {
            id = 6
          } else {
            p.clear_cursor()
          }
        } else if y < table + ROWS {
          let mut left = name_width(p, l) + 115;
          let mut sort = 99;
          for field in p.fields() {
            left += field_width(field);
            if x >= left - field_width(field) && x < left {
              sort = field;
              break;
            }
          }
          p.desc = if p.sort == sort { !p.desc } else { sort != 99 };
          p.sort = sort;
          p.first = 0;
          p.rebuild();
          query = false;
        } else if y < l.height - FOOT - services::SUMMARY {
          let pos = p.first + ((y - table - ROWS) / ROW) as usize;
          if let Some(&i) = p.visible.get(pos) {
            let r = &p.result.data.rows[i];
            p.selected = Some(r.task.key);
            if right {
              id = p.menu(hwnd, 3)
            } else if msg == WM_LBUTTONDBLCLK {
              id = 7
            } else if p.q.watch {
              p.q.run = p.selected;
              p.q.end = r.last;
              if p.result.watch.on && now() - r.last < 6 * TICK {
                p.q.end = 0
              }
            } else if x < 48 {
              let name = r.task.name.to_string();
              if !p.expand.remove(&name) {
                p.expand.insert(name);
              }
              p.rebuild();
              query = false
            } else {
              query = false
            }
          }
        } else {
          id = p.menu(hwnd, 0)
        }
        if p.drag.is_some() {
          SetCapture(hwnd);
          query = false
        }
      }
      _ => return,
    }
    if id != 0 {
      self.history_action(hwnd, id)
    }
    if let Some(p) = self.timeline.as_mut().filter(|_| query) {
      p.pending = true;
      self.tick()
    }
    self.update(hwnd);
  }
}
