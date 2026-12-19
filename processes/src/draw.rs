//! Paint one band at a time so the back buffer stays small on tall displays.
use super::*;

const METRICS: [(&str, u32); 5] = [
  ("CPU", 0x009de5),
  ("Memory", 0x8464ff),
  ("Disk", 0xe29616),
  ("Network", 0x18ae74),
  ("GPU", 0xf14f87),
];
pub(super) fn bytes(n: f64) -> String {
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

pub(super) fn metric(i: usize, v: Option<f64>) -> String {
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
      base: 0xecf2f7,
      panel: 0xfafcfe,
      line: 0xdde4ec,
      text: 0x19212e,
      muted: 0x59667b,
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
  fonts: [HFONT; 5],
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
    let fonts = [(13, 400), (12, 400), (14, 600), (26, 400), (18, 600)].map(|(size, weight)| {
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
        w!("Segoe UI"),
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
      let top = rect.top + (rect.bottom - rect.top - self.px([17, 16, 19, 35, 24][font])) / 2;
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

  unsafe fn cards(&self, l: Layout, v: &View) {
    let c = self.colors;
    let width = l.width - 2 * MARGIN;
    self.fill(0, 0, l.width + 1, 119, c.base);
    self.fill(MARGIN, 0, width, 110, c.panel);
    for (i, (name, color)) in METRICS.iter().copied().enumerate() {
      let x = MARGIN + width * i as i32 / 5;
      let w = MARGIN + width * (i as i32 + 1) / 5 - x;
      if i > 0 {
        self.fill(x, 0, 1, 110, c.line);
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
      self.fill(x + 12, 15, 6, 6, color);
      self.text(name, [x + 24, 5, w - 24, 24], 0, c.muted, DT_LEFT);
      self.text(
        &metric(i, Some(max)),
        [x + 70, 5, w - 81, 24],
        1,
        c.muted,
        DT_RIGHT,
      );
      self.text(
        &metric(i, v.sample.values[i]),
        [x + 11, 27, w - 18, 35],
        3,
        c.text,
        DT_LEFT,
      );
      self.fill(x + 11, 99, w - 22, 1, c.line);
      SetDCPenColor(self.dc, rgb(color));
      let mut points = [POINT { x: 0, y: 0 }; 60];
      let mut len = 0;
      for (j, values) in v.history.iter().enumerate() {
        if let Some(value) = values[i] {
          let xx = self.px(x + 11) + (60 - v.history.len() + j) as i32 * self.px(w - 22) / 59;
          let yy = self.px(99) - (self.px(35) as f64 * (value / max).clamp(0., 1.)) as i32;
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
    for i in 0..7 {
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
      self.text(
        totals.get(col).map_or("", String::as_str),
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

  unsafe fn table_row(&self, l: Layout, v: &View, row: Row) {
    let c = self.colors;
    match row {
      Row::Group(i) => {
        let group = &v.browser.groups[i];
        let color = [0x218fe3, 0xcf4986, 0x8865cd][v.sample.rows[group.members[0]].kind()];
        self.fill(
          MARGIN,
          0,
          l.end - MARGIN,
          ROW + 1,
          blend(c.panel, color, 11),
        );
        let arrow = if v.browser.folded.contains(&group.id) {
          "›"
        } else {
          "⌄"
        };
        let name = &group.label;
        self.text(
          &format!("{arrow}    {name}   {}", group.members.len()),
          [MARGIN + 9, 0, l.column(1) - MARGIN - 12, ROW],
          2,
          c.text,
          DT_LEFT,
        );
        for (slot, &width) in l.widths.iter().enumerate().skip(1) {
          if width == 0 {
            continue;
          }
          let Some(col) = v.browser.visible(slot) else {
            continue;
          };
          let total = match col {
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
            _ => continue,
          };
          self.text(
            &total,
            [l.column(slot) + 3, 0, width - 11, ROW],
            1,
            c.muted,
            DT_RIGHT,
          );
        }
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
        } else if !p.windows.is_empty() {
          if v.browser.windows.contains(&p.key()) {
            "⌄"
          } else {
            "›"
          }
        } else {
          "·"
        };
        self.text(arrow, [start, 0, 15, ROW], 2, c.muted, DT_LEFT);
        if let Some(icon) = p.icon.as_ref().filter(|i| i.0 != 0) {
          DrawIconEx(
            self.dc,
            self.px(start + 11),
            self.px(6),
            icon.0 as HICON,
            self.px(16),
            self.px(16),
            0,
            null_mut(),
            DI_NORMAL,
          );
        } else {
          self.fill(
            start + 16,
            11,
            7,
            7,
            if p.app { 0x268ee0 } else { 0x98a6ba },
          );
        }
        let warn = v.browser.warnings.get(&p.key()).and_then(|t| t.alert);
        self.text(
          &if p.extra.role.is_empty() {
            p.name.clone()
          } else {
            format!("{} · {}", p.name, p.extra.role)
          },
          [start + 30, 0, l.column(1) - start - 34, ROW],
          0,
          if warn.is_some() { 0xe88312 } else { c.text },
          DT_LEFT,
        );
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
          let alpha = (heat.get(index).copied().unwrap_or(0.).clamp(0., 1.) * 43.) as u32;
          if !selected && alpha > 0 {
            self.fill(x, 0, width, ROW, blend(c.panel, 0xeea132, alpha));
          }
          self.text(
            &text,
            [x + 3, 0, width - 11, ROW],
            0,
            if col == 1 { c.muted } else { c.text },
            DT_RIGHT,
          );
        }
      }
    }
  }

  unsafe fn sidebar(&mut self, out: HDC, l: Layout, v: &View) {
    let (title, items) = if v.browser.marks.len() > 1 {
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
      (
        "This PC".into(),
        vec![
          ("Processor", v.processor.clone()),
          (
            "Logical processors",
            std::thread::available_parallelism().map_or_else(|_| "—".into(), |n| n.to_string()),
          ),
          ("Physical memory", bytes(v.sample.total)),
          ("Memory in use", metric(1, v.sample.values[1])),
          ("Disk activity", metric(2, v.sample.values[2])),
          ("Network traffic", metric(3, v.sample.values[3])),
        ],
      )
    };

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
    self.text(&title, [x, 0, l.panel - 30, 44], 4, c.text, DT_LEFT);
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
    let tips = if v.selected.is_none() || chart { 72 } else { 0 };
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
      self.fill(x, 0, l.panel - 30, 66, c.base);
      self.text(
        "Select a process for details.",
        [x + 10, 6, l.panel - 50, 25],
        0,
        c.muted,
        DT_LEFT,
      );
      self.text(
        "Select it again to clear.",
        [x + 10, 30, l.panel - 50, 25],
        0,
        c.muted,
        DT_LEFT,
      );
      self.copy(out, x, y, l.panel - 30, 66);
      y += tips;
    }
    for (i, (label, value)) in items.iter().enumerate() {
      let h = height(label);
      if y + h > HEADER + 44 && y < bottom {
        self.fill(x, 0, l.panel - 30, h + 1, c.panel);
        self.fill(x, 11, 3, 30, METRICS[i % 5].1);
        self.text(label, [x + 13, 4, l.panel - 45, 18], 1, c.muted, DT_LEFT);
        SelectObject(self.dc, self.fonts[0]);
        SetTextColor(self.dc, rgb(c.text));
        let text: Vec<_> = value.encode_utf16().collect();
        let mut r = RECT {
          left: self.px(x + 13),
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

  pub unsafe fn render(&mut self, out: HDC, l: Layout, v: &View) {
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
    self.fill(0, 0, l.width + 1, 54, c.base);
    self.text(
      &format!("{}  ▾", MODES[v.browser.mode]),
      [MARGIN + 8, 6, 85, 39],
      2,
      c.text,
      DT_LEFT,
    );
    self.text("Tools  ▾", [106, 6, 67, 39], 0, c.text, DT_LEFT);
    self.text("Columns  ▾", [l.width - 216, 6, 88, 39], 0, c.text, DT_LEFT);
    self.fill(MARGIN + 5, 44, 76, 3, 0x1684ef);
    self.fill(
      l.width / 2 - 175,
      10,
      350,
      34,
      if v.query.is_empty() { c.line } else { 0x1684ef },
    );
    self.fill(l.width / 2 - 174, 11, 348, 32, c.panel);
    self.text(
      "Search",
      [l.width / 2 - 232, 10, 53, 34],
      0,
      c.muted,
      DT_RIGHT,
    );
    self.text(
      if v.query.is_empty() { "Ctrl+F" } else { "×" },
      [l.width / 2 + 115, 10, 53, 34],
      if v.query.is_empty() { 1 } else { 4 },
      c.muted,
      DT_CENTER,
    );
    self.copy(out, 0, 0, l.width + 1, 52);
    self.cards(l, v);
    self.copy(out, 0, 52, l.width + 1, HEADER - 52);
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
    let up = v.sample.uptime;
    let threads: u32 = v.sample.rows.iter().map(|p| p.threads).sum();
    let handles: u32 = v.sample.rows.iter().map(|p| p.handles).sum();
    let status = format!(
      "Threads  {threads}       Handles  {handles}       Up time  {}d {}h {}m",
      up / 1440,
      up / 60 % 24,
      up % 60
    );
    self.fill(0, 0, l.width + 1, FOOT + 2, c.base);
    self.text(
      &status,
      [MARGIN + 5, 0, l.width - 205, FOOT],
      1,
      c.muted,
      DT_LEFT,
    );
    self.text(
      if v.browser.paused {
        "Paused · F5 to refresh"
      } else if !v.browser.hold.is_empty() {
        "Sort order held"
      } else if v.failed {
        "Update failed"
      } else {
        [
          "●  Updates every second",
          "●  Every 2 seconds",
          "●  Every 5 seconds",
          "●  Every 500 ms",
        ][v.browser.interval]
      },
      [l.width - 201, 0, 185, FOOT],
      1,
      c.muted,
      DT_RIGHT,
    );
    self.copy(out, 0, bottom, l.width + 1, FOOT + 1);
  }
}
