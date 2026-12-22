use super::*;
use crate::history::{controls::*, *};
fn tint(name: &str) -> u32 {
  NAMES.iter().position(|n| *n == name).map_or(0x3b67d6, |i| {
    [
      performance::CPU,
      performance::MEMORY,
      performance::DISK,
      performance::NETWORK,
      performance::GPU,
      0x6b8a12,
      0x3b67d6,
      0x3b67d6,
      0x3b67d6,
    ][i]
  })
}
fn cap(name: &str, max: f32) -> f32 {
  if unit(name) == "%" {
    ((max / 25.).ceil() * 25.).clamp(25., 100.)
  } else {
    (max * 1.12).max(1.)
  }
}
const SECOND: u32 = 0xcf4f1f;
impl Painter {
  unsafe fn timeline_plot(&self, l: Layout, p: &Page, band: (usize, i32, i32)) {
    let (i, top, h) = band;
    let lane = &p.lanes[i];
    let c = self.colors;
    let d = &p.result.data;
    let name = &lane.name;
    let base = tint(name);
    let right = l.width - LEFT;
    let current = p.current();
    let marker = p.hover.unwrap_or(p.q.to);
    let mut series = vec![(name.as_str(), base)];
    if let Some(n) = &lane.overlay {
      series.push((n, SECOND))
    }
    if p.q.curve.is_some() && i == 0 {
      series.push(("Process curve", 0x8f55db))
    }
    let mut maxima = Vec::new();
    for &(n, _) in &series {
      let max = d
        .points
        .iter()
        .map(|f| {
          if p.peaks {
            NAMES
              .iter()
              .position(|k| *k == n)
              .map_or_else(|| f.get(n), |i| f.peaks[i])
          } else {
            f.get(n)
          }
        })
        .fold(NA, f32::max);
      maxima.push(cap(n, max));
    }
    if series.len() > 1 && unit(series[1].0) == unit(name) {
      maxima[0] = maxima[0].max(maxima[1]);
      maxima[1] = maxima[0]
    }
    self.at(top);
    let b = 34;
    let chart = h - b - 4;
    let span = (d.end - d.start).max(1);
    let step = (span / 1100 + 1).max(1);
    self.tile([LEFT, 13, 8, 8], 4, base, base);
    let label = name.split(" [").next().unwrap_or(name);
    self.text(label, [LEFT + 15, 3, 125, 28], BODY, c.text, DT_LEFT);
    let after = LEFT + 20 + self.measure(label).min(125);
    self.text(DOWN, [after, 3, 14, 28], TINY, c.muted, DT_CENTER);
    self.text(
      &value(current.map_or(NA, |f| f.get(name)), unit(name)),
      [LEFT + 158, 3, 75, 28],
      BODY,
      c.text,
      DT_LEFT,
    );
    if let Some(key) = &lane.overlay {
      self.tile([303, 5, 236, 24], 24, c.panel, blend(c.panel, SECOND, 60));
      let reading = current.map_or("—".into(), |f| value(f.get(key), unit(key)));
      self.text(
        &format!("{key}   {reading}"),
        [315, 5, 190, 24],
        SMALL,
        SECOND,
        DT_LEFT,
      );
      self.text("\u{e8bb}", [512, 5, 20, 24], TINY, SECOND, DT_CENTER);
    } else {
      self.text("+ Overlay", [306, 3, 100, 28], SMALL, c.muted, DT_LEFT)
    }
    if marker > 0 {
      self.text(
        &stamp(marker, true),
        [right - 230, 3, 230, 28],
        SMALL,
        c.muted,
        DT_RIGHT,
      )
    }
    if p.lanes.len() > 1 {
      self.text(
        "\u{e8bb}",
        [l.width - 45, 3, 28, 28],
        TINY,
        c.muted,
        DT_CENTER,
      )
    }
    if p.q.to > p.q.from {
      let x = p.x(l, p.q.from);
      self.fill(x, b, p.x(l, p.q.to) - x, chart, c.selected)
    }
    for j in 0..=4 {
      let y = b + j * (chart - 2) / 4;
      self.fill(LEFT, y, right - LEFT, 1, blend(c.panel, c.line, 80));
      self.text(
        &value(maxima[0] * (4 - j) as f32 / 4., unit(name)),
        [MARGIN + 2, y - 9, LEFT - MARGIN - 9, 18],
        SMALL,
        c.dim,
        DT_RIGHT,
      );
      if let Some(n) = &lane.overlay {
        self.text(
          &value(maxima[1] * (4 - j) as f32 / 4., unit(n)),
          [right + 5, y - 9, LEFT - MARGIN - 6, 18],
          SMALL,
          SECOND,
          DT_LEFT,
        )
      }
    }
    for j in 0..=TICKS {
      let x = LEFT + (right - LEFT) * j / TICKS;
      self.fill(x, b, 1, chart, blend(c.panel, c.line, 60))
    }
    for (s, &(n, color)) in series.iter().enumerate() {
      let mut prev: Option<(i32, i32, i64)> = None;
      let field = NAMES.iter().position(|v| *v == n);
      let y_for =
        |v: f32| b + chart - 2 - ((v / maxima[s]).clamp(0., 1.) * (chart - 4) as f32) as i32;
      for f in &d.points {
        let v = f.get(n);
        let x = p.x(l, f.at);
        if !v.is_finite() {
          prev = None;
          continue;
        }
        let y = y_for(v);
        if let Some((px, py, t)) = prev {
          if f.flags & GAP == 0 && f.at - t <= step * 2 + f.ticks as i64 + TICK {
            if s == 0 {
              let under = [px, py + 2, (x - px).max(0), (b + chart - py - 2).max(0)];
              self.shade(under, b, color, 0.26);
            }
            if n != "Process curve" || x % 6 < 4 {
              self.fill(px, py, (x - px + 1).max(1), 2, color);
              self.fill(x, y.min(py), 2, (y - py).abs() + 2, color);
            }
          } else if s == 0 {
            for gap in (px..x).step_by(8) {
              self.fill(gap, b, 1, chart, c.line)
            }
            if let Some(why) = reason(f.flags) {
              let w = self.wide(why, SMALL) + 16;
              if x - px > w + 8 {
                let area = [(px + x - w) / 2, b + chart / 2 - 11, w, 22];
                self.tile(area, 7, c.field, c.line);
                self.text(why, area, SMALL, c.muted, DT_CENTER);
              }
            }
          }
        }
        if s == 0 && p.peaks {
          if let Some(field) = field {
            let peak = f.peaks[field];
            if peak > v {
              let py = y_for(peak);
              self.fill(x, py, 1, y - py, blend(c.panel, color, 45))
            }
          }
        }
        prev = Some((x, y, f.at));
      }
    }
    if marker > 0 {
      self.fill(p.x(l, marker), b, 1, chart, c.accent)
    }
    if !d.points.iter().any(|f| f.get(name).is_finite()) {
      let label = if p.q.watch && p.result.watch.name.is_empty() {
        "Choose Watch process from the Processes menu"
      } else if d.bad {
        "Damaged or unreadable history"
      } else if d.points.is_empty() && !p.result.recording && !p.q.watch {
        "No recording here   ·   Click to start local recording"
      } else if p.q.watch {
        "No samples for this launch in this period"
      } else {
        "Reading unavailable or not recorded"
      };
      let area = [l.width / 2 - 196, b + chart / 2 - 17, 392, 34];
      self.tile(area, 10, c.field, c.line);
      self.text(label, area, BODY, c.muted, DT_CENTER);
    }
  }
  pub(super) unsafe fn timeline(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let d = &p.result.data;
    let w = l.width;
    let table = p.table(l);
    self.tools(l, &[PICK, MORE]);
    let views = views(l);
    let x = w - 110 - views.iter().map(|v| v.0).sum::<i32>() - 2;
    self.segments([x, 48, 32], &views, usize::from(p.q.watch), BODY);
    let live = p.q.end == 0;
    self.tile([x - 72, 48, 64, 32], 9, c.field, c.line);
    self.dot(x - 62, 64, if live { GREEN } else { c.dim });
    self.text(
      if live { "Live" } else { "Paused" },
      [x - 51, 48, 43, 32],
      BODY,
      c.text,
      DT_LEFT,
    );
    self.at(STRIP);
    let pw = pill_width(l);
    for (i, n) in ["CPU", "Memory", "Disk", "Network", "GPU", "Battery"]
      .iter()
      .enumerate()
    {
      let x = MARGIN + i as i32 * pw;
      let color = tint(NAMES[i]);
      if p.lanes[p.lane].name == NAMES[i] {
        let back = blend(c.base, color, 16);
        self.tile([x, 0, pw - 5, 30], 9, back, back)
      }
      self.tile([x + 10, 11, 8, 8], 4, color, color);
      self.text(n, [x + 25, 0, 57, 30], BODY, c.muted, DT_LEFT);
      if pw > 119 {
        let left = 33 + self.measure(n);
        self.text(
          &value(p.current().map_or(NA, |f| f.core[i]), unit(NAMES[i])),
          [x + left, 0, pw - left - 8, 30],
          BODY,
          c.text,
          DT_LEFT,
        )
      }
    }
    self.text(
      "More readings",
      [w - 187, 0, 92, 30],
      BODY,
      c.muted,
      DT_LEFT,
    );
    self.text(DOWN, [w - 98, 0, 16, 30], TINY, c.muted, DT_CENTER);
    self.text("+ Lane", [w - 70, 0, 50, 30], BODY, c.muted, DT_CENTER);
    self.at(TOP_Y - 3);
    self.tile(
      [MARGIN, 0, w - 2 * MARGIN, table - TOP_Y - 15],
      14,
      c.panel,
      c.line,
    );
    for band in p.bands(l) {
      self.timeline_plot(l, p, band)
    }
    self.at(table - UNDER);
    let span = d.end - d.start;
    for j in 0..=TICKS {
      let t = d.start + span * j as i64 / TICKS as i64;
      let label = stamp(t, span >= DAY);
      let text = if span >= DAY {
        label.get(5..16).unwrap_or(&label)
      } else {
        &label
      };
      self.text(
        text,
        [LEFT - 45 + (w - 2 * LEFT) * j / TICKS, 0, 90, 20],
        SMALL,
        c.dim,
        DT_CENTER,
      )
    }
    self.tile([23, 27, 98, 30], 30, c.field, c.line);
    let range = SPANS
      .iter()
      .find(|s| s.0 == p.q.span)
      .map_or("Custom", |s| s.1);
    self.text(range, [35, 27, 64, 30], BODY, c.text, DT_LEFT);
    self.text(DOWN, [98, 27, 16, 30], TINY, c.muted, DT_CENTER);
    let start = d.earliest.min(d.start);
    let full = (now().max(d.end) - start).max(1);
    let pos = |at: i64| 134 + ((at - start) * (w - 203) as i64 / full) as i32;
    self.tile([128, 27, w - 151, 30], 30, c.panel, c.line);
    let view = [pos(d.start), 27, (pos(d.end) - pos(d.start)).max(4), 30];
    self.tile(view, 7, blend(c.panel, c.accent, 7), c.accent);
    let points = d
      .points
      .iter()
      .filter(|f| f.core[0].is_finite())
      .map(|f| {
        [
          self.px(pos(f.at)) as f32,
          self.px(53) as f32 - self.px(22) as f32 * f.core[0] / 100.,
        ]
      })
      .collect::<Vec<_>>();
    self.curve(
      &points,
      [128, 28, w - 180, 28],
      performance::CPU,
      Stroke::default(),
    );
    self.text("Now", [w - 66, 27, 36, 30], SMALL, c.dim, DT_CENTER);
    self.tile([w / 2 - 18, UNDER - 11, 36, 4], 4, c.thumb, c.thumb);

    self.at(table);
    self.tile(
      [MARGIN, 0, w - 2 * MARGIN, l.height - FOOT - table],
      14,
      c.panel,
      c.line,
    );
    if p.q.watch {
      let watch = &p.result.watch;
      let txt = if watch.name.is_empty() {
        "Open Processes to watch a program".to_string()
      } else {
        format!(
          "{}   ·   {}   ·   {}",
          watch.name,
          if watch.on { "Observing" } else { "Stopped" },
          watch.path
        )
      };
      self.text(&txt, [27, 0, w - 250, LINE], BODY, c.text, DT_LEFT);
      self.text(
        if watch.on {
          "Stop observation"
        } else {
          "Resume"
        },
        [w - 205, 0, 110, LINE],
        BODY,
        c.text,
        DT_CENTER,
      );
      self.text("Delete…", [w - 92, 0, 72, LINE], BODY, 0xc42b1c, DT_CENTER);
    } else {
      self.text(
        if p.q.to > 0 {
          "Selected time   ×"
        } else if p.q.end > 0 {
          "Paused processes"
        } else {
          "Latest processes"
        },
        [27, 0, 122, LINE],
        STRONG,
        c.text,
        DT_LEFT,
      );
      self.segments(
        [150, 8, 30],
        &[(78, "Moment"), (78, "Range")],
        usize::from(p.q.range),
        BODY,
      );
      if p.q.to > p.q.from {
        self.text(
          "Zoom to selection",
          [322, 0, 117, LINE],
          BODY,
          c.accent,
          DT_LEFT,
        )
      }
      self.tile([w - 334, 8, 199, 30], 9, c.field, c.line);
      self.text(
        if p.search.is_empty() {
          "Search processes"
        } else {
          &p.search
        },
        [w - 323, 8, 180, 30],
        BODY,
        c.dim,
        DT_LEFT,
      );
      self.tile([w - 126, 8, 98, 30], 9, c.field, c.line);
      self.glyph("\u{e90d}", [w - 121, 8, 26, 30], c.text);
      self.text("Columns", [w - 93, 8, 62, 30], BODY, c.text, DT_LEFT);
    }
    let nw = name_width(p, l);
    let fields = p.fields();
    let row = ROWS - LINE - 1;
    self.text("Name", [51, LINE, nw - 52, row], BODY, c.muted, DT_LEFT);
    self.text(
      if p.q.watch { "Run" } else { "Trend" },
      [nw, LINE, 60, row],
      BODY,
      c.muted,
      DT_LEFT,
    );
    let mut x = nw + 115;
    for &i in &fields {
      let width = field_width(i);
      if x + width > w {
        break;
      }
      let order = (p.sort == i).then_some(p.desc);
      self.label(label(i), [x, LINE, width - 9, row], order, true);
      x += width;
    }
    self.fill(MARGIN + 1, ROWS - 1, w - 2 * MARGIN - 2, 1, c.line);
    let end = l.height - FOOT - services::SUMMARY;
    self.clip([
      MARGIN + 1,
      table + ROWS,
      w - 2 * MARGIN - 2,
      end - table - ROWS,
    ]);
    if p.visible.is_empty() {
      self.at(table + ROWS);
      self.text(
        if p.search.is_empty() {
          "No processes recorded for this period"
        } else {
          "No matching processes"
        },
        [27, 0, w - 55, ROW],
        BODY,
        c.muted,
        DT_LEFT,
      )
    }
    let lines = (table + ROWS..end).step_by(ROW as usize);
    for (y, &i) in lines.zip(p.visible.iter().skip(p.first)) {
      self.at(y);
      let r = &d.rows[i];
      let task = &r.task;
      let selected = Some(task.key) == p.selected || p.q.watch && p.q.run == Some(task.key);
      if selected {
        self.selected_row(l)
      }
      let mut detail = format!("PID {}", task.key.0);
      if let Some(group) = p
        .groups
        .get(&*task.name)
        .filter(|g| g.len() > 1 && g[0] == i)
      {
        let expanded = p.expand.contains(&*task.name) || !p.search.is_empty();
        self.arrow(expanded, MARGIN + 8);
        if !expanded {
          detail = format!("×{}", group.len())
        }
      }
      self.text(&task.name, [51, 0, nw - 58, ROW], BODY, c.text, DT_LEFT);
      let sub = 60 + self.measure(&task.name);
      self.text(&detail, [sub, 0, nw - sub - 6, ROW], SMALL, c.dim, DT_LEFT);
      let max = r.trend.iter().copied().fold(1., f32::max);
      let area = [nw, 4, 88, ROW - 8];
      let points = r
        .trend
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .map(|(j, v)| {
          let across = self.px(86) as f32 / (r.trend.len() - 1).max(1) as f32;
          [
            self.px(nw) as f32 + j as f32 * across,
            self.px(ROW - 5) as f32 - self.px(ROW - 11) as f32 * v / max,
          ]
        })
        .collect::<Vec<_>>();
      let stroke = Stroke {
        fill: 0.35,
        ..Default::default()
      };
      self.curve(&points, area, performance::CPU, stroke);
      let mut x = nw + 115;
      for &i in &fields {
        let width = field_width(i);
        if x + width > w {
          break;
        }
        if i < 6 && !selected {
          let limit = [40., 1e9, 1e7, 1e7, 60., 60.][i];
          self.heat(x, width, r.number(i) as f64 / limit);
        }
        let text = p.cell(r, i);
        let idle = quiet(&text);
        self.text(
          idle.unwrap_or(&text),
          [x, 0, width - 9, ROW],
          BODY,
          if i == 5 || idle.is_some() {
            c.dim
          } else {
            c.text
          },
          DT_RIGHT,
        );
        x += width
      }
    }
    let status = format!(
      "{}   ·   {}   ·   {}",
      if p.result.recording {
        "Recording"
      } else {
        "Recording off"
      },
      bytes(p.result.size as f64),
      if d.points.is_empty() {
        "No records".to_string()
      } else {
        format!("Earliest record {}", stamp(d.earliest, true))
      }
    );
    let hint = if !p.notice.is_empty() {
      p.notice.clone()
    } else if !p.result.message.is_empty() {
      p.result.message.clone()
    } else if d.bad {
      "Damaged or unavailable frames · Some data omitted".into()
    } else if (p.hover.is_some() || p.q.to != 0) && p.current().is_none() {
      match p.missing() {
        Some(why) => format!("No recording at this time · {why}"),
        None => "No recording at this time".into(),
      }
    } else if p.q.watch && p.result.watch.on && !d.rows.iter().any(|r| d.end - r.last <= 5 * TICK) {
      "Waiting for the observed program to run".into()
    } else if d.gaps > 0 || d.partial {
      format!(
        "Gaps: {} · Incomplete recording · {} seconds covered",
        d.gaps,
        d.covered / TICK as u64
      )
    } else {
      "A reading every 500 ms, saved in groups of ten.".into()
    };
    self.table_summary(l, &status, false, &hint);
    self.footer(l, v, &p.result.status, "Updates every 500 ms", "")
  }
}
