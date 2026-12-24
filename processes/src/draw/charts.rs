use super::*;
use crate::performance::*;

impl Painter {
  pub(super) unsafe fn performance(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    self.tools(l, &[PICK, MORE]);
    p.plots.borrow_mut().clear();
    let bottom = l.height - FOOT;
    let visible = p.visible().collect::<Vec<_>>();
    self.clip([0, START, RAIL + BAR, bottom - START]);
    let entries = std::iter::once(None).chain(visible.iter().map(|&i| Some(i)));
    for (n, entry) in entries.skip(p.first).take(Page::slots(l) + 1).enumerate() {
      self.at(START + n as i32 * DEVICE);
      let open = entry.map_or(p.combined, |i| i == p.selected && !p.combined);
      if open {
        self.tile([MARGIN, 0, RAIL - MARGIN, DEVICE - 5], 12, c.panel, c.line);
        self.mark(MARGIN, 34);
      }
      let w = RAIL - MARGIN - 110;
      let x = MARGIN + 13;
      let Some(i) = entry else {
        let count = match visible.len() {
          1 => "1 device".into(),
          n => format!("{n} devices"),
        };
        self.text("All devices", [x, 16, w, 20], BODY, c.text, DT_LEFT);
        self.text(&count, [x, 35, w, 18], SMALL, c.muted, DT_LEFT);
        continue;
      };
      let d = &p.devices[i];
      self.text(&d.name, [x, 7, w, 20], BODY, c.text, DT_LEFT);
      let detail = d.details.first().map_or("", String::as_str);
      let detail = detail.split("    ").last().unwrap_or("").trim();
      self.text(detail, [x, 26, w, 18], SMALL, c.muted, DT_LEFT);
      self.text(&d.summary(), [x, 43, w, 18], SMALL, c.muted, DT_LEFT);
      let area = [RAIL - 86, 14, 76, 40];
      self.tile(area, 5, c.panel, blend(c.panel, d.color, 45));
      self.trace(p, (i, 0), area, false);
    }
    self.unclip();
    let left = RAIL + 22;
    let width = l.width - left - MARGIN;
    self.at(START);
    self.tile([left, 0, width, bottom - START], 14, c.panel, c.line);
    let (x, w) = (left + 20, width - 50);
    let selected = p.selected_device();
    let name = if p.combined {
      "All devices"
    } else if let Some(d) = selected {
      &d.name
    } else if p.devices.is_empty() {
      "Reading performance counters…"
    } else {
      "No matching devices"
    };
    self.text(name, [x, 14, w * 6 / 10, 42], TITLE, c.text, DT_LEFT);
    p.tabs.set(0);
    if let Some(d) = selected.filter(|_| !p.combined) {
      let tabs = x + self.wide(name, TITLE).min(w * 6 / 10) + 15;
      p.tabs.set(tabs);
      let used = self.segments([tabs, 20, 31], &TABS, usize::from(p.detail()), BODY);
      let text = if d.id == "cpu" {
        &v.processor
      } else {
        d.details.first().map_or("", String::as_str)
      };
      let start = tabs + used + 20;
      self.text(
        text,
        [start, 14, (x + w - start).max(0), 42],
        STRONG,
        c.muted,
        DT_LEFT,
      );
    }
    self.clip([left + 1, p.top(), width - 2, bottom - p.top() - 2]);
    let y0 = p.top() - p.offset as i32;
    if let Some(d) = selected.filter(|_| !p.combined && !p.detail()) {
      self.device_page(p, d, y0, [x, w]);
    } else {
      self.device_grid(l, p, y0, [x, w]);
    }
    self.unclip();
    let status = services::system_status();
    self.footer(l, v, &status, v.cadence(), "");
  }

  /// One device: a large chart, its readings and the hardware facts.
  unsafe fn device_page(&self, p: &Page, d: &Reading, y0: i32, [x, w]: [i32; 2]) {
    let c = self.colors;
    let chart = &d.charts[0];
    let area = [x, 21, w, MAIN];
    self.at(y0);
    let max = self.limit(p, (p.selected, 0));
    let title = if chart.unit == "%" {
      format!("% {}", chart.name)
    } else {
      chart.name.clone()
    };
    self.text(&title, [x, 0, w, 20], SMALL, c.muted, DT_LEFT);
    self.text(
      &chart.format(Some(max)),
      [x, 0, w, 20],
      SMALL,
      c.muted,
      DT_RIGHT,
    );
    self.grid(area, chart.color, [6, 4]);
    self.trace(p, (p.selected, 0), area, true);
    let below = MAIN + 24;
    let period = ["60 seconds", "2 minutes", "5 minutes"][p.seconds];
    self.text(period, [x, below, w, 20], SMALL, c.muted, DT_LEFT);
    self.text("0", [x, below, w, 20], SMALL, c.muted, DT_RIGHT);
    if d.id == "cpu" {
      let y = below + 25;
      self.fill(x, y + 9, 14, 2, chart.color);
      self.text("Total", [x + 19, y, 60, 20], SMALL, c.muted, DT_LEFT);
      for i in 0..2 {
        self.fill(x + 63 + i * 7, y + 9, 4, 2, chart.color);
      }
      self.text("Kernel time", [x + 83, y, 100, 20], SMALL, c.muted, DT_LEFT);
    }
    let top = MAIN + 82;
    let step = (w * 17 / 100).clamp(130, 190);
    for (i, chart) in d.charts.iter().take(figures(d)).enumerate() {
      let left = x + i as i32 % 3 * step;
      self.at(y0 + top + i as i32 / 3 * FIGURE);
      self.text(&chart.name, [left, 0, step - 8, 20], BODY, c.muted, DT_LEFT);
      let value = chart.format(chart.value);
      let split = value.find(|ch: char| !ch.is_ascii_digit() && !matches!(ch, '.' | '-' | '—'));
      let (number, unit) = value.split_at(split.unwrap_or(value.len()));
      self.text(number, [left, 19, step, 28], VALUE, c.text, DT_LEFT);
      let used = self.wide(number, VALUE) + 4;
      self.text(
        unit.trim(),
        [left + used, 23, step - used, 22],
        BODY,
        c.muted,
        DT_LEFT,
      );
    }
    let left = x + 3 * step + 10;
    for (i, line) in facts(d).enumerate() {
      self.at(y0 + top + i as i32 * 24);
      self.text(line, [left, 0, x + w - left, 24], BODY, c.text, DT_LEFT);
    }
  }

  unsafe fn device_grid(&self, l: Layout, p: &Page, y0: i32, [x, w]: [i32; 2]) {
    let c = self.colors;
    let columns = p.columns(l);
    let charts = p.charts();
    for (row, items) in charts.chunks(columns).enumerate() {
      let y = y0 + row as i32 * PLOT;
      if y + PLOT <= p.top() || y >= l.height - FOOT {
        continue;
      }
      self.at(y);
      for (col, &(i, j)) in items.iter().enumerate() {
        let left = x + (w + 12) * col as i32 / columns as i32;
        let right = x + (w + 12) * (col + 1) as i32 / columns as i32 - 12;
        let d = &p.devices[i];
        let chart = &d.charts[j];
        self.text(
          if p.combined { &d.name } else { &chart.name },
          [left, 0, right - left - 70, 22],
          SMALL,
          c.muted,
          DT_LEFT,
        );
        self.text(
          &chart.format(chart.value),
          [left, 0, right - left, 22],
          SMALL,
          c.text,
          DT_RIGHT,
        );
        let area = [left, 23, right - left, PLOT - 36];
        self.grid(area, chart.color, [4, 2]);
        self.trace(p, (i, j), area, true);
      }
    }
    if let Some(d) = p.selected_device().filter(|_| !p.combined) {
      let top = y0 + charts.len().div_ceil(columns) as i32 * PLOT;
      for (i, line) in facts(d).enumerate() {
        self.at(top + i as i32 * 24);
        self.text(line, [x, 0, w, 24], BODY, c.text, DT_LEFT);
      }
    }
  }

  unsafe fn grid(&self, [x, y, w, h]: [i32; 4], color: u32, [across, down]: [i32; 2]) {
    let c = self.colors;
    self.tile([x, y, w, h], 5, c.panel, blend(c.panel, color, 45));
    let faint = blend(c.panel, color, 14);
    for n in 1..across {
      self.fill(x + n * w / across, y + 1, 1, h - 2, faint);
    }
    for n in 1..down {
      self.fill(x + 1, y + n * h / down, w - 2, 1, faint);
    }
  }

  /// The value at the top of a chart.
  fn limit(&self, page: &Page, (i, j): (usize, usize)) -> f64 {
    let d = &page.devices[i];
    if !page.auto && d.charts[j].unit == "%" {
      return 100.;
    }
    let peak = page.samples(&d.id, j).map(|s| s.1.abs());
    let peak = peak.filter(|v| v.is_finite()).fold(0.01, f64::max);
    if page.auto {
      peak * 1.08
    } else {
      let step = if d.color == NETWORK && draw::in_bits() {
        125e3
      } else {
        1.
      };
      step * 2f64.powf((peak / step).log2().ceil())
    }
  }

  unsafe fn trace(&self, page: &Page, (i, j): (usize, usize), area: [i32; 4], full: bool) {
    let [x, y, w, h] = area;
    let c = self.colors;
    let d = &page.devices[i];
    let chart = &d.charts[j];
    let span = PERIODS[page.seconds] as f64;
    let max = self.limit(page, (i, j));
    let place = |age: f64, n: f64| {
      [
        (self.px(x + w - 1) as f64 - age / span * self.px(w - 2) as f64) as f32,
        (self.px(y + h - 1) as f64 - (n.abs() / max).clamp(0., 1.) * self.px(h - 2) as f64) as f32,
      ]
    };
    let inside = [x + 1, y + 1, w - 2, h - 2];
    let kernel = (d.id == "cpu" && j == 0 && full && !page.combined).then_some(2);
    for (series, dashed) in std::iter::once((j, false)).chain(kernel.map(|k| (k, true))) {
      let stroke = Stroke {
        fill: if dashed { 0. } else { 0.24 },
        dashed,
        fade: 0,
      };
      let mut points = Vec::new();
      let mut last = None;
      for (age, n) in page.samples(&d.id, series) {
        if !n.is_finite() || last.is_some_and(|prev| age - prev > 8.) {
          points.reverse();
          self.curve(&points, inside, chart.color, stroke);
          points.clear();
        }
        last = Some(age);
        if n.is_finite() {
          points.push(place(age, n));
        }
      }
      points.reverse();
      self.curve(&points, inside, chart.color, stroke);
    }
    if !full {
      return;
    }
    let index = page.plots.borrow().len();
    page.plots.borrow_mut().push(Plot {
      area: self.absolute(area),
      device: i,
    });
    let Some((_, sample)) = page.hover.filter(|h| h.0 == index) else {
      return;
    };
    let Some((age, n)) = page.samples(&d.id, j).nth(sample) else {
      return;
    };
    if !n.is_finite() {
      return;
    }
    let [px, py] = place(age, n).map(|v| (v * 96. / self.px(96) as f32) as i32);
    self.fill(px, y + 1, 1, h - 2, blend(c.panel, chart.color, 60));
    self.tile([px - 3, py - 3, 7, 7], 7, chart.color, c.panel);
    let label = format!("{age:.0} s ago   {}", chart.format(Some(n)));
    let width = (self.wide(&label, SMALL) + 18).min(w);
    let left = (px - width / 2).clamp(x, x + w - width);
    self.tile([left, y + 4, width, 22], 7, c.field, c.line);
    self.text(&label, [left, y + 4, width, 22], SMALL, c.text, DT_CENTER);
  }
}
