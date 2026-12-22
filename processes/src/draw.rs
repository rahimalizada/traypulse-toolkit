//! Paint one band at a time so the back buffer stays small on tall displays.
use super::*;
mod charts;
mod components_view;
mod connection_table;
mod service_table;
mod startup_table;
mod timeline;

const METRICS: [(&str, u32); 5] = [
  ("CPU", 0x009de5),
  ("Memory", 0x8464ff),
  ("Disk", 0xe29616),
  ("Network", 0x18ae74),
  ("GPU", 0xf14f87),
];
pub fn bytes(n: f64) -> String {
  if n >= 1073741824. {
    format!("{:.1} GB", n / 1073741824.)
  } else if n >= 1048576. {
    format!("{:.1} MB", n / 1048576.)
  } else if n >= 1024. {
    format!("{:.0} KB", n / 1024.)
  } else {
    format!("{n:.0} B")
  }
}

pub fn metric(i: usize, v: Option<f64>) -> String {
  match (i, v) {
    (_, None) => "—".into(),
    (0 | 4, Some(n)) => format!("{n:.0}%"),
    (1, Some(n)) => bytes(n),
    (_, Some(n)) => format!("{}/s", bytes(n)),
  }
}

#[derive(Clone, Copy)]
struct Colors {
  base: u32,
  panel: u32,
  line: u32,
  text: u32,
  muted: u32,
  selected: u32,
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
  if light == 0 {
    Colors {
      base: 0x171a20,
      panel: 0x21252c,
      line: 0x363c47,
      text: 0xf2f4f9,
      muted: 0xb1bace,
      selected: 0x264563,
    }
  } else {
    Colors {
      base: 0xeff4f8,
      panel: 0xf8fafc,
      line: 0xdde4ec,
      text: 0x1b2028,
      muted: 0x60687c,
      selected: 0xdcecff,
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

pub struct Painter {
  dc: HDC,
  bitmap: HBITMAP,
  width: i32,
  dpi: i32,
  fonts: [HFONT; 7],
  colors: Colors,
  pub detail_height: i32,
}

impl Drop for Painter {
  fn drop(&mut self) {
    unsafe {
      DeleteDC(self.dc);
      if !self.bitmap.is_null() {
        DeleteObject(self.bitmap);
      }
      for font in self.fonts {
        DeleteObject(font);
      }
    }
  }
}

impl Painter {
  pub unsafe fn measure(&self, s: &str) -> i32 {
    SelectObject(self.dc, self.fonts[0]);
    let text: Vec<_> = s.encode_utf16().take(256).collect();
    let mut size = zeroed();
    GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut size);
    size.cx * 96 / self.dpi
  }
  pub unsafe fn new(dpi: i32) -> Self {
    let dc = CreateCompatibleDC(null_mut());
    SetBkMode(dc, TRANSPARENT as i32);
    SelectObject(dc, GetStockObject(DC_PEN));
    let fonts = [
      (12, 400, w!("Segoe UI")),
      (11, 400, w!("Segoe UI")),
      (13, 500, w!("Segoe UI")),
      (28, 300, w!("Segoe UI Light")),
      (16, 500, w!("Segoe UI")),
      (14, 400, w!("Segoe MDL2 Assets")),
      (12, 400, w!("Consolas")),
    ]
    .map(|(size, weight, face)| {
      CreateFontW(
        -scale(size, dpi),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        face,
      )
    });
    Self {
      dc,
      bitmap: null_mut(),
      width: 0,
      dpi,
      fonts,
      colors: colors(),
      detail_height: 0,
    }
  }
  pub fn font(&self) -> HFONT {
    self.fonts[0]
  }
  pub fn theme(&mut self) {
    self.colors = colors();
  }
  pub unsafe fn edit(&self, dc: HDC) -> LRESULT {
    SetTextColor(dc, rgb(self.colors.text));
    SetBkColor(dc, rgb(self.colors.panel));
    SetDCBrushColor(dc, rgb(self.colors.panel));
    GetStockObject(DC_BRUSH) as isize
  }
  fn px(&self, n: i32) -> i32 {
    scale(n, self.dpi)
  }

  pub unsafe fn resize(&mut self, width: i32) {
    if self.width == width || width <= 0 {
      return;
    }
    let screen = GetDC(null_mut());
    let bitmap = CreateCompatibleBitmap(screen, width, self.px(120) + 1);
    ReleaseDC(null_mut(), screen);
    if bitmap.is_null() {
      return;
    }
    SelectObject(self.dc, bitmap);
    if !self.bitmap.is_null() {
      DeleteObject(self.bitmap);
    }
    self.bitmap = bitmap;
    self.width = width;
  }

  unsafe fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let rect = RECT {
      left: self.px(x),
      top: self.px(y),
      right: self.px(x + w),
      bottom: self.px(y + h),
    };
    SetDCBrushColor(self.dc, rgb(color));
    FillRect(self.dc, &rect, GetStockObject(DC_BRUSH));
  }
  unsafe fn copy(&self, out: HDC, x: i32, y: i32, w: i32, h: i32) {
    let left = self.px(x);
    let top = self.px(y);
    BitBlt(
      out,
      left,
      top,
      self.px(x + w) - left,
      self.px(y + h) - top,
      self.dc,
      left,
      0,
      SRCCOPY,
    );
  }

  unsafe fn text(&self, s: &str, area: [i32; 4], font: usize, color: u32, align: u32) {
    let [x, y, w, h] = area;
    let mut rect = RECT {
      left: self.px(x),
      top: self.px(y),
      right: self.px(x + w),
      bottom: self.px(y + h),
    };
    let mut buf = [0u16; 512];
    let mut len = 0;
    for (slot, ch) in buf.iter_mut().zip(s.encode_utf16()) {
      *slot = ch;
      len += 1;
    }
    SelectObject(self.dc, self.fonts[font]);
    SetTextColor(self.dc, rgb(color));
    // Numeric cells are single-line and right-aligned. Skip paragraph layout.
    if align == DT_RIGHT {
      let previous = SetTextAlign(self.dc, TA_RIGHT);
      let top =
        rect.top + (rect.bottom - rect.top - self.px([16, 15, 17, 37, 21, 16, 16][font])) / 2;
      ExtTextOutW(
        self.dc,
        rect.right,
        top,
        ETO_CLIPPED,
        &rect,
        buf.as_ptr(),
        len as u32,
        null(),
      );
      SetTextAlign(self.dc, previous);
      return;
    }
    DrawTextW(
      self.dc,
      buf.as_ptr(),
      len,
      &mut rect,
      align | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | DT_SINGLELINE,
    );
  }

  unsafe fn tile(&self, rect: [i32; 4], r: i32, color: u32, border: u32) {
    let [x, y, w, h] = rect;
    SelectObject(self.dc, GetStockObject(DC_BRUSH));
    SetDCBrushColor(self.dc, rgb(color));
    SetDCPenColor(self.dc, rgb(border));
    RoundRect(
      self.dc,
      self.px(x),
      self.px(y),
      self.px(x + w),
      self.px(y + h),
      self.px(r),
      self.px(r),
    );
  }

  unsafe fn cards(&self, l: Layout, v: &View) {
    let c = self.colors;
    let width = l.width - 2 * MARGIN;
    self.fill(0, 0, l.width + 1, 119, c.base);
    self.tile([MARGIN, 0, width, 101], 12, c.panel, c.line);
    for (i, (name, color)) in METRICS.iter().copied().enumerate() {
      let edge = |i: usize| MARGIN + width * [0, 245, 434, 622, 811, 1000][i] / 1000;
      let x = edge(i);
      let w = edge(i + 1) - x;
      if i > 0 {
        self.fill(x, 1, 1, 99, c.line);
      }
      let max = match i {
        1 => v.sample.total.max(1.),
        2 | 3 => v
          .history
          .iter()
          .filter_map(|s| s[i])
          .fold(1048576., f64::max),
        _ => 100.,
      };
      self.tile([x + 12, 14, 5, 5], 5, color, color);
      self.fill(x + 22, 16, w - 23, 1, blend(c.panel, color, 18));
      self.fill(x + 20, 4, 57, 25, c.panel);
      self.text(name, [x + 24, 5, w - 24, 24], 0, c.muted, DT_LEFT);
      self.text(
        &metric(i, Some(max)),
        [x + 68, 0, w - 79, 16],
        1,
        c.muted,
        DT_RIGHT,
      );
      let value = v.sample.values[i];
      let number = value.map_or("—".to_string(), |n| match i {
        1 => format!("{:.1}", n / 1073741824.),
        2 | 3 => format!("{:.1}", n / 1048576.),
        _ => format!("{n:.0}"),
      });
      let unit = match i {
        1 => format!("/ {}", bytes(max)),
        2 | 3 => "MB/s".into(),
        _ => "%".into(),
      };
      self.text(&number, [x + 11, 23, w - 22, 36], 3, c.text, DT_LEFT);
      let offset = 13
        + (number
          .chars()
          .map(|ch| if ch == '.' { 6 } else { 15 })
          .sum::<i32>());
      if value.is_some() {
        self.text(
          &unit,
          [x + offset, 38, w - offset - 3, 20],
          0,
          c.muted,
          DT_LEFT,
        );
      }
      let note = v.card_note(i);
      self.text(&note, [x + 12, 57, w - 18, 18], 1, c.muted, DT_LEFT);
      SetDCPenColor(self.dc, rgb(color));
      let mut points = [POINT { x: 0, y: 0 }; 60];
      let mut len = 0;
      for (j, values) in v.history.iter().enumerate() {
        if let Some(value) = values[i] {
          let start = if i == 0 { 98 } else { w / 2 };
          let xx =
            self.px(x + start) + (60 - v.history.len() + j) as i32 * self.px(w - start - 2) / 59;
          let yy = self.px(81) - (self.px(44) as f64 * (value / max).clamp(0., 1.)) as i32;
          points[len] = POINT { x: xx, y: yy };
          len += 1;
        } else {
          if len > 1 {
            Polyline(self.dc, points.as_ptr(), len as i32);
          }
          len = 0;
        }
      }
      if len > 1 {
        Polyline(self.dc, points.as_ptr(), len as i32);
      }
    }
  }

  unsafe fn heading(&self, l: Layout, v: &View) {
    let c = self.colors;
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
      let label = LABELS[col];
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
        metric(2, sum)
      } else {
        String::new()
      };
      self.text(
        totals.get(col).map_or(activity.as_str(), String::as_str),
        [x + 8, 2, w - 16, 20],
        2,
        c.text,
        align,
      );
      let arrow = if col != v.sort {
        ""
      } else if v.desc {
        " ↓"
      } else {
        " ↑"
      };
      self.text(
        &format!("{label}{arrow}"),
        [x + 8, 21, w - 16, 18],
        1,
        c.muted,
        align,
      );
    }
    self.fill(MARGIN, TOP - HEADER - 1, l.end - MARGIN + BAR, 1, c.line);
  }

  unsafe fn icon(&self, p: &Process, x: i32) {
    self.app_icon(p.icon.as_deref(), x);
  }
  unsafe fn app_icon(&self, icon: Option<&sample::Icon>, x: i32) {
    if let Some(icon) = icon.filter(|i| i.0 != 0) {
      DrawIconEx(
        self.dc,
        self.px(x),
        self.px(5),
        icon.0 as HICON,
        self.px(15),
        self.px(15),
        0,
        null_mut(),
        DI_NORMAL,
      );
    } else {
      self.text("\u{ECAA}", [x, 0, 16, ROW], 5, self.colors.muted, DT_CENTER);
    }
  }
  unsafe fn table_row(&self, l: Layout, v: &View, row: Row) {
    let c = self.colors;
    match row {
      Row::Group(i) | Row::App(i) => {
        let group = &v.browser.groups[i];
        let app = matches!(row, Row::App(_));
        let color = match group.label.as_str() {
          "Background" => 0xc84282,
          "System" => 0x8464ff,
          _ => 0x1687de,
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
        if !app || selected {
          self.fill(
            MARGIN,
            0,
            l.end - MARGIN,
            ROW + 1,
            if app {
              c.selected
            } else {
              blend(c.panel, color, 9)
            },
          );
        }
        self.text(
          if expanded { "⌄" } else { "›" },
          [MARGIN + 6, 0, 14, ROW],
          2,
          c.muted,
          DT_CENTER,
        );
        let p = group
          .members
          .iter()
          .map(|&i| &v.sample.rows[i])
          .find(|p| p.app)
          .unwrap_or(&v.sample.rows[group.members[0]]);
        let left = if app { MARGIN + 42 } else { MARGIN + 36 };
        if app {
          self.icon(p, MARGIN + 22);
        } else {
          self.tile([MARGIN + 25, 9, 7, 7], 3, color, color);
        }
        let name = if app {
          p.friendly()
        } else if group.label == "Background" {
          "Background processes"
        } else {
          &group.label
        };
        let len =
          (self.measure(name) + if app { 1 } else { 12 }).min((l.column(1) - left - 40).max(20));
        self.text(
          name,
          [left, 0, len + 2, ROW],
          if app { 0 } else { 2 },
          c.text,
          DT_LEFT,
        );
        let count = if !app && name == "Apps" {
          group.apps.to_string()
        } else {
          group.members.len().to_string()
        };
        let badge = self.measure(&count) + 12;
        self.tile(
          [left + len + 7, 5, badge, 15],
          14,
          blend(c.panel, color, 17),
          blend(c.panel, color, 17),
        );
        self.text(&count, [left + len + 7, 4, badge, 16], 1, c.text, DT_CENTER);
        let start = left + len + badge + 13;
        if start < l.column(1) - 10 {
          if app {
            self.text(
              &p.name,
              [start, 0, l.column(1) - start - 6, ROW],
              1,
              c.muted,
              DT_LEFT,
            );
          } else {
            self.fill(start, 12, l.column(1) - start, 1, blend(c.panel, color, 22));
          }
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
            let amount = v.app_heat(i, col);
            if amount > 0. {
              self.fill(
                l.column(slot),
                0,
                width,
                ROW,
                blend(c.panel, 0xeea132, (amount.min(1.) * 43.) as u32),
              );
            }
          }
          self.text(
            &total,
            [l.column(slot) + 3, 0, width - 11, ROW],
            if app { 0 } else { 1 },
            if app { c.text } else { c.muted },
            DT_RIGHT,
          );
        }
      }
      Row::Service(i, j) => {
        let name = v.sample.rows[i].services.lines().nth(j).unwrap_or_default();
        self.text(
          &format!("  ↳  {name}"),
          [MARGIN + 32, 0, l.end - MARGIN - 40, ROW],
          0,
          c.muted,
          DT_LEFT,
        );
      }
      Row::Window(i, j) => {
        self.text(
          &format!("  ↳  {}", v.sample.rows[i].windows[j].1),
          [MARGIN + 32, 0, l.end - MARGIN - 40, ROW],
          0,
          c.muted,
          DT_LEFT,
        );
      }
      Row::Item(i, depth, child) => {
        let p = &v.sample.rows[i];
        let selected = v.browser.marks.contains(&p.key());
        if selected {
          self.fill(MARGIN, 0, l.end - MARGIN, ROW + 1, c.selected);
        }
        let start = MARGIN + 8 + (depth as i32 * 14).min(90);
        let arrow = if child {
          if v.browser.closed.contains(&p.key()) {
            "›"
          } else {
            "⌄"
          }
        } else if !p.windows.is_empty() || !p.services.is_empty() {
          if v.browser.windows.contains(&p.key()) {
            "⌄"
          } else {
            "›"
          }
        } else {
          "·"
        };
        self.text(arrow, [start, 0, 15, ROW], 2, c.muted, DT_LEFT);
        self.icon(p, start + 13);
        let warn = v.browser.warnings.get(&p.key()).and_then(|t| t.alert);
        let name = p.friendly();
        let left = start + 34;
        self.text(
          name,
          [left, 0, l.column(1) - left - 5, ROW],
          0,
          if warn.is_some() { 0xe88312 } else { c.text },
          DT_LEFT,
        );
        let sub = left + self.measure(name) + 7;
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
            1,
            c.muted,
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
          let index = field - 1;
          let x = l.column(col);
          let amount = if matches!(field, 66 | 67 | 74) {
            p.number(field) / 10485760.
          } else {
            heat.get(index).copied().unwrap_or(0.)
          };
          let alpha = (amount.clamp(0., 1.) * 43.) as u32;
          if !selected && alpha > 0 {
            self.fill(x, 0, width, ROW, blend(c.panel, 0xeea132, alpha));
          }
          self.text(
            &text,
            [x + 3, 0, width - 11, ROW],
            0,
            if field == 1 || text == "—" || text == "0.0%" {
              c.muted
            } else {
              c.text
            },
            DT_RIGHT,
          );
        }
      }
    }
  }

  unsafe fn sidebar(&mut self, out: HDC, l: Layout, v: &View) {
    let (title, items) = v.details();
    let c = self.colors;
    let left = l.end + BAR;
    let bottom = l.height - FOOT;
    let save = SaveDC(out);
    IntersectClipRect(
      out,
      self.px(left),
      self.px(HEADER),
      self.px(left + l.panel),
      self.px(bottom),
    );
    let mut y = HEADER;
    while y < bottom {
      self.fill(left, 0, l.panel, 119, c.panel);
      self.fill(left, 0, 1, 119, c.line);
      self.copy(out, left, y, l.panel, 118);
      y += 118;
    }
    let x = left + 15;
    self.fill(x, 0, l.panel - 30, 44, c.panel);
    self.text("\u{E7F4}", [x, 0, 22, 44], 5, c.text, DT_LEFT);
    self.text(&title, [x + 30, 0, l.panel - 110, 44], 4, c.text, DT_LEFT);
    self.text(
      "\u{E8C8}",
      [x + l.panel - 79, 0, 24, 44],
      5,
      c.text,
      DT_CENTER,
    );
    self.text(
      "\u{E890}",
      [x + l.panel - 55, 0, 24, 44],
      5,
      c.text,
      DT_CENTER,
    );
    self.copy(out, x, HEADER, l.panel - 30, 44);
    IntersectClipRect(
      out,
      self.px(left),
      self.px(HEADER + 44),
      self.px(left + l.panel),
      self.px(bottom),
    );
    let height = |label: &str| match label {
      "Location" => 96,
      "Processor" => 72,
      _ => 52,
    };
    let chart = v.selected.is_some() && v.selected == v.tracked && v.browser.marks.len() == 1;
    let tips = if v.selected.is_none() {
      if v.tips_hidden {
        36
      } else {
        107
      }
    } else if chart {
      72
    } else {
      0
    };
    self.detail_height = 54 + tips + items.iter().map(|(label, _)| height(label)).sum::<i32>();
    y = HEADER + 44
      - v
        .side_offset
        .min((self.detail_height - (bottom - HEADER)).max(0));
    if chart {
      self.fill(x, 0, l.panel - 30, 66, c.base);
      for (i, label) in ["CPU", "Memory"].iter().enumerate() {
        let color = METRICS[i].1;
        let top = i as i32 * 32;
        self.text(label, [x + 5, top, 62, 32], 1, c.text, DT_LEFT);
        let max = v.trend.iter().map(|t| t[i]).fold(1., f64::max);
        let mut pts = [POINT { x: 0, y: 0 }; 60];
        for (n, pt) in v.trend.iter().rev().enumerate() {
          pts[n] = POINT {
            x: self.px(x + l.panel - 36 - n as i32 * (l.panel - 106) / 59),
            y: self.px(top + 28 - (24. * pt[i] / max) as i32),
          };
        }
        SetDCPenColor(self.dc, rgb(color));
        Polyline(self.dc, pts.as_ptr(), v.trend.len() as i32);
      }
      self.copy(out, x, y, l.panel - 30, 66);
      y += tips;
    } else if tips > 0 {
      self.fill(x, 0, l.panel - 30, tips, c.panel);
      self.tile([x, 0, l.panel - 30, tips - 7], 10, c.panel, c.line);
      self.text("\u{EA80}", [x + 10, 0, 20, 28], 5, 0x1684ef, DT_LEFT);
      self.text("Tips", [x + 30, 0, 84, 28], 0, c.muted, DT_LEFT);
      self.text(
        if v.tips_hidden { "⌄" } else { "⌃" },
        [x + l.panel - 58, 0, 20, 28],
        2,
        c.muted,
        DT_CENTER,
      );
      if !v.tips_hidden {
        for (j, (icon, line)) in [
          ("\u{E962}", "Select a process to see its details."),
          ("", "Select it again to clear."),
          ("\u{E8A9}", "Use the toolbar to hide this pane."),
        ]
        .iter()
        .enumerate()
        {
          self.text(
            icon,
            [x + 10, 26 + j as i32 * 21, 18, 20],
            5,
            0x1684ef,
            DT_LEFT,
          );
          self.text(
            line,
            [x + 30, 26 + j as i32 * 21, l.panel - 66, 20],
            1,
            c.muted,
            DT_LEFT,
          );
        }
      }
      self.copy(out, x, y, l.panel - 30, tips);
      y += tips;
    }
    for (i, (label, value)) in items.iter().enumerate() {
      let h = height(label);
      if y + h > HEADER + 44 && y < bottom {
        self.fill(x, 0, l.panel - 30, h + 1, c.panel);
        let icon = match *label {
          "Processor" => 0,
          "Memory" => 1,
          "Storage" => 2,
          "Network" => 4,
          "Graphics" => 3,
          _ => i % 5,
        };
        let color = METRICS[icon].1;
        let shade = blend(c.panel, color, 14);
        self.tile([x + 4, 8, 26, 26], 12, shade, shade);
        self.text(
          ["\u{E950}", "\u{E964}", "\u{EDA2}", "\u{E968}", "\u{E701}"][icon],
          [x + 4, 8, 26, 26],
          5,
          color,
          DT_CENTER,
        );
        self.text(label, [x + 39, 4, l.panel - 70, 18], 1, c.muted, DT_LEFT);
        SelectObject(self.dc, self.fonts[0]);
        SetTextColor(self.dc, rgb(c.text));
        let text: Vec<_> = value.encode_utf16().collect();
        let mut r = RECT {
          left: self.px(x + 39),
          top: self.px(23),
          right: self.px(left + l.panel - 12),
          bottom: self.px(h - 2),
        };
        DrawTextW(
          self.dc,
          text.as_ptr(),
          text.len() as i32,
          &mut r,
          DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS,
        );
        self.copy(out, x, y, l.panel - 30, h);
      }
      y += h;
    }
    RestoreDC(out, save);
  }

  pub unsafe fn render(
    &mut self,
    out: HDC,
    l: Layout,
    v: &View,
    (page, timeline, settings): (
      Option<&performance::Page>,
      Option<&history::Page>,
      Option<&components::Page>,
    ),
    services: Option<&services::Page>,
    (startup, connection): (Option<&startup::Page>, Option<&connections::Page>),
  ) {
    let empty = if let Some(p) = settings {
      p.query.is_empty()
    } else if let Some(p) = timeline {
      p.search.is_empty() && p.prompt == 0
    } else if let Some(p) = connection {
      p.query.is_empty() && p.editing.is_none()
    } else if let Some(p) = startup {
      p.query.is_empty()
    } else {
      services.map_or_else(
        || page.map_or_else(|| v.query.is_empty(), |p| p.search.is_empty()),
        |p| p.query.is_empty(),
      )
    };
    let c = self.colors;
    let bottom = l.height - FOOT;
    SetDCBrushColor(out, rgb(c.base));
    for (left, right) in [(0, MARGIN), (l.width - MARGIN, l.width + 1)] {
      FillRect(
        out,
        &RECT {
          left: self.px(left),
          right: self.px(right),
          top: 0,
          bottom: self.px(l.height + 1),
        },
        GetStockObject(DC_BRUSH),
      );
    }
    self.fill(0, 0, l.width + 1, STRIP + 1, c.base);
    self.tile([13, 10, 18, 18], 5, 0x182736, 0x182736);
    for i in 0..3 {
      for j in 0..3 {
        self.fill(
          16 + i * 4,
          13 + j * 4,
          2,
          2,
          if i == 2 && j == 1 { 0x22c5f8 } else { 0xd9e6ff },
        );
      }
    }
    self.text("TrayPulse", [39, 0, 130, 37], 2, c.text, DT_LEFT);
    let center = l.width / 2;
    self.tile(
      [center - 155, 6, 310, 26],
      5,
      c.panel,
      if empty { c.line } else { 0x1684ef },
    );
    self.text("\u{E721}", [center - 152, 6, 24, 26], 5, c.muted, DT_CENTER);
    if empty {
      self.text(
        if settings.is_some() {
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
        },
        [center - 128, 6, 230, 26],
        0,
        c.muted,
        DT_LEFT,
      );
    }
    self.tile([center + 108, 11, 41, 16], 4, c.panel, c.line);
    self.text(
      if empty { "Ctrl+F" } else { "×" },
      [center + 108, 10, 41, 17],
      1,
      c.muted,
      DT_CENTER,
    );
    for (i, s) in ["\u{E8BB}", "\u{E922}", "\u{E921}", "\u{E718}"]
      .iter()
      .enumerate()
    {
      self.text(
        s,
        [l.width - 38 * (i as i32 + 1), 0, 38, 30],
        5,
        if i == 3 && v.pinned { 0x1684ef } else { c.text },
        DT_CENTER,
      );
    }
    let mut left = MARGIN;
    for (name, width) in tabs(l.width) {
      let selected = name
        == if settings.is_some() {
          "Components"
        } else if timeline.is_some() {
          "History"
        } else if connection.is_some() {
          "Connections"
        } else if startup.is_some() {
          "Startup"
        } else if services.is_some() {
          "Services"
        } else if page.is_some() {
          "Performance"
        } else {
          "Processes"
        };
      self.text(
        name,
        [left, 35, width, 30],
        0,
        if selected { c.text } else { c.muted },
        DT_CENTER,
      );
      if selected {
        self.tile([left + width / 2 - 7, 60, 14, 3], 3, 0x1584ee, 0x1584ee);
      }
      left += width;
    }
    if let Some(p) = settings {
      self.components_view(out, l, v, p);
      return;
    }
    if let Some(p) = timeline {
      self.timeline(out, l, v, p);
      return;
    }
    if let Some(p) = connection {
      self.connection_table(out, l, v, p);
      return;
    }
    if let Some(p) = startup {
      self.startup_table(out, l, v, p);
      return;
    }
    if let Some(s) = services {
      self.service_table(out, l, v, s);
      return;
    }
    if let Some(page) = page {
      self.performance(out, l, v, page);
      return;
    }
    for (i, (right, s)) in [
      (292, "\u{ECA5}"),
      (260, "\u{E8D4}"),
      (228, "\u{E8FD}"),
      (196, "\u{E8A9}"),
      (162, "\u{E734}"),
      (129, "\u{ED1A}"),
      (59, "\u{E81D}"),
      (25, "\u{E712}"),
    ]
    .iter()
    .enumerate()
    {
      let active = i == v.browser.mode && i < 3
        || i == 4 && v.browser.only_focus
        || i == 5 && v.browser.hide_system;
      self.tile(
        [l.width - right - 14, 38, 28, 25],
        6,
        if active { c.selected } else { c.panel },
        c.line,
      );
      self.text(
        s,
        [l.width - right - 14, 38, 28, 25],
        5,
        if active { 0x1684ef } else { c.text },
        DT_CENTER,
      );
    }
    self.copy(out, 0, 0, l.width + 1, STRIP);
    self.cards(l, v);
    self.copy(out, 0, STRIP, l.width + 1, HEADER - STRIP);
    self.fill(MARGIN, 0, l.end + BAR - MARGIN, TOP - HEADER + 1, c.panel);
    self.heading(l, v);
    self.copy(out, MARGIN, HEADER, l.end + BAR - MARGIN, TOP - HEADER);
    let mut y = TOP;
    let mut index = v.first as usize;
    while y < bottom {
      self.fill(MARGIN, 0, l.end - MARGIN, ROW + 1, c.panel);
      if let Some(row) = v.rows.get(index) {
        self.table_row(l, v, *row);
      } else if index == 0 {
        let msg = if v.failed {
          "Process list unavailable"
        } else if v.history.is_empty() {
          "Reading processes…"
        } else {
          "No matching processes"
        };
        self.text(msg, [MARGIN + 10, 0, 300, ROW], 0, c.muted, DT_LEFT);
      }
      self.copy(out, MARGIN, y, l.end - MARGIN, ROW.min(bottom - y));
      y += ROW;
      index += 1;
    }
    if l.side {
      self.sidebar(out, l, v);
    }
    self.fill(0, 0, l.width + 1, FOOT + 2, c.base);
    self.tile([MARGIN, 4, 52, 16], 14, c.base, c.line);
    self.text(
      concat!("v", env!("CARGO_PKG_VERSION")),
      [MARGIN, 3, 52, 18],
      1,
      c.muted,
      DT_CENTER,
    );
    self.text(
      &v.status(),
      [
        77,
        0,
        l.width
          - 332
          - if v.sample.activity_error.is_some() {
            120
          } else {
            0
          },
        FOOT,
      ],
      1,
      c.muted,
      DT_LEFT,
    );
    let x = l.width - 248;
    self.tile([x, 4, 132, 16], 14, c.base, c.line);
    self.tile([x + 7, 10, 5, 5], 5, 0x1684ef, 0x1684ef);
    self.text(v.cadence(), [x + 16, 0, 114, FOOT], 1, c.muted, DT_LEFT);
    self.tile([x + 140, 4, 98, 16], 14, c.base, c.line);
    self.text(v.access(), [x + 140, 0, 98, FOOT], 1, c.muted, DT_CENTER);
    if let Some(code) = v.sample.activity_error {
      self.text(
        if code == ERROR_ACCESS_DENIED {
          "Limited counters"
        } else {
          "Activity unavailable"
        },
        [x - 120, 0, 114, FOOT],
        1,
        c.muted,
        DT_RIGHT,
      );
    }
    self.copy(out, 0, bottom, l.width + 1, FOOT + 1);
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
        2,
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
