use super::*;
use config::{BAR, PANEL, *};
pub const SECTIONS: [&str; 5] = [
  "Tray",
  "Desktop monitor",
  "Taskbar monitor",
  "Thresholds",
  "Planned",
];
pub const NAMES: [&str; METRICS] = [
  "CPU",
  "Memory",
  "GPU",
  "Disk active",
  "Battery",
  "CPU clock",
  "Disk read",
  "Disk write",
  "Download",
  "Upload",
  "GPU memory",
  "Battery power",
  "Drive temperature",
];
pub const UNITS: [&str; METRICS] = [
  "%", "%", "%", "%", "%", "GHz", "MB/s", "MB/s", "MB/s", "MB/s", "GB", "W", "°C",
];
pub const TINT: [u32; 5] = [0x1184df, 0x13886c, 0x9960dc, 0xc96b11, 0x505868];

pub fn readings(f: &performance::Frame) -> [Option<f64>; METRICS] {
  let mut r = [None; METRICS];
  for d in &f.devices {
    for c in &d.charts {
      let Some(v) = c.value else { continue };
      let i = match (d.id.as_str(), c.name.as_str()) {
        ("cpu", "Utilization") => 0,
        ("memory", "Utilization") => 1,
        (_, "Busiest engine") if d.name.starts_with("GPU") => 2,
        (_, "Active time") => 3,
        ("battery", "Charge") => 4,
        ("cpu", "Speed") => 5,
        (s, "Read") if s.starts_with("Disk ") => 6,
        (s, "Write") if s.starts_with("Disk ") => 7,
        (_, "Receive") => 8,
        (_, "Send") => 9,
        (_, "Dedicated") if d.name.starts_with("GPU") => 10,
        ("battery", "Power") => 11,
        (s, "Temperature") if s.starts_with("Disk ") => 12,
        _ => continue,
      };
      let v = v.abs()
        / match i {
          5 => 1000.,
          6..=9 => 1048576.,
          10 => 1073741824.,
          _ => 1.,
        };
      let prev = r[i].unwrap_or(0.);
      r[i] = Some(if (6..=10).contains(&i) {
        prev + v
      } else {
        v.max(prev)
      });
    }
  }
  r
}
pub fn value(i: usize, v: Option<f64>, unit: bool) -> String {
  let bits = matches!(i, 8 | 9) && draw::in_bits();
  let suffix = match (unit, bits) {
    (false, _) => "",
    (_, true) => "Mbps",
    _ => UNITS[i],
  };
  v.map(|n| if bits { n * 8.388608 } else { n }).map_or_else(
    || "—".into(),
    |n| {
      if i <= 4 || i == 12 {
        format!("{n:.0}{suffix}")
      } else {
        format!("{n:.1}{suffix}")
      }
    },
  )
}
const RESET: usize = COUNT;
const QUICK: usize = COUNT + 1;
const ORIGINAL: usize = COUNT + 2;
pub struct Row {
  pub title: &'static str,
  pub hint: &'static str,
  pub key: usize,
  pub choices: &'static [&'static str],
}
impl Row {
  fn new(
    key: usize,
    title: &'static str,
    hint: &'static str,
    choices: &'static [&'static str],
  ) -> Self {
    Self {
      title,
      hint,
      key,
      choices,
    }
  }
  pub fn label(&self, c: &Config) -> String {
    match self.key {
      RESET => "Reset all".into(),
      QUICK => "Open panel".into(),
      ORIGINAL => "Open menu".into(),
      i if (HIGH..DESK).contains(&i) => {
        let limit = |x| {
          if c.0[x] == 0 {
            "Off".to_string()
          } else {
            format!("{}{}", c.0[x], UNITS[(i - HIGH) / 2])
          }
        };
        format!("{}     /     {}", limit(i), limit(i + 1))
      }
      i if i == DESK + 13 || i == BAR + 13 => format!("{} px", c.0[i] as usize * 16),
      i if self.choices.is_empty() => if c.0[i] == 0 { "Off" } else { "On" }.into(),
      i => self.choices[c.0[i] as usize].into(),
    }
  }
}
pub struct Page {
  pub c: Config,
  pub section: usize,
  pub rows: Vec<Row>,
  pub query: String,
  pub first: usize,
  pub focus: usize,
  pub status: &'static str,
  pub data: [Option<f64>; METRICS],
}
pub unsafe fn compatible(hwnd: HWND) -> bool {
  !hwnd.is_null() && !GetPropW(hwnd, w!("TrayPulse.ComponentsV1")).is_null()
}
pub unsafe fn tray() -> HWND {
  FindWindowW(w!("TrayPulseToolkit"), null())
}
/// The first section button.
pub const NAV_TOP: i32 = STRIP + 4;
impl Page {
  pub fn new() -> Self {
    let mut p = Self {
      c: Config::read(),
      section: 0,
      rows: vec![],
      query: String::new(),
      first: 0,
      focus: 0,
      status: "",
      data: [None; METRICS],
    };
    p.rebuild();
    p
  }
  pub fn rebuild(&mut self) {
    self.first = 0;
    self.focus = 0;
    let row = Row::new;
    let mut rows = match self.section {
      0 => vec![
        row(
          CPU_ICON,
          "CPU icon",
          "Show processor usage in the notification area",
          &[],
        ),
        row(RAM_ICON, "Memory icon", "Show physical memory usage", &[]),
        row(
          STYLE,
          "Icon style",
          "Keep the original gauges or choose a shared design",
          &["Original", "Logo", "Trend", "Share", "Number", "Runner"],
        ),
        row(
          CARD,
          "Hover card",
          "Point at an icon to see live readings",
          &[],
        ),
        row(
          RIGHT,
          "Right-click",
          "Left-click opens Processes",
          &["Classic menu", "Quick panel"],
        ),
        row(
          KEY,
          "Global shortcut",
          "Open the quick panel from any application",
          &[
            "Off",
            "Ctrl + Alt + Esc",
            "Ctrl + Alt + P",
            "Ctrl + Alt + T",
            "Ctrl + Alt + Q",
          ],
        ),
        row(QUICK, "Quick panel", "Live readings and busiest apps", &[]),
        row(
          ORIGINAL,
          "Tray controls",
          "CPU cores, keep awake, monitor power and quit",
          &[],
        ),
      ],
      1 | 2 => {
        let desk = self.section == 1;
        let b = if desk { DESK } else { BAR };
        let mut v = vec![
          row(
            b,
            SECTIONS[self.section],
            if desk {
              "Right-click for quick controls"
            } else {
              "Floats along the work area edge to keep taskbar buttons accessible"
            },
            &[],
          ),
          row(
            b + 1,
            "Layout",
            "Arrange readings across or down",
            &["Panel", "Strip"],
          ),
          row(
            b + 2,
            "Click-through",
            "Pass pointer input to windows underneath",
            &[],
          ),
          row(
            b + 3,
            "Always on top",
            "Hide automatically over full-screen applications",
            &[],
          ),
          row(
            b + 4,
            "Style",
            "Display live readings",
            &["Figures", "Curves", "Gauges", "Capsules"],
          ),
          row(
            b + 5,
            "Opacity",
            "Background and text",
            &["100%", "90%", "75%", "60%"],
          ),
          row(
            b + 6,
            "Text size",
            "Scales with display DPI",
            &["Small", "Medium", "Large", "Extra large"],
          ),
          row(b + 7, "Labels", "Show the reading name", &[]),
          row(b + 8, "Units", "Include units with values", &[]),
          row(b + 9, "Bars", "Show relative load below the value", &[]),
          row(
            b + 10,
            "Color",
            "Accent for readings and charts",
            &["Blue", "Jade", "Violet", "Amber", "Slate"],
          ),
          row(
            b + 11,
            "Display",
            "Falls back to primary if disconnected",
            &[
              "Primary",
              "Display 1",
              "Display 2",
              "Display 3",
              "Display 4",
              "Display 5",
              "Display 6",
              "Display 7",
              "Display 8",
            ],
          ),
          row(
            b + 12,
            "Position",
            if desk {
              "Choose a corner or drag the unlocked monitor"
            } else {
              "Automatic follows the taskbar edge"
            },
            &[
              "Automatic",
              "Top left",
              "Top right",
              "Bottom left",
              "Bottom right",
            ],
          ),
          row(b + 13, "Offset", "Distance from the anchor", &[]),
          row(
            b + 14,
            "Font",
            "Choose a Windows typeface",
            &["Segoe UI", "Consolas", "Arial"],
          ),
        ];
        if desk {
          v.insert(
            3,
            row(LOCK, "Lock position", "Prevent accidental dragging", &[]),
          )
        }
        for (i, name) in NAMES.iter().enumerate() {
          v.push(row(
            b + 15 + i,
            name,
            "Show this reading when available",
            &[],
          ))
        }
        v
      }
      3 => {
        let mut v = vec![row(
          HOLD,
          "Warning duration",
          "Time above a threshold before changing color",
          &[
            "Immediately",
            "1 second",
            "3 seconds",
            "5 seconds",
            "10 seconds",
          ],
        )];
        for (i, name) in NAMES.iter().enumerate() {
          v.push(row(HIGH + i * 2, name, "High  /  Critical", &[]))
        }
        v.push(row(
          RESET,
          "Reset thresholds",
          "Clear all limits and warning duration",
          &[],
        ));
        v
      }
      _ => vec![],
    };
    let q = self.query.to_lowercase();
    rows.retain(|r| r.title.to_lowercase().contains(&q) || r.hint.to_lowercase().contains(&q));
    self.rows = rows
  }
  pub fn slots(l: Layout) -> usize {
    ((l.height - FOOT - settings::CARDS) / settings::CARD).max(1) as usize
  }
  pub fn scroll(&mut self, l: Layout, delta: isize) {
    self.focus = self
      .focus
      .saturating_add_signed(delta)
      .min(self.rows.len().saturating_sub(1));
    self.first = self
      .first
      .min(self.focus)
      .max((self.focus + 1).saturating_sub(Self::slots(l)));
  }
  pub unsafe fn change(&mut self, hwnd: HWND) {
    let Some(row) = self.rows.get(self.focus) else {
      return;
    };
    let k = row.key;
    let mut c = Config::read();
    self.c = c;
    let target = tray();
    if k == QUICK || k == ORIGINAL {
      if target.is_null() {
        self.status = "Start TrayPulse Toolkit to use tray controls"
      } else {
        if compatible(target) {
          PostMessageW(target, if k == QUICK { PANEL } else { MENU }, 0, 0);
        } else {
          self.status = "Restart with the matching Win32 tray executable"
        }
      }
      return;
    }
    if k == RESET {
      c.0[HOLD..DESK].fill(0)
    } else if (HIGH..DESK).contains(&k)
      || !row.choices.is_empty()
      || k == DESK + 13
      || k == BAR + 13
    {
      let m = CreatePopupMenu();
      if m.is_null() {
        return;
      }
      let threshold = (HIGH..DESK).contains(&k);
      let mut items = vec![];
      for n in 0..=usize::from(threshold) {
        let menu = if threshold {
          let sub = CreatePopupMenu();
          AppendMenuW(
            m,
            MF_POPUP,
            sub as usize,
            info::wide(["High", "Critical"][n]).as_ptr(),
          );
          sub
        } else {
          m
        };
        let mut add = |x: u8, label: &str| {
          items.push((k + n, x));
          AppendMenuW(
            menu,
            if c.0[k + n] == x { MF_CHECKED } else { 0 },
            items.len(),
            info::wide(label).as_ptr(),
          );
        };
        if threshold {
          add(0, "Off");
          for x in [
            1, 2, 3, 4, 5, 8, 10, 15, 20, 25, 30, 40, 50, 60, 70, 75, 80, 85, 90, 95, 100,
          ] {
            add(x, &format!("{}{}", x, UNITS[(k - HIGH) / 2]))
          }
        } else if row.choices.is_empty() {
          for x in 0..=20 {
            add(x, &format!("{} px", x as usize * 16))
          }
        } else {
          for (x, label) in row.choices.iter().enumerate() {
            add(x as u8, label)
          }
        }
      }
      if threshold {
        AppendMenuW(m, 0, 999, w!("Reset reading"));
      }
      let mut p: POINT = zeroed();
      GetCursorPos(&mut p);
      let cmd = TrackPopupMenu(m, TPM_RETURNCMD, p.x, p.y, 0, hwnd, null());
      DestroyMenu(m);
      if cmd == 999 {
        c.0[k..k + 2].fill(0)
      } else if cmd > 0 {
        let (key, x) = items[cmd as usize - 1];
        c.0[key] = x;
        if threshold && c.0[k + 1] > 0 && c.0[k] >= c.0[k + 1] {
          self.status = "Critical must be higher than High";
          return;
        }
      } else {
        return;
      }
    } else {
      c.0[k] ^= 1;
      if k <= RAM_ICON
        && c.0[..2] == [0, 0]
        && MessageBoxW(
          hwnd,
          w!("Hide both icons? Launch TrayPulse Toolkit again to open the tray menu."),
          w!("TrayPulse"),
          MB_OKCANCEL | MB_ICONWARNING,
        ) != IDOK
      {
        return;
      }
      for b in [DESK, BAR] {
        if c.0[b + 15..b + 15 + METRICS].iter().all(|&x| x == 0) {
          self.status = "Keep at least one reading";
          return;
        }
      }
    }
    if c.save() {
      self.c = c;
      self.status = if target.is_null() {
        "Saved for next tray launch"
      } else if !compatible(target) || PostMessageW(target, APPLY, 0, 0) == 0 {
        "Saved · restart tray to apply"
      } else {
        "Saved"
      }
    } else {
      self.status = "Could not save settings"
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn all_settings_reachable_at_minimum_window_size() {
    let mut p = Page::new();
    p.c = Config::default();
    let l = Layout::new(850, 500, false);
    let mut seen = [false; COUNT];
    for i in 0..4 {
      p.section = i;
      p.rebuild();
      for row in &p.rows {
        if row.key < COUNT {
          seen[row.key] = true;
          if (HIGH..DESK).contains(&row.key) {
            seen[row.key + 1] = true
          }
          assert!(!row.label(&p.c).is_empty());
        }
      }
      p.scroll(l, 100);
      assert_eq!(p.focus + 1, p.rows.len());
      assert_eq!(p.first + Page::slots(l), p.rows.len());
    }
    assert!(seen.into_iter().all(|b| b));
    p.query = "cpu clock".into();
    p.rebuild();
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.rows[0].key, HIGH + 10);
  }
}
