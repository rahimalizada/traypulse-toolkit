//! Paint a whole frame off-screen and show it in one copy, so nothing flickers.
use super::*;
use std::cell::Cell;
mod about_view;
mod canvas;
mod charts;
mod components_view;
mod connection_table;
mod options;
mod service_table;
mod startup_table;
mod timeline;
pub use canvas::Painter;
use canvas::*;

const METRICS: [(&str, u32); 5] = [
  ("CPU", performance::CPU),
  ("Memory", performance::MEMORY),
  ("Disk", performance::DISK),
  ("Network", performance::NETWORK),
  ("GPU", performance::GPU),
];
pub fn bytes(n: f64) -> String {
  let (base, units) = unit_base();
  for i in (1..=3).rev() {
    let d = base.powi(i);
    if n >= d {
      let u = units[i as usize];
      return if i == 1 {
        format!("{:.0} {u}", n / d)
      } else {
        format!("{:.1} {u}", n / d)
      };
    }
  }
  format!("{n:.0} B")
}
fn unit_base() -> (f64, [&'static str; 4]) {
  match settings::pref(preferences::UNITS) % 3 {
    1 => (1000., ["B", "kB", "MB", "GB"]),
    2 => (1024., ["B", "KiB", "MiB", "GiB"]),
    _ => (1024., ["B", "KB", "MB", "GB"]),
  }
}

pub fn metric(i: usize, v: Option<f64>) -> String {
  match (i, v) {
    (_, None) => "—".into(),
    (0 | 4, Some(n)) => format!("{n:.0}%"),
    (1, Some(n)) => bytes(n),
    (3, Some(n)) if in_bits() => bits(n * 8.),
    (_, Some(n)) => format!("{}/s", bytes(n)),
  }
}
/// Whether network speed is shown in bits.
pub fn in_bits() -> bool {
  settings::pref(preferences::UNITS) >= 3
}
fn bits(n: f64) -> String {
  match n {
    n if n >= 1e9 => format!("{:.1} Gbps", n / 1e9),
    n if n >= 1e6 => format!("{:.1} Mbps", n / 1e6),
    n if n >= 1e3 => format!("{:.0} kbps", n / 1e3),
    _ => format!("{n:.0} bps"),
  }
}

#[derive(Clone, Copy)]
struct Colors {
  base: u32,
  panel: u32,
  field: u32,
  line: u32,
  text: u32,
  muted: u32,
  dim: u32,
  selected: u32,
  accent: u32,
  thumb: u32,
}

fn colors() -> Colors {
  use windows_sys::Win32::System::Registry::*;
  let mut light = 1u32;
  unsafe {
    RegGetValueW(
      HKEY_CURRENT_USER,
      w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
      w!("AppsUseLightTheme"),
      RRF_RT_REG_DWORD,
      null_mut(),
      (&mut light as *mut u32).cast(),
      &mut 4,
    );
  }
  unsafe {
    if settings::high_contrast() {
      let color = |i| GetSysColor(i).swap_bytes() >> 8;
      return Colors {
        base: color(COLOR_WINDOW),
        panel: color(COLOR_WINDOW),
        field: color(COLOR_WINDOW),
        line: color(COLOR_WINDOWTEXT),
        text: color(COLOR_WINDOWTEXT),
        muted: color(COLOR_WINDOWTEXT),
        dim: color(COLOR_WINDOWTEXT),
        selected: color(COLOR_BTNFACE),
        accent: color(COLOR_WINDOWTEXT),
        thumb: color(COLOR_WINDOWTEXT),
      };
    }
  }
  if settings::pref(preferences::THEME) == 2
    || light == 0 && settings::pref(preferences::THEME) == 0
  {
    Colors {
      base: 0x202020,
      panel: 0x2a2a2a,
      field: 0x333333,
      line: 0x3c3c3c,
      text: 0xf5f5f5,
      muted: 0xc2c2c6,
      dim: 0x8f8f98,
      selected: 0x2c4257,
      accent: blend(settings::accent(), 0xffffff, 38),
      thumb: 0x707070,
    }
  } else {
    Colors {
      base: 0xf3f3f3,
      panel: 0xfafafa,
      field: 0xffffff,
      line: 0xe4e4e4,
      text: 0x1b1b1b,
      muted: 0x5d5d60,
      dim: 0x8c8c96,
      selected: 0xd1e2f2,
      accent: settings::accent(),
      thumb: 0xbdbdbd,
    }
  }
}

fn rgb(color: u32) -> u32 {
  color.swap_bytes() >> 8
}
fn blend(base: u32, color: u32, amount: u32) -> u32 {
  let channel = |shift: u32| {
    let a = (base >> shift) & 255;
    let b = (color >> shift) & 255;
    ((a * (100 - amount) + b * amount) / 100) << shift
  };
  channel(16) | channel(8) | channel(0)
}
/// Idle readings are shown short and quiet so busy ones stand out.
fn quiet(s: &str) -> Option<&str> {
  match s {
    "0 B/s" | "0 bps" | "0" => Some("0"),
    "0.0%" | "0%" => Some("0%"),
    "—" => Some("—"),
    _ => None,
  }
}

/// The open page, if it is one that draws itself.
pub type Pages<'a> = (
  Option<&'a performance::Page>,
  Option<&'a history::Page>,
  Option<&'a components::Page>,
  Option<&'a settings::Page>,
  Option<&'a about::Page>,
);
/// The open page, if it is one of the plain tables.
pub type Lists<'a> = (
  Option<&'a services::Page>,
  Option<&'a startup::Page>,
  Option<&'a connections::Page>,
);
/// A toolbar button: distance from the right edge, icon, switched on, usable.
type Tool<'a> = (i32, &'a str, bool, bool);

const UP: &str = "\u{e70e}";
const DOWN: &str = "\u{e70d}";
const NEXT: &str = "\u{e76c}";

const GREEN: u32 = 0x1f9d55;
const AMBER: u32 = 0xb8720a;
const PICK: Tool = (69, "\u{E81D}", false, true);
const MORE: Tool = (29, "\u{E712}", false, true);

impl Painter {
  unsafe fn tools(&self, l: Layout, items: &[Tool<'_>]) {
    let c = self.colors;
    self.fill(l.width - 98, 56, 1, 16, c.line);
    for &(right, icon, on, enabled) in items {
      let x = l.width - right - 16;
      let back = if enabled { c.field } else { c.panel };
      self.tile([x, 48, 32, 32], 9, back, c.line);
      let color = if !enabled {
        blend(c.base, c.dim, 60)
      } else if on {
        c.accent
      } else {
        c.text
      };
      self.glyph(icon, [x, 48, 32, 32], color);
    }
  }
  /// A row of choices with the current one raised. Returns the width.
  unsafe fn segments(
    &self,
    [x, y, h]: [i32; 3],
    items: &[(i32, &str)],
    active: usize,
    font: usize,
  ) -> i32 {
    let c = self.colors;
    let width = items.iter().map(|i| i.0).sum::<i32>() + 2;
    self.tile([x, y, width, h], 9, blend(c.base, c.panel, 40), c.line);
    let mut left = x + 1;
    for (i, &(w, label)) in items.iter().enumerate() {
      if i == active {
        self.tile(
          [left, y + 1, w, h - 2],
          8,
          c.field,
          blend(c.line, c.dim, 25),
        );
      }
      let color = if i == active { c.text } else { c.muted };
      self.text(label, [left, y, w, h], font, color, DT_CENTER);
      left += w;
    }
    width
  }
  unsafe fn dot(&self, x: i32, middle: i32, color: u32) {
    self.tile([x, middle - 3, 7, 7], 7, color, color);
  }
  unsafe fn mark(&self, x: i32, middle: i32) {
    let c = self.colors.accent;
    self.tile([x, middle - 8, 3, 16], 3, c, c);
  }

  unsafe fn cards(&self, l: Layout, v: &View) {
    let c = self.colors;
    let width = l.width - 2 * MARGIN;
    let height = HEADER - STRIP - 11;
    self.at(STRIP);
    self.tile([MARGIN, 0, width, height], 14, c.panel, c.line);
    for (i, (name, color)) in METRICS.iter().copied().enumerate() {
      let edge = |i: usize| MARGIN + width * [0, 245, 434, 622, 811, 1000][i] / 1000;
      let x = edge(i);
      let w = edge(i + 1) - x;
      if i > 0 {
        self.fill(x, 1, 1, height - 2, c.line);
      }
      let max = match i {
        1 => v.sample.total.max(1.),
        2 | 3 => v.history.iter().filter_map(|s| s[i]).fold(
          if i == 3 && in_bits() {
            1.25e6
          } else {
            1048576.
          },
          f64::max,
        ),
        _ => 100.,
      };
      let count = match settings::pref(preferences::CHARTS) {
        1 => 30,
        2 => 0,
        _ => 60,
      };
      let start = x + 1;
      let area = [start, 20, x + w - start - 1, 97];
      let mut points = Vec::with_capacity(60);
      let n = v.history.len().min(count);
      let stroke = Stroke {
        fill: 0.2,
        dashed: false,
      };
      for (j, values) in v.history.iter().skip(v.history.len() - n).enumerate() {
        if let Some(value) = values[i] {
          let step = self.px(area[2]) as f32 / (count as f32 - 1.);
          points.push([
            self.px(start) as f32 + (count - n + j) as f32 * step,
            self.px(117) as f32 - self.px(95) as f32 * (value / max).clamp(0., 1.) as f32,
          ]);
        }
      }
      self.curve(&points, area, color, stroke);
      self.dot(x + 16, 20, color);
      self.text(name, [x + 28, 9, w - 40, 22], BODY, c.muted, DT_LEFT);
      let after = x + 36 + self.measure(name);
      self.fill(after, 20, x + w - after, 1, blend(c.panel, color, 32));
      self.text(
        &metric(i, Some(max)),
        [x + 90, 2, w - 106, 18],
        SMALL,
        c.muted,
        DT_RIGHT,
      );
      let value = v.sample.values[i];
      let (base, units) = unit_base();
      let number = value.map_or("—".to_string(), |n| match i {
        1 => format!("{:.1}", n / base.powi(3)),
        3 if in_bits() => format!("{:.1}", n * 8e-6),
        2 | 3 => format!("{:.1}", n / base.powi(2)),
        _ => format!("{n:.0}"),
      });
      let unit = match i {
        1 => format!("/ {}", bytes(max)),
        3 if in_bits() => "Mbps".into(),
        2 | 3 => format!("{}/s", units[2]),
        _ => "%".into(),
      };
      let left = 20 + self.wide(&number, NUMBER);
      let note = v.card_note(i);
      if points.len() > 1 {
        let unit = value.map_or(0, |_| self.wide(&unit, STRONG));
        let used = (left + unit).max(16 + self.wide(&note, SMALL));
        self.veil([x + 7, 32, (used + 2).min(w - 14), 68], 14, c.panel, c.line);
      }
      self.text(&number, [x + 15, 30, w - 18, 46], NUMBER, c.text, DT_LEFT);
      if value.is_some() {
        self.text(
          &unit,
          [x + left, 48, w - left - 3, 22],
          STRONG,
          c.muted,
          DT_LEFT,
        );
      }
      self.text(&note, [x + 16, 74, w - 20, 20], SMALL, c.muted, DT_LEFT);
    }
  }

  unsafe fn heading(&self, l: Layout, v: &View) {
    let c = self.colors;
    self.at(l.header());
    let totals = [
      match v.counts.iter().sum::<usize>() {
        1 => "1 process".into(),
        n => format!("{n} processes"),
      },
      String::new(),
      metric(0, v.sample.values[0]),
      v.sample.values[1].map_or_else(
        || "—".into(),
        |x| format!("{:.0}%", x * 100. / v.sample.total),
      ),
      metric(2, Some(v.sums.iter().map(|s| s[4]).sum())),
      metric(2, Some(v.sums.iter().map(|s| s[5]).sum())),
      metric(4, v.sample.values[4]),
    ];
    for i in 0..SLOTS {
      let Some(col) = v.browser.visible(i) else {
        continue;
      };
      let x = l.column(i);
      let w = l.column(i + 1) - x;
      if w == 0 {
        continue;
      }
      let align = if i == 0 { DT_LEFT } else { DT_RIGHT };
      let activity = if matches!(col, 66 | 67 | 74) {
        let sum: Option<f64> = v
          .browser
          .filtered
          .iter()
          .map(|&i| v.sample.rows[i].activity[col - 66])
          .sum();
        metric(if col == 74 { 3 } else { 2 }, sum)
      } else {
        String::new()
      };
      self.text(
        totals.get(col).map_or(activity.as_str(), String::as_str),
        [x + 10, 8, w - 20, 20],
        STRONG,
        c.text,
        align,
      );
      let order = (col == v.sort).then_some(v.desc);
      self.label(LABELS[col], [x + 10, 27, w - 20, 20], order, i > 0);
    }
    self.fill(
      MARGIN + 1,
      TOP - HEADER - 1,
      l.end + BAR - MARGIN - 1,
      1,
      c.line,
    );
  }
  /// A column title, with an arrow when the table is sorted by it.
  unsafe fn label(&self, s: &str, [x, y, w, h]: [i32; 4], order: Option<bool>, right: bool) {
    let c = self.colors;
    let Some(desc) = order else {
      let align = if right { DT_RIGHT } else { DT_LEFT };
      self.text(s, [x, y, w, h], BODY, c.muted, align);
      return;
    };
    let size = self.measure(s).min(w - 14);
    let x = if right { x + w - size - 14 } else { x };
    self.text(s, [x, y, size + 2, h], BODY, c.text, DT_LEFT);
    let arrow = if desc { DOWN } else { UP };
    self.text(arrow, [x + size + 3, y, 12, h], TINY, c.text, DT_CENTER);
  }

  unsafe fn app_icon(&self, icon: Option<&sample::Icon>, x: i32) {
    if let Some(icon) = icon.filter(|i| i.0 != 0) {
      self.icon(icon.0 as HICON, x, (ROW - 16) / 2, 16);
    } else {
      self.glyph("\u{E737}", [x, 0, 16, ROW], self.colors.dim);
    }
  }
  unsafe fn badge(&self, s: &str, x: i32, back: u32, color: u32) -> i32 {
    let width = self.wide(s, SMALL) + 14;
    self.tile([x, 6, width, 18], 18, back, back);
    self.text(s, [x, 6, width, 18], SMALL, color, DT_CENTER);
    width
  }
  unsafe fn arrow(&self, open: bool, x: i32) {
    self.text(
      if open { DOWN } else { NEXT },
      [x, 0, 16, ROW],
      TINY,
      self.colors.muted,
      DT_CENTER,
    );
  }
  unsafe fn heat(&self, x: i32, width: i32, amount: f64) {
    let strength = (amount.clamp(0., 1.) * 46.) as u32;
    if strength > 0 {
      let c = self.colors;
      self.fill(x, 0, width, ROW, blend(c.panel, 0xefac45, strength));
    }
  }
  unsafe fn table_row(&self, l: Layout, v: &View, row: Row) {
    let c = self.colors;
    let wide = l.end + BAR - MARGIN - 1;
    match row {
      Row::Group(i) | Row::App(i) => {
        let group = &v.browser.groups[i];
        let app = matches!(row, Row::App(_));
        let color = match group.label.as_str() {
          "Background" => 0xc0407f,
          "System" => 0x5f6b7c,
          _ => 0x0067c0,
        };
        let expanded = if app {
          v.browser.expanded.contains(&group.id)
        } else {
          !v.browser.folded.contains(&group.id)
        };
        let selected = app
          && group
            .members
            .iter()
            .all(|&n| v.browser.marks.contains(&v.sample.rows[n].key()));
        if !app {
          self.fill(MARGIN + 1, 0, wide, ROW, blend(c.panel, color, 9));
        } else if selected {
          self.fill(MARGIN + 1, 0, wide, ROW, c.selected);
          self.mark(MARGIN + 1, ROW / 2);
        }
        self.arrow(expanded, MARGIN + 6);
        let p = group
          .members
          .iter()
          .map(|&i| &v.sample.rows[i])
          .find(|p| p.app)
          .unwrap_or(&v.sample.rows[group.members[0]]);
        let left = if app { MARGIN + 52 } else { MARGIN + 48 };
        if app {
          self.app_icon(p.icon.as_deref(), MARGIN + 28);
        } else {
          self.tile([MARGIN + 31, 11, 8, 8], 4, color, color);
        }
        let name = if app {
          p.friendly()
        } else if group.label == "Background" {
          "Background processes"
        } else {
          &group.label
        };
        let font = if app { BODY } else { STRONG };
        let len = (self.wide(name, font) + 1).min((l.column(1) - left - 40).max(20));
        self.text(name, [left, 0, len + 2, ROW], font, c.text, DT_LEFT);
        let count = if !app && name == "Apps" {
          group.apps
        } else {
          group.members.len()
        };
        let mut start = left + len + 9;
        if !app {
          let back = blend(c.panel, color, 24);
          start += self.badge(&count.to_string(), start, back, color) + 10;
          let end = l.column(1) - 40;
          if end > start {
            self.fill(start, 15, end - start, 1, blend(c.panel, color, 24));
          }
        } else {
          if count > 1 {
            let back = blend(c.panel, c.dim, 16);
            start += self.badge(&count.to_string(), start, back, c.muted) + 9;
          }
          self.text(
            &p.name,
            [start, 0, l.column(1) - start - 6, ROW],
            BODY,
            c.dim,
            DT_LEFT,
          );
        }
        for (slot, &width) in l.widths.iter().enumerate().skip(1) {
          if width == 0 {
            continue;
          }
          let Some(col) = v.browser.visible(slot) else {
            continue;
          };
          let total = v.group_cell(i, col, app);
          if total.is_empty() {
            continue;
          }
          if app && !selected {
            self.heat(l.column(slot), width, v.app_heat(i, col));
          }
          let idle = quiet(&total);
          self.text(
            idle.unwrap_or(&total),
            [l.column(slot) + 3, 0, width - 13, ROW],
            BODY,
            if app && idle.is_none() { c.text } else { c.dim },
            DT_RIGHT,
          );
        }
      }
      Row::Service(..) | Row::Window(..) => {
        let (icon, name) = match row {
          Row::Service(i, j) => (
            "\u{e9f5}",
            v.sample.rows[i].services.lines().nth(j).unwrap_or_default(),
          ),
          Row::Window(i, j) => ("\u{e737}", v.sample.rows[i].windows[j].1.as_str()),
          _ => return,
        };
        self.glyph(icon, [MARGIN + 48, 0, 18, ROW], c.dim);
        let left = MARGIN + 74;
        self.text(name, [left, 0, l.end - left, ROW], BODY, c.muted, DT_LEFT);
      }
      Row::Item(i, depth, child) => {
        let p = &v.sample.rows[i];
        let selected = v.browser.marks.contains(&p.key());
        if selected {
          self.fill(MARGIN + 1, 0, wide, ROW, c.selected);
          self.mark(MARGIN + 1, ROW / 2);
        }
        let start = MARGIN + 6 + indent(depth);
        if child {
          self.arrow(!v.browser.closed.contains(&p.key()), start);
        } else if !p.windows.is_empty() || !p.services.is_empty() {
          self.arrow(v.browser.windows.contains(&p.key()), start);
        }
        self.app_icon(p.icon.as_deref(), start + 22);
        let warn = v.browser.warnings.get(&p.key()).and_then(|t| t.alert);
        let name = p.friendly();
        let left = start + 46;
        self.text(
          name,
          [left, 0, l.column(1) - left - 5, ROW],
          BODY,
          if warn.is_some() { 0xc26a00 } else { c.text },
          DT_LEFT,
        );
        let sub = left + self.measure(name) + 9;
        if sub < l.column(1) - 24 {
          let secondary = if !p.extra.role.is_empty() {
            p.extra.role
          } else if !p.services.is_empty() {
            p.services.lines().next().unwrap_or_default()
          } else if name != p.name {
            &p.name
          } else {
            ""
          };
          self.text(
            secondary,
            [sub, 0, l.column(1) - sub - 4, ROW],
            BODY,
            c.dim,
            DT_LEFT,
          );
        }
        let heat = [
          0.,
          p.cpu / 20.,
          p.memory / 2147483648.,
          p.read / 10485760.,
          p.write / 10485760.,
          p.gpu.unwrap_or(0.) / 30.,
        ];
        for (col, &width) in l.widths.iter().enumerate().skip(1) {
          if width == 0 {
            continue;
          }
          let Some(field) = v.browser.visible(col) else {
            continue;
          };
          let text = p.field(field);
          let x = l.column(col);
          if !selected {
            self.heat(
              x,
              width,
              if matches!(field, 66 | 67 | 74) {
                p.number(field) / 10485760.
              } else {
                heat.get(field - 1).copied().unwrap_or(0.)
              },
            );
          }
          let idle = quiet(&text);
          self.text(
            idle.unwrap_or(&text),
            [x + 3, 0, width - 13, ROW],
            BODY,
            if field == 1 || idle.is_some() {
              c.dim
            } else {
              c.text
            },
            DT_RIGHT,
          );
        }
      }
    }
  }

  unsafe fn sidebar(&mut self, l: Layout, v: &View) {
    let (title, items) = v.details();
    let c = self.colors;
    let left = l.end + BAR;
    let right = left + l.panel;
    let x = left + 17;
    let w = l.panel - 38;
    self.at(l.header());
    self.fill(left, 1, 1, l.height - FOOT - l.header() - 2, c.line);
    let one = v.selection().filter(|_| v.browser.marks.len() == 1);
    let lead = if let Some(icon) = one
      .and_then(|p| p.icon.as_deref())
      .filter(|icon| icon.0 != 0)
    {
      self.icon(icon.0 as HICON, x, 14, 24);
      36
    } else {
      self.text("\u{E7F4}", [x, 8, 30, 38], BIG, c.text, DT_LEFT);
      42
    };
    let space = w - lead - 58;
    if let Some(p) = one {
      self.text(
        p.friendly(),
        [x + lead, 8, space, 26],
        VALUE,
        c.text,
        DT_LEFT,
      );
      self.text(&title, [x + lead, 34, space, 20], BODY, c.muted, DT_LEFT);
    } else {
      self.text(&title, [x + lead, 8, space, 38], VALUE, c.text, DT_LEFT);
    }
    self.glyph("\u{E8C8}", [right - 80, 14, 30, 30], c.text);
    self.glyph("\u{E890}", [right - 52, 14, 30, 30], c.text);

    let bottom = l.side_bottom(v.selected.is_some());
    self.clip([
      left + 1,
      l.header() + TIPS,
      l.panel - 2,
      bottom - l.header() - TIPS,
    ]);
    let mut y = l.header() + TIPS - v.side_offset;
    let top = y;
    if v.selected.is_none() {
      let h = if v.tips_hidden { 32 } else { 104 };
      self.at(y);
      self.tile([x, 1, w, h], 9, c.panel, c.line);
      self.glyph("\u{EA80}", [x + 8, 1, 24, 32], c.accent);
      self.text("Tips", [x + 38, 1, 84, 32], BODY, c.muted, DT_LEFT);
      self.text(
        if v.tips_hidden { DOWN } else { UP },
        [x + w - 30, 1, 22, 32],
        TINY,
        c.muted,
        DT_CENTER,
      );
      if !v.tips_hidden {
        for (j, (icon, line)) in [
          ("\u{E962}", "Select a process to see its details."),
          ("", "Select it again to clear."),
          ("\u{E90D}", "The toolbar button hides this pane."),
        ]
        .iter()
        .enumerate()
        {
          let y = 32 + j as i32 * 22;
          self.glyph(icon, [x + 8, y, 24, 22], c.accent);
          self.text(line, [x + 38, y, w - 46, 22], SMALL, c.muted, DT_LEFT);
        }
      }
      y += h + 14;
      for (i, (label, value)) in items.iter().enumerate() {
        let icon = match *label {
          "Processor" => 0,
          "Memory" => 1,
          "Storage" => 2,
          "Network" => 4,
          "Graphics" => 3,
          _ => i % 5,
        };
        let color = [METRICS[0], METRICS[1], METRICS[2], METRICS[4], METRICS[3]][icon].1;
        let shade = blend(c.panel, color, 16);
        self.at(y);
        self.tile([x + 6, 4, 32, 32], 12, shade, shade);
        self.glyph(
          ["\u{E950}", "\u{E964}", "\u{EDA2}", "\u{E7F4}", "\u{E968}"][icon],
          [x + 6, 4, 32, 32],
          color,
        );
        self.text(label, [x + 50, 0, w - 54, 18], SMALL, c.muted, DT_LEFT);
        for (j, line) in value.lines().enumerate() {
          let (font, color) = if j == 0 {
            (BODY, c.text)
          } else {
            (SMALL, c.muted)
          };
          self.text(
            line,
            [x + 50, 18 + j as i32 * 18, w - 54, 18],
            font,
            color,
            DT_LEFT,
          );
        }
        y += 34 + value.lines().count() as i32 * 18;
      }
    } else {
      if one.is_some() && v.selected == v.tracked {
        for (i, label) in ["CPU", "Memory"].iter().enumerate() {
          let width = (w - 8) / 2;
          let left = x + i as i32 * (width + 8);
          self.at(y);
          self.tile([left, 1, width, 72], 9, c.panel, c.line);
          let max = v.trend.iter().map(|t| t[i]).fold(1., f64::max) * 1.15;
          let area = [left + 1, 32, width - 2, 40];
          let points = v
            .trend
            .iter()
            .rev()
            .enumerate()
            .map(|(n, pt)| {
              [
                self.px(left + width - 1) as f32 - n as f32 * self.px(width - 2) as f32 / 59.,
                self.px(71) as f32 - self.px(37) as f32 * (pt[i] / max) as f32,
              ]
            })
            .collect::<Vec<_>>();
          let points = points.into_iter().rev().collect::<Vec<_>>();
          let stroke = Stroke {
            fill: 0.3,
            ..Default::default()
          };
          self.curve(&points, area, METRICS[i].1, stroke);
          self.text(label, [left + 10, 8, 90, 18], SMALL, c.muted, DT_LEFT);
          let value = v.trend.back().map_or(0., |t| t[i]);
          let value = if i == 0 {
            format!("{value:.1}%")
          } else {
            bytes(value)
          };
          self.text(&value, [left + 10, 27, 110, 22], STRONG, c.text, DT_LEFT);
        }
        y += 88;
      }
      self.at(y);
      self.text("Process", [x, 0, w, 22], BODY, c.muted, DT_LEFT);
      y += 25;
      let value_x = x + 134;
      for (label, value) in &items {
        let value = if value.trim().is_empty() {
          "—"
        } else {
          value.trim()
        };
        self.at(y);
        self.text(label, [x, 0, 130, 21], BODY, c.muted, DT_LEFT);
        let place = [value_x, 2, x + w - value_x];
        y += self.wrapped(value, place, 3, BODY, c.text, true).max(17) + 6;
      }
    }
    self.detail_height = y - top + 8;
    self.unclip();
    if v.selected.is_some() {
      self.at(bottom);
      self.fill(left, 0, l.panel, 1, c.line);
      self.at(0);
      let [end, tree] = l.side_buttons();
      self.tile(end, 8, 0xc42b1c, 0xc42b1c);
      self.text("End task", end, BODY, 0xffffff, DT_CENTER);
      self.tile(tree, 8, c.field, c.line);
      self.text("End process tree", tree, BODY, c.text, DT_CENTER);
    }
  }

  /// Draw the whole page off-screen, then show it in one copy.
  pub unsafe fn render(
    &mut self,
    (out, width, height): (HDC, i32, i32),
    l: Layout,
    v: &View,
    tracks: &[Track],
    pages: Pages<'_>,
    lists: Lists<'_>,
  ) {
    if !self.begin(width, height, self.px(settings::rail())) {
      return;
    }
    let edge = settings::rail();
    self.fill(-edge, 0, l.width + edge + 1, l.height + 1, self.colors.base);
    self.shell(l, v, pages, lists);
    let (page, timeline, components, options, about) = pages;
    let (services, startup, connection) = lists;
    if let Some(p) = about {
      self.about_view(l, v, p);
    } else if let Some(p) = options {
      self.options_view(l, v, p);
    } else if let Some(p) = components {
      self.components_view(l, v, p);
    } else if let Some(p) = timeline {
      self.timeline(l, v, p);
    } else if let Some(p) = connection {
      self.connection_table(l, v, p);
    } else if let Some(p) = startup {
      self.startup_table(l, v, p);
    } else if let Some(p) = services {
      self.service_table(l, v, p);
    } else if let Some(p) = page {
      self.performance(l, v, p);
    } else {
      self.processes(l, v);
    }
    self.unclip();
    for t in tracks {
      if let Some((y, h)) = t.grip() {
        let x = t.area[0] + (t.area[2] - 4) / 2;
        self.tile([x, y, 4, h], 4, self.colors.thumb, self.colors.thumb);
      }
    }
    self.end(out);
  }

  unsafe fn shell(
    &self,
    l: Layout,
    v: &View,
    (page, timeline, components, options, about): Pages<'_>,
    (services, startup, connection): Lists<'_>,
  ) {
    let c = self.colors;
    let empty = if let Some(p) = components {
      p.query.is_empty()
    } else if let Some(p) = timeline {
      p.search.is_empty() && p.prompt == 0
    } else if let Some(p) = connection {
      p.query.is_empty() && p.editing.is_none()
    } else if let Some(p) = startup {
      p.query.is_empty()
    } else if let Some(p) = services {
      p.query.is_empty()
    } else if let Some(p) = page {
      p.search.is_empty()
    } else {
      v.query.is_empty()
    };
    self.tile([18, 13, 22, 22], 8, 0x182736, 0x182736);
    for i in 0..3 {
      for j in 0..3 {
        let color = if i == 2 && j == 1 { 0x22c5f8 } else { 0xd9e6ff };
        self.tile([22 + i * 5, 17 + j * 5, 3, 3], 2, color, color);
      }
    }
    self.text(
      "TrayPulse",
      [51, 0, 130, TITLE_BAR],
      STRONG,
      c.text,
      DT_LEFT,
    );
    let center = l.width / 2;
    if options.is_none()
      && about.is_none()
      && (settings::pref(preferences::VISIBLE) == 0
        || !empty
        || IsWindowVisible(GetDlgItem(GetActiveWindow(), 1)) != 0)
    {
      self.tile(
        [center - 192, 8, 384, 32],
        9,
        c.field,
        if empty { c.line } else { c.accent },
      );
      self.glyph("\u{E721}", [center - 190, 8, 32, 32], c.muted);
      if empty {
        let hint = if components.is_some() {
          "Search this section"
        } else if timeline.is_some() {
          "Search recorded processes"
        } else if connection.is_some() {
          "Port, address or process, e.g. 8080"
        } else if startup.is_some() {
          "Search name, publisher or command"
        } else if let Some(s) = services {
          s.column
            .map_or("Search name, description or PID", |i| services::COLUMNS[i])
        } else if page.is_some() {
          "Search devices or addresses"
        } else {
          "Search name, PID, path or service"
        };
        self.text(hint, [center - 158, 8, 290, 32], BODY, c.dim, DT_LEFT);
        self.tile([center + 141, 15, 43, 18], 6, c.panel, c.line);
        self.text(
          "Ctrl+F",
          [center + 141, 15, 43, 18],
          SMALL,
          c.dim,
          DT_CENTER,
        );
      } else {
        self.text(
          "\u{E8BB}",
          [center + 152, 8, 32, 32],
          TINY,
          c.muted,
          DT_CENTER,
        );
      }
    }
    for (i, s) in ["\u{E8BB}", "\u{E922}", "\u{E921}", "\u{E718}"]
      .iter()
      .enumerate()
    {
      self.text(
        s,
        [l.width - 46 * (i as i32 + 1), 0, 46, 32],
        if i == 3 { ICON } else { TINY },
        if i == 3 && v.pinned { c.accent } else { c.text },
        DT_CENTER,
      );
    }
    let current = if about.is_some_and(|p| p.welcome) {
      usize::MAX // no tab
    } else if about.is_some() {
      8
    } else if options.is_some() {
      7
    } else if components.is_some() {
      6
    } else if timeline.is_some() {
      5
    } else if connection.is_some() {
      4
    } else if startup.is_some() {
      3
    } else if services.is_some() {
      2
    } else {
      usize::from(page.is_some())
    };
    if settings::rail() > 0 {
      let left = -settings::rail();
      for (i, icon) in settings::ICONS.iter().enumerate() {
        let y = 38 + i as i32 * 38;
        let selected = i == current;
        if selected {
          self.tile([left + 4, y + 1, 34, 36], 8, c.field, c.line);
          self.mark(left + 4, y + 19);
        }
        let color = if selected { c.accent } else { c.text };
        self.glyph(icon, [left, y, 42, 38], color);
      }
      return;
    }
    let mut left = MARGIN;
    for (i, (name, width)) in tabs(l.width).enumerate() {
      let selected = i == current;
      let color = if selected { c.text } else { c.muted };
      self.text(name, [left, 49, width, 30], BODY, color, DT_CENTER);
      if selected {
        self.tile([left + width / 2 - 8, 76, 16, 3], 3, c.accent, c.accent);
      }
      left += width;
    }
  }

  unsafe fn processes(&mut self, l: Layout, v: &View) {
    let c = self.colors;
    let bottom = l.height - FOOT;
    let modes = ["\u{E8A9}", "\u{F168}", "\u{E8FD}", "\u{ECA5}"].map(|s| (33, s));
    self.segments([l.width - 367, 48, 32], &modes, v.browser.mode, ICON);
    self.tools(
      l,
      &[
        (206, "\u{E734}", v.browser.only_focus, true),
        (166, "\u{ED1A}", v.browser.hide_system, true),
        (126, "\u{E90D}", l.side, l.width >= 950),
        (69, "\u{E81D}", false, true),
        (29, "\u{E712}", false, true),
      ],
    );
    if l.header() > STRIP {
      self.cards(l, v);
    }
    self.at(l.header());
    self.tile(
      [MARGIN, 0, l.width - 2 * MARGIN, bottom - l.header()],
      14,
      c.panel,
      c.line,
    );
    self.heading(l, v);
    self.clip([
      MARGIN + 1,
      l.top(),
      l.end + BAR - MARGIN - 1,
      bottom - l.top() - 2,
    ]);
    let mut y = l.top();
    let mut index = v.first as usize;
    while y < bottom {
      self.at(y);
      if let Some(row) = v.rows.get(index) {
        self.table_row(l, v, *row);
      } else {
        if index == 0 {
          let msg = if v.failed {
            "Process list unavailable"
          } else if v.history.is_empty() {
            "Reading processes…"
          } else {
            "No matching processes"
          };
          self.text(msg, [MARGIN + 14, 0, 300, ROW], BODY, c.muted, DT_LEFT);
        }
        break;
      }
      y += ROW;
      index += 1;
    }
    self.unclip();
    if l.side {
      self.sidebar(l, v);
    }
    let note = v.sample.activity_error.map_or("", |code| {
      if code == ERROR_ACCESS_DENIED {
        "Limited counters"
      } else {
        "Activity unavailable"
      }
    });
    self.footer(l, v, &v.status(), v.cadence(), note);
  }

  /// The same status bar on every page.
  unsafe fn footer(&self, l: Layout, v: &View, status: &str, cadence: &str, note: &str) {
    let c = self.colors;
    self.at(l.height - FOOT);
    let version = format!("v{}", about::version());
    let mut x = MARGIN + 4;
    let w = self.wide(&version, SMALL) + 18;
    self.tile([x, 5, w, 22], 22, c.panel, c.line);
    self.text(&version, [x, 5, w, 22], SMALL, c.muted, DT_CENTER);
    x += w + 20;
    let limit = l.width - 336 - if note.is_empty() { 0 } else { 130 };
    for part in status.split("     ") {
      let (label, value) = part.trim().split_once("  ").unwrap_or((part.trim(), ""));
      let value = value.trim();
      let w = self.wide(label, SMALL);
      let next = x + w + 5 + self.wide(value, SMALL);
      if !value.is_empty() && next > limit {
        break;
      }
      self.text(label, [x, 5, limit - x, 22], SMALL, c.muted, DT_LEFT);
      self.text(
        value,
        [x + w + 5, 5, limit - x - w, 22],
        SMALL,
        blend(c.muted, c.text, 65),
        DT_LEFT,
      );
      x = next + 21;
    }
    self.text(note, [l.width - 460, 5, 124, 22], SMALL, c.muted, DT_RIGHT);
    let x = l.width - 326;
    let paused = v.browser.paused;
    self.tile([x, 5, 180, 22], 22, c.panel, c.line);
    self.dot(x + 9, 16, if paused { c.dim } else { METRICS[0].1 });
    self.text(
      if paused { "Paused" } else { cadence },
      [x + 21, 5, 122, 22],
      SMALL,
      c.muted,
      DT_LEFT,
    );
    self.fill(x + 152, 6, 1, 20, c.line);
    self.text(
      if paused { "\u{E768}" } else { "\u{E769}" },
      [x + 153, 5, 24, 22],
      TINY,
      c.muted,
      DT_CENTER,
    );
    let access = v.access();
    let w = self.wide(access, SMALL) + 36;
    let x = l.width - MARGIN - 4 - w;
    self.tile([x, 5, w, 22], 22, c.panel, c.line);
    self.text("\u{EA18}", [x + 8, 5, 16, 22], TINY, c.muted, DT_CENTER);
    self.text(access, [x + 26, 5, w - 30, 22], SMALL, c.muted, DT_LEFT);
  }
}
impl View {
  pub fn details(&self) -> (String, Vec<(&'static str, String)>) {
    let v = self;
    if v.browser.marks.len() > 1 {
      let mut sum = [0.; 7];
      let mut threads = 0;
      let mut handles = 0;
      for p in &v.sample.rows {
        if v.browser.marks.contains(&p.key()) {
          for (a, b) in sum.iter_mut().zip(values(p)) {
            *a += b;
          }
          threads += p.threads;
          handles += p.handles;
        }
      }
      (
        format!("{} selected", v.browser.marks.len()),
        vec![
          ("CPU", format!("{:.1}%", sum[2])),
          ("Working set", bytes(sum[3])),
          ("Threads", threads.to_string()),
          ("Handles", handles.to_string()),
          ("I/O read", metric(2, Some(sum[4]))),
          ("I/O write", metric(2, Some(sum[5]))),
        ],
      )
    } else if let Some(p) = v.selection() {
      (
        p.name.clone(),
        vec![
          ("Process ID", p.pid.to_string()),
          (
            "Trend",
            v.browser
              .warnings
              .get(&p.key())
              .and_then(|t| t.alert)
              .unwrap_or("No growth alert")
              .to_string(),
          ),
          ("Location", p.field(47)),
          ("Architecture", p.field(52)),
          ("Elevated", p.field(53)),
          ("Description", p.field(57)),
          ("Company", p.field(58)),
          ("Version", p.field(59)),
          ("CPU", format!("{:.1}%", p.cpu)),
          ("Working set", bytes(p.memory)),
          ("Threads", p.threads.to_string()),
          ("Handles", p.handles.to_string()),
          ("I/O read", metric(2, Some(p.read))),
          ("I/O write", metric(2, Some(p.write))),
          ("GPU", metric(4, p.gpu)),
          ("Parent PID", p.field(7)),
          ("Session user", p.field(48)),
          ("Started", p.field(51)),
          ("Services", p.field(50)),
          ("Window", p.field(49)),
          ("Base priority", p.field(12)),
          ("Commit", p.field(22)),
          ("CPU time", p.field(14)),
        ],
      )
    } else {
      let mut cards = vec![
        (
          "Processor",
          format!("{}\n{} logical processors", v.processor, v.sample.cores),
        ),
        (
          "Memory",
          format!(
            "{}   ·   {} in use",
            bytes(v.sample.total),
            metric(1, v.sample.values[1])
          ),
        ),
      ];
      cards.extend(v.sample.hardware.iter().cloned());
      cards.push(("Network", metric(3, v.sample.values[3])));
      cards.push(("Disk activity", metric(2, v.sample.values[2])));
      ("This PC".into(), cards)
    }
  }
}

impl View {
  pub fn card_note(&self, i: usize) -> String {
    let v = self;
    let value = self.sample.values[i];
    let max = self.sample.total.max(1.);
    match i {
      0 => format!("{} logical CPUs", v.sample.cores),
      1 => value.map_or(String::new(), |n| format!("{:.0}%", 100. * n / max)),
      2 => "Read + write".into(),
      3 => "In + out".into(),
      _ => "Peak engine".into(),
    }
  }

  pub fn app_heat(&self, i: usize, col: usize) -> f64 {
    let v = self;
    let group = &self.browser.groups[i];
    match col {
      2 => group.sum[2] / 20.,
      3 => group.sum[3] / 2147483648.,
      4 | 5 => group.sum[col] / 10485760.,
      66 | 67 | 74 => {
        group
          .members
          .iter()
          .filter_map(|&n| v.sample.rows[n].activity[col - 66])
          .sum::<f64>()
          / 10485760.
      }
      _ => 0.,
    }
  }
  pub fn group_cell(&self, i: usize, col: usize, app: bool) -> String {
    let v = self;
    let group = &self.browser.groups[i];
    match col {
      66 | 67 | 74 => metric(
        if col == 74 { 3 } else { 2 },
        group
          .members
          .iter()
          .map(|&n| v.sample.rows[n].activity[col - 66])
          .sum(),
      ),
      6 if app => metric(
        4,
        group
          .members
          .iter()
          .map(|&n| v.sample.rows[n].gpu)
          .reduce(|a, b| Some(a?.max(b?)))
          .flatten(),
      ),
      2 => format!("{:.1}%", group.sum[2]),
      3 => bytes(group.sum[3]),
      4 | 5 => metric(2, Some(group.sum[col])),
      64 => metric(
        2,
        Some(
          group
            .members
            .iter()
            .map(|&i| v.sample.rows[i].number(64))
            .sum(),
        ),
      ),
      9 | 10 | 11 | 14..=16 | 19 | 20 | 22 | 26..=43 => {
        let n: f64 = group
          .members
          .iter()
          .map(|&i| v.sample.rows[i].number(col))
          .sum();
        match col {
          19 | 20 | 22 | 26 | 27 | 35..=37 => bytes(n),
          14..=16 => format!("{n:.0}s"),
          34 => metric(2, Some(n)),
          _ => format!("{n:.0}"),
        }
      }
      _ => String::new(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn network_speed_can_be_shown_in_bits() {
    use crate::history::unit;
    let names = [
      "Network",
      "Ethernet · Receive [B/s]",
      "Ethernet · Throughput [B/s]",
      "Process · Sent [B/s]",
    ];
    assert_eq!(metric(3, Some(1048576.)), "1.0 MB/s");
    assert!(names.iter().all(|n| unit(n) == "B/s"));
    settings::preview(preferences::UNITS, 3);
    assert_eq!(metric(3, Some(12.5e6)), "100.0 Mbps");
    assert_eq!(metric(3, Some(125.)), "1 kbps");
    assert_eq!(metric(3, Some(0.)), "0 bps");
    assert_eq!(metric(2, Some(1048576.)), "1.0 MB/s");
    assert_eq!(components::value(8, Some(1.), true), "8.4Mbps");
    assert_eq!(components::value(6, Some(1.), true), "1.0MB/s");
    assert!(names.iter().all(|n| unit(n) == "net"));
    for disk in [
      "Disk",
      "Disk 0 C: · Throughput [B/s]",
      "Disk 0 C: · Read [B/s]",
    ] {
      assert_eq!(unit(disk), "B/s");
    }
  }
}
