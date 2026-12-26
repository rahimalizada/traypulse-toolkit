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
    let heads = p.heads();
    let entries = (0..heads).map(|_| None);
    let entries = entries.chain(visible.iter().map(|&i| Some(i)));
    for (n, entry) in entries.skip(p.first).take(Page::slots(l) + 1).enumerate() {
      self.at(START + n as i32 * DEVICE);
      let fleet = p.first + n == 1;
      let open = match entry {
        Some(i) => i == p.selected && !p.combined,
        None => p.combined && p.fleet == fleet,
      };
      if open {
        self.tile([MARGIN, 0, RAIL - MARGIN, DEVICE - 5], 12, c.panel, c.line);
        self.mark(MARGIN, 34);
      }
      let w = RAIL - MARGIN - 110;
      let x = MARGIN + 13;
      let Some(i) = entry else {
        let name = if fleet { "Machines" } else { "All devices" };
        let count = if fleet {
          let others = visible.iter().filter(|&&i| p.devices[i].machine()).count();
          format!("This PC and {others} more")
        } else {
          match p.members(false).len() {
            1 => "1 device".into(),
            n => format!("{n} devices"),
          }
        };
        self.text(name, [x, 16, w, 20], BODY, c.text, DT_LEFT);
        self.text(&count, [x, 35, w, 18], SMALL, c.muted, DT_LEFT);
        continue;
      };
      let d = &p.devices[i];
      self.text(&d.name, [x, 7, w, 20], BODY, c.text, DT_LEFT);
      let detail = d.details.first().map_or("", String::as_str);
      let detail = detail.split("    ").last().unwrap_or("").trim();
      self.text(detail, [x, 26, w, 18], SMALL, c.muted, DT_LEFT);
      self.text(&d.summary(), [x, 43, w, 18], SMALL, c.muted, DT_LEFT);
      self.trace(p, (i, 0), [RAIL - 86, 14, 76, 40], None);
    }
    self.unclip();
    let left = RAIL + 22;
    let width = l.width - left - MARGIN;
    self.at(START);
    self.tile([left, 0, width, bottom - START], 14, c.panel, c.line);
    let (x, w) = (left + 20, width - 50);
    let selected = p.selected_device();
    let name = if p.combined && p.fleet {
      "Machines"
    } else if p.combined {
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
      let machine = d.details.join("  ·  ");
      let text = if d.id == "cpu" {
        &v.processor
      } else if d.machine() {
        &machine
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

  /// One device: a large chart or two, its readings and the hardware facts.
  unsafe fn device_page(&self, p: &Page, d: &Reading, y0: i32, [x, w]: [i32; 2]) {
    let c = self.colors;
    let chart = &d.charts[0];
    let (count, tall) = d.large();
    for j in 0..count {
      self.at(y0 + j as i32 * (tall + Reading::LARGE));
      let area = [x, 21, w, tall];
      let name = if d.machine() && j == 0 {
        "CPU"
      } else {
        &d.charts[j].name
      };
      self.chart_title(p, (p.selected, j), name, [x, w]);
      self.trace(p, (p.selected, j), area, Some(([x, 0, w, tall + 21], true)));
    }
    let below = tall + 24;
    let period = ["60 seconds", "2 minutes", "5 minutes"][p.seconds];
    self.text(period, [x, below, w, 20], SMALL, c.muted, DT_LEFT);
    self.text("0", [x, below, w, 20], SMALL, c.muted, DT_RIGHT);
    if d.id == "cpu" && p.kernel {
      let y = below + 25;
      self.fill(x, y + 9, 14, 2, chart.color);
      self.text("Total", [x + 19, y, 60, 20], SMALL, c.muted, DT_LEFT);
      for i in 0..2 {
        self.fill(x + 63 + i * 7, y + 9, 4, 2, chart.color);
      }
      self.text("Kernel time", [x + 83, y, 100, 20], SMALL, c.muted, DT_LEFT);
    }
    let top = d.below();
    let step = (w * 17 / 100).clamp(130, 190);
    // The first reading is the large one above.
    for (i, chart) in d.charts.iter().take(figures(d)).skip(1).enumerate() {
      let left = x + i as i32 % 3 * step;
      self.at(y0 + top + i as i32 / 3 * FIGURE);
      self.text(&chart.name, [left, 0, step - 8, 20], BODY, c.muted, DT_LEFT);
      self.reading(&chart.format(chart.value), [left, 19, step], false, false);
    }
    self.groups(d, y0 + top, [x, w]);
    let left = x + 3 * step + 10;
    for (i, line) in facts(d).enumerate() {
      self.at(y0 + top + i as i32 * 24);
      self.text(line, [left, 0, x + w - left, 24], BODY, c.text, DT_LEFT);
    }
  }

  /// A device's facts in groups side by side, each a heading with names and values.
  unsafe fn groups(&self, d: &Reading, top: i32, [x, w]: [i32; 2]) {
    let c = self.colors;
    let (columns, tall) = grouping(d, w);
    let step = (w + 28) / columns as i32;
    for (i, group) in d.groups.iter().enumerate() {
      let left = x + (i % columns) as i32 * step;
      let width = step - 28;
      let y = top + (i / columns) as i32 * tall;
      self.at(y);
      self.text(group.name, [left, 0, width, 24], STRONG, c.text, DT_LEFT);
      self.fill(left, 26, width, 1, c.line);
      for (j, f) in group.rows.iter().enumerate() {
        self.at(y + HEADING + j as i32 * FACT);
        if let Some(color) = f.color {
          self.dot(left, 12, color);
        }
        let indent = if f.color.is_some() { 14 } else { 0 };
        let room = width - indent - self.wide(&f.value, BODY) - 8;
        self.text(
          f.name,
          [left + indent, 0, room.max(0), 24],
          BODY,
          c.muted,
          DT_LEFT,
        );
        self.text(&f.value, [left, 0, width, 24], BODY, c.text, DT_RIGHT);
      }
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
        let width = right - left;
        let name = match (p.combined, d.machine()) {
          (false, _) => chart.name.clone(),
          (_, true) if j == 0 => format!("{} CPU", d.name),
          (_, true) => format!("{} memory", d.name),
          _ if p.fleet && d.id == "cpu" => "This PC CPU".into(),
          _ if p.fleet => "This PC memory".into(),
          _ => d.name.clone(),
        };
        self.chart_title(p, (i, j), &name, [left, width]);
        let area = [left, 23, width, PLOT - 36];
        self.trace(p, (i, j), area, Some(([left, 0, width, PLOT - 13], false)));
      }
    }
    if let Some(d) = p.selected_device().filter(|_| !p.combined) {
      let top = y0 + charts.len().div_ceil(columns) as i32 * PLOT;
      self.groups(d, top, [x, w]);
      for (i, line) in facts(d).enumerate() {
        self.at(top + i as i32 * 24);
        self.text(line, [x, 0, w, 24], BODY, c.text, DT_LEFT);
      }
    }
  }

  /// A chart's title, and a line from it to the value at the top of the chart.
  unsafe fn chart_title(&self, p: &Page, at: (usize, usize), name: &str, [x, w]: [i32; 2]) {
    let c = self.colors;
    let d = &p.devices[at.0];
    let chart = &d.charts[at.1];
    // A machine that never answered has not said how much memory it has.
    let unknown = d.machine() && chart.unit == "bytes" && chart.max.is_none();
    let max = chart.format((!unknown).then(|| self.limit(p, at)));
    let end = x + w - self.wide(&max, SMALL) - 8;
    let room = (end - x - 14).max(0);
    self.dot(x, 11, chart.color);
    self.text(name, [x + 14, 0, room, 22], BODY, c.muted, DT_LEFT);
    let after = x + 22 + self.wide(name, BODY);
    if after < end {
      let line = blend(c.panel, chart.color, 32);
      self.fill(after, 11, end - after, 1, line);
    }
    self.text(&max, [x, 0, w, 22], SMALL, c.muted, DT_RIGHT);
  }
  /// A value with its unit smaller beside it, in a box when it lies `over` a curve.
  /// Returns the width it uses.
  unsafe fn reading(&self, value: &str, [x, y, w]: [i32; 3], large: bool, over: bool) -> i32 {
    let c = self.colors;
    let split = value.find(|ch: char| !ch.is_ascii_digit() && !matches!(ch, '.' | '-' | '—'));
    let (number, unit) = value.split_at(split.unwrap_or(value.len()));
    let (font, height, small, down) = if large {
      (NUMBER, 46, STRONG, 18)
    } else {
      (VALUE, 28, BODY, 4)
    };
    let used = self.wide(number, font) + 4;
    let total = (used + self.wide(unit.trim(), small)).min(w);
    if over {
      // Digits sit low in their line: the box follows the digits.
      let [top, tall] = if large { [1, 49] } else { [-1, 32] };
      self.veil([x - 8, y + top, total + 16, tall], 14, c.panel, c.line);
    }
    self.text(number, [x, y, w, height], font, c.text, DT_LEFT);
    let place = [x + used, y + down, (w - used).max(0), 22];
    self.text(unit.trim(), place, small, c.muted, DT_LEFT);
    total
  }

  /// The value at the top of a chart.
  fn limit(&self, page: &Page, (i, j): (usize, usize)) -> f64 {
    let d = &page.devices[i];
    if !page.auto && d.charts[j].unit == "%" {
      return 100.;
    }
    let known = d.charts[j].max.filter(|_| d.machine() || page.fleet);
    if let Some(max) = known.filter(|_| !page.auto) {
      return max;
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

  /// The curve. With a `card` it can be pointed at and clicked, and shows its value, large
  /// or small, in a box over the curve.
  unsafe fn trace(
    &self,
    page: &Page,
    (i, j): (usize, usize),
    area: [i32; 4],
    card: Option<([i32; 4], bool)>,
  ) {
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
    let kernel = page.kernel && d.id == "cpu" && j == 0 && card.is_some() && !page.combined;
    let kernel = kernel.then_some(2);
    for (series, dashed) in std::iter::once((j, false)).chain(kernel.map(|k| (k, true))) {
      let stroke = Stroke {
        fill: if dashed { 0. } else { 0.24 },
        dashed,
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
    let Some((card, large)) = card else {
      return;
    };
    let value = chart.format(chart.value);
    let down = if large { 5 } else { 7 };
    let used = self.reading(&value, [x + 14, y + down, w - 28], large, true);
    let index = page.plots.borrow().len();
    page.plots.borrow_mut().push(Plot {
      area: self.absolute(area),
      card: self.absolute(card),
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
    // Under the value's box, not through the number.
    let top = match large {
      _ if px >= x + 22 + used => 1,
      true => 56,
      false => 38,
    };
    self.fill(px, y + top, 1, h - 1 - top, blend(c.panel, chart.color, 60));
    self.tile([px - 3, py - 3, 7, 7], 7, chart.color, c.panel);
    let label = format!("{age:.0} s ago   {}", chart.format(Some(n)));
    let width = (self.wide(&label, SMALL) + 18).min(w);
    let end = x + w - width;
    let left = (px - width / 2).clamp((x + 22 + used).min(end), end);
    self.tile([left, y + 4, width, 22], 7, c.field, c.line);
    self.text(&label, [left, y + 4, width, 22], SMALL, c.text, DT_CENTER);
  }
}
