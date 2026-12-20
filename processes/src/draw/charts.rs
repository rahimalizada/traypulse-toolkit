use super::*;
use crate::performance::*;

impl Painter {
  pub(super) unsafe fn performance(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let labels = [
      if p.combined { "Details" } else { "Overview" },
      ["60 s", "2 min", "5 min"][p.seconds],
      if p.auto { "Auto" } else { "Fixed" },
      "Copy",
      "•••",
    ];
    for ((right, _), label) in BUTTONS.iter().zip(labels) {
      let x = l.width - right;
      self.tile([x - 28, 38, 56, 25], 6, c.panel, c.line);
      self.text(label, [x - 28, 38, 56, 25], 1, c.text, DT_CENTER);
    }
    self.copy(out, 0, 0, l.width + 1, STRIP);
    let bottom = l.height - FOOT;
    let left = RAIL + 10;
    let width = l.width - left - MARGIN;
    let visible = p.visible().collect::<Vec<_>>();
    self.fill(0, 0, l.width + 1, 120, c.base);
    for top in (STRIP..bottom).step_by(118) {
      self.copy(out, 0, top, l.width + 1, 118.min(bottom - top));
    }
    for (n, &i) in visible
      .iter()
      .skip(p.first)
      .take(Page::slots(l))
      .enumerate()
    {
      let d = &p.devices[i];
      let y = START + n as i32 * DEVICE;
      let selected = i == p.selected && !p.combined;
      self.fill(MARGIN, 0, RAIL - MARGIN, DEVICE, c.base);
      if selected {
        self.tile([MARGIN, 0, RAIL - MARGIN, DEVICE - 4], 10, c.panel, c.line);
        self.tile([MARGIN + 1, 15, 3, 32], 3, d.color, d.color);
      }
      self.text(&d.name, [MARGIN + 12, 5, RAIL - 30, 23], 2, c.text, DT_LEFT);
      self.text(
        &d.summary(),
        [MARGIN + 12, 28, 116, 23],
        1,
        c.muted,
        DT_LEFT,
      );
      self.plot(p, (i, 0), [RAIL - 78, 26, 68, 25], None);
      self.copy(out, MARGIN, y, RAIL - MARGIN, DEVICE);
    }
    let columns = p.columns(l);
    let top = p.top();
    let grid = p.charts();
    let count = grid.len().div_ceil(columns);
    let max = Page::slots(l);
    if visible.len() > max {
      let height = max as i32 * DEVICE;
      let y = START + height * p.first as i32 / visible.len() as i32;
      let h = (height * max as i32 / visible.len() as i32).max(6);
      self.fill(RAIL + 2, 0, 3, 118, c.muted);
      for j in (0..h).step_by(116) {
        self.copy(out, RAIL + 2, y + j, 3, 116.min(h - j));
      }
    }
    let selected = p.selected_device();
    let name = if p.combined {
      "Overview"
    } else if let Some(d) = selected {
      &d.name
    } else if p.devices.is_empty() {
      "Reading performance counters…"
    } else {
      "No matching devices"
    };
    self.fill(left, 0, width, 80, c.base);
    self.text(name, [left + 4, 0, width - 8, 34], 4, c.text, DT_LEFT);
    if let Some(d) = selected.filter(|_| !p.combined) {
      let cpu = d.id == "cpu";
      let text = if cpu {
        &v.processor
      } else {
        d.details.first().map_or("", String::as_str)
      };
      self.text(
        text,
        [left + width / 3, 0, width * 2 / 3 - 6, 34],
        0,
        c.muted,
        DT_RIGHT,
      );
      let n = d.charts.len().min(if cpu { 3 } else { 4 }) as i32;
      for (i, chart) in d.charts.iter().take(n as usize).enumerate() {
        let cell = (width - 120) / n;
        let x = left + 4 + cell * i as i32;
        self.text(&chart.name, [x, 34, cell - 6, 16], 1, c.muted, DT_LEFT);
        self.text(
          &chart.format(chart.value),
          [x, 50, cell - 6, 23],
          4,
          c.text,
          DT_LEFT,
        );
      }
      if cpu {
        self.text(
          FILTERS[p.filter],
          [left + width - 120, 40, 112, 24],
          0,
          c.muted,
          DT_RIGHT,
        );
      }
      self.copy(out, left, START, width, 75);
      self.fill(left, 0, width, 109, c.base);
      self.tile([left, 0, width, 102], 8, c.panel, c.line);
      self.plot(
        p,
        (p.selected, 0),
        [left + 9, 8, width - 18, 85],
        Some(START + 75),
      );
      self.copy(out, left, START + 75, width, 109);
    } else {
      self.copy(out, left, START, width, 46);
    }
    let saved = SaveDC(out);
    IntersectClipRect(
      out,
      self.px(left),
      self.px(top),
      self.px(l.width),
      self.px(bottom),
    );
    let y0 = top - p.offset as i32;
    for (row, items) in grid.chunks(columns).enumerate() {
      let y = y0 + row as i32 * PLOT;
      if y + PLOT <= top {
        continue;
      }
      if y >= bottom {
        break;
      }
      self.fill(left, 0, width, PLOT + 1, c.base);
      for (col, &(i, j)) in items.iter().enumerate() {
        let x = left + width * col as i32 / columns as i32;
        let w = left + width * (col + 1) as i32 / columns as i32 - x - 6;
        let d = &p.devices[i];
        let chart = &d.charts[j];
        self.tile([x, 0, w, PLOT - 6], 9, c.panel, c.line);
        self.tile([x + 9, 11, 6, 6], 5, chart.color, chart.color);
        self.text(
          if p.combined { &d.name } else { &chart.name },
          [x + 20, 1, w - 94, 25],
          0,
          c.text,
          DT_LEFT,
        );
        self.text(
          &chart.format(chart.value),
          [x + w - 80, 1, 73, 25],
          1,
          c.muted,
          DT_RIGHT,
        );
        self.plot(p, (i, j), [x + 8, 30, w - 16, 60], Some(y));
      }
      self.copy(out, left, y, width, PLOT);
    }
    if let Some(d) = selected.filter(|_| !p.combined) {
      for (n, line) in d.details.iter().enumerate() {
        let y = y0 + count as i32 * PLOT + 6 + n as i32 * 24;
        if y + 24 <= top || y >= bottom {
          continue;
        }
        self.fill(left, 0, width, 25, c.base);
        self.text(line, [left + 6, 0, width - 12, 24], 0, c.text, DT_LEFT);
        self.copy(out, left, y, width, 24);
      }
    }
    RestoreDC(out, saved);
    self.fill(0, 0, l.width + 1, FOOT + 1, c.base);
    let hint = if p.devices.is_empty() {
      "Collecting device information"
    } else {
      "Scroll for details     Right-click for device options     Ctrl+C to copy"
    };
    self.text(
      &format!("{} devices     {hint}", visible.len()),
      [MARGIN + 4, 0, l.width - 330, FOOT],
      1,
      c.muted,
      DT_LEFT,
    );
    self.text(
      v.access(),
      [l.width - 294, 0, 130, FOOT],
      1,
      c.muted,
      DT_RIGHT,
    );
    self.tile([l.width - 150, 3, 139, 18], 12, c.panel, c.line);
    self.text(
      if v.browser.paused {
        "Paused · Space to resume"
      } else {
        v.cadence()
      },
      [l.width - 150, 0, 139, FOOT],
      1,
      c.muted,
      DT_CENTER,
    );
    self.copy(out, 0, bottom, l.width + 1, FOOT);
  }

  unsafe fn plot(
    &self,
    page: &Page,
    (i, j): (usize, usize),
    [x, y, w, h]: [i32; 4],
    top: Option<i32>,
  ) {
    let c = self.colors;
    let d = &page.devices[i];
    let chart = &d.charts[j];
    let Some(history) = page.traces.get(&d.id) else {
      return;
    };
    let Some((now, _)) = history.back() else {
      return;
    };
    let span = PERIODS[page.seconds] as f64;
    let data = history
      .iter()
      .rev()
      .map(|(t, values)| (now.duration_since(*t).as_secs_f64(), values[j] as f64))
      .take_while(|(age, _)| *age <= span);
    let max = if !page.auto && chart.unit == "%" {
      100.
    } else {
      let peak = data.clone().map(|(_, v)| v.abs()).fold(0.01, f64::max);
      if page.auto {
        peak * 1.08
      } else {
        2f64.powf(peak.log2().ceil())
      }
    };
    if top.is_some() {
      for n in 0..=4 {
        self.fill(x, y + n * h / 4, w, 1, blend(c.panel, c.line, 60));
      }
      for n in 0..=8 {
        self.fill(x + n * w / 8, y, 1, h, blend(c.panel, c.line, 40));
      }
    }
    let hover = page.hover.filter(|&(mx, my)| {
      top.is_some_and(|t| (x..=x + w).contains(&mx) && (t + y..=t + y + h).contains(&my))
    });
    let mut near = None;
    let mut dist = i32::MAX;
    let mut last = None;
    let mut points = [POINT { x: 0, y: 0 }; 604];
    let mut len = 0;
    let draw = |points: &mut [POINT], len: usize| {
      if len < 2 {
        return;
      }
      if top.is_some() {
        points[len] = POINT {
          x: points[len - 1].x,
          y: self.px(y + h),
        };
        points[len + 1] = POINT {
          x: points[0].x,
          y: self.px(y + h),
        };
        SetDCBrushColor(self.dc, rgb(blend(c.panel, chart.color, 16)));
        let brush = SelectObject(self.dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        Polygon(self.dc, points.as_ptr(), len as i32 + 2);
        SelectObject(self.dc, pen);
        SelectObject(self.dc, brush);
      }
      SetDCPenColor(self.dc, rgb(chart.color));
      Polyline(self.dc, points.as_ptr(), len as i32);
    };
    for (age, n) in data {
      if !n.is_finite() || last.is_some_and(|prev| age - prev > 8.) {
        draw(&mut points, len);
        len = 0;
      }
      last = Some(age);
      if !n.is_finite() {
        continue;
      }
      let px = x + w - (age / span * w as f64).round() as i32;
      let py = y + h - (n.abs() / max).clamp(0., 1.).mul_add(h as f64, 0.).round() as i32;
      points[len] = POINT {
        x: self.px(px),
        y: self.px(py),
      };
      len += 1;
      if let Some((mx, _)) = hover {
        if (mx - px).abs() < dist {
          dist = (mx - px).abs();
          near = Some((px, age, n));
        }
      }
    }
    draw(&mut points, len);
    if let Some((px, age, n)) = near.filter(|_| dist <= ((w as f64 * 6. / span) as i32).max(6)) {
      self.fill(px, y, 1, h, chart.color);
      let label = format!("−{age:.0}s   {}", chart.format(Some(n)));
      let width = (self.measure(&label) + 14).min(w);
      let left = (px - width / 2).clamp(x, x + w - width);
      self.tile([left, y + 2, width, 20], 6, c.panel, chart.color);
      self.text(&label, [left, y + 2, width, 20], 1, c.text, DT_CENTER);
    }
  }
}
